use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use serde::{Deserialize, Serialize};
use crate::events::{BackendEvent, EventBus};
use crate::db::{
    AbyssSyncSnapshot, CloudPlaylistRowData, CloudUserPrefsData, FrontendSyncPrefs,
    SyncArtistStatRow, SyncDislikedRow, SyncImportSummary, SyncPlayHistoryRow,
};
use crate::models::{PlaylistItem, TrackItem};
use crate::providers;

const DISCOVERY_PORT: u16 = 47822;
const DISCOVERY_MAGIC: &[u8] = b"ABYSS_DISCOVER_V1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LanSyncHostInfo {
    pub ip: String,
    pub port: u16,
    pub pin: String,
    pub device_name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredSyncDevice {
    pub name: String,
    pub ip: String,
    pub port: u16,
    pub platform: String,
}

struct ActiveSyncHost {
    stop: Arc<AtomicBool>,
    http_thread: Option<thread::JoinHandle<()>>,
    udp_thread: Option<thread::JoinHandle<()>>,
}

static ACTIVE_HOST: OnceLock<Mutex<Option<ActiveSyncHost>>> = OnceLock::new();

fn active_host_slot() -> &'static Mutex<Option<ActiveSyncHost>> {
    ACTIVE_HOST.get_or_init(|| Mutex::new(None))
}

pub fn get_device_name() -> String {
    let host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    if let Some(name) = host {
        return name;
    }

    if cfg!(target_os = "android") {
        "Android-устройство".to_string()
    } else if cfg!(target_os = "ios") {
        "iPhone / iOS".to_string()
    } else if cfg!(target_os = "windows") {
        "Windows ПК".to_string()
    } else {
        "Abyss Music".to_string()
    }
}

fn is_virtual_or_vpn_ip(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    // 198.18.0.0/15 часто используют VPN TUN (Amnezia / Clash / Sing-Box)
    if o[0] == 198 && (o[1] == 18 || o[1] == 19) {
        return true;
    }
    // 172.16.0.0/12 (кроме 172.16.0.x? на Windows 172.17..172.31 — почти всегда WSL2 / Hyper-V / Docker)
    if o[0] == 172 && (16..=31).contains(&o[1]) {
        return true;
    }
    // 169.254.0.0/16 APIPA, 100.64.0.0/10 Tailscale/CGNAT
    if (o[0] == 169 && o[1] == 254) || (o[0] == 100 && (64..=127).contains(&o[1])) {
        return true;
    }
    false
}

pub fn detect_local_ipv4() -> Option<Ipv4Addr> {
    // Сначала пробуем локальные LAN-шлюзы (они идут через Wi-Fi/Ethernet, минуя VPN-туннель)
    let probes = [
        "192.168.1.1:80",
        "192.168.0.1:80",
        "192.168.31.1:80",
        "192.168.100.1:80",
        "192.168.43.1:80",
        "10.0.0.1:80",
        "8.8.8.8:80",
    ];
    let mut fallback: Option<Ipv4Addr> = None;
    for target in probes {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(SocketAddr::V4(addr)) = sock.local_addr() {
                    let ip = *addr.ip();
                    if ip.is_loopback() || ip.is_unspecified() {
                        continue;
                    }
                    if !is_virtual_or_vpn_ip(ip) {
                        return Some(ip);
                    }
                    if fallback.is_none() {
                        fallback = Some(ip);
                    }
                }
            }
        }
    }
    fallback
}

fn generate_pin() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    // RandomState uses OS CSPRNG (BCryptGenRandom / getrandom)
    let mut h = RandomState::new().build_hasher();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    h.write_u64(nanos);
    let pin = h.finish() % 10000;
    format!("{:04}", pin)
}

fn send_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_http_client(
    mut stream: TcpStream,
    peer_ip: String,
    pin: &str,
    snapshot_bytes: &[u8],
    device_name: &str,
    bus: &EventBus,
    failed_attempts: &AtomicU32,
    stop: &AtomicBool,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let mut req_bytes = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    while req_bytes.len() < 8192 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                req_bytes.extend_from_slice(&chunk[..n]);
                if req_bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    if req_bytes.is_empty() {
        return;
    }

    let req = String::from_utf8_lossy(&req_bytes);
    let first_line = req.lines().next().unwrap_or("");
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");
    if method != "GET" {
        send_http_response(&mut stream, "405 Method Not Allowed", "text/plain; charset=utf-8", b"Method Not Allowed");
        return;
    }

    let route = path.split_once('?').map(|(r, _)| r).unwrap_or(path);
    if route == "/ping" {
        let pong = serde_json::json!({
            "app": "abyss-music",
            "device": device_name
        })
        .to_string();
        send_http_response(&mut stream, "200 OK", "application/json; charset=utf-8", pong.as_bytes());
        return;
    }

    if route == "/sync" {
        let query = path.split_once('?').map(|(_, q)| q).unwrap_or("");
        let req_pin = query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(k, _)| *k == "pin")
            .map(|(_, v)| v.trim())
            .unwrap_or("");

        let pin_match = {
            let a = req_pin.as_bytes();
            let b = pin.as_bytes();
            if a.len() != b.len() {
                false
            } else {
                let mut diff = 0u8;
                for (&x, &y) in a.iter().zip(b.iter()) {
                    diff |= x ^ y;
                }
                diff == 0
            }
        };

        if pin_match {
            failed_attempts.store(0, Ordering::Relaxed);
            send_http_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                snapshot_bytes,
            );
            bus.send(BackendEvent::LanSyncStatus {
                state: "transferred".to_string(),
                peer: peer_ip,
            });
        } else {
            let attempts = failed_attempts.fetch_add(1, Ordering::AcqRel) + 1;
            thread::sleep(Duration::from_millis(400));
            let err_body = br#"{"error":"Invalid PIN"}"#;
            send_http_response(
                &mut stream,
                "403 Forbidden",
                "application/json; charset=utf-8",
                err_body,
            );
            bus.send(BackendEvent::LanSyncStatus {
                state: "wrong-pin".to_string(),
                peer: peer_ip.clone(),
            });
            if attempts >= 5 {
                stop.store(true, Ordering::Release);
            }
        }
        return;
    }

    send_http_response(
        &mut stream,
        "404 Not Found",
        "text/plain; charset=utf-8",
        b"Abyss Music Sync Endpoint",
    );
}

pub fn stop_lan_host() {
    let prev_opt = active_host_slot().lock().ok().and_then(|mut slot| slot.take());
    if let Some(mut prev) = prev_opt {
        prev.stop.store(true, Ordering::Release);
        if let Some(handle) = prev.http_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = prev.udp_thread.take() {
            let _ = handle.join();
        }
    }
}

pub fn start_lan_host(
    bus: EventBus,
    snapshot: &AbyssSyncSnapshot,
) -> Result<LanSyncHostInfo, String> {
    stop_lan_host();

    let snapshot_bytes = Arc::new(serde_json::to_vec(snapshot).map_err(|e| e.to_string())?);
    let listener = TcpListener::bind("0.0.0.0:0").map_err(|e| format!("Ошибка запуска Wi-Fi сервера: {}", e))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| e.to_string())?;

    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let ip = detect_local_ipv4()
        .map(|a| a.to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let pin = generate_pin();
    let device_name = get_device_name();

    let info = LanSyncHostInfo {
        ip: ip.clone(),
        port,
        pin: pin.clone(),
        device_name: device_name.clone(),
    };

    let stop = Arc::new(AtomicBool::new(false));
    let failed_attempts = Arc::new(AtomicU32::new(0));

    // HTTP раздача снимка БД (неблокирующая обработка клиентов в ограниченных потоках)
    let http_thread = {
        let stop_http = Arc::clone(&stop);
        let attempts_http = Arc::clone(&failed_attempts);
        let pin_http = pin.clone();
        let snap_http = Arc::clone(&snapshot_bytes);
        let name_http = device_name.clone();
        let app_http = bus.clone();
        let active_workers = Arc::new(AtomicU32::new(0));
        thread::spawn(move || {
            while !stop_http.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, addr)) => {
                        if active_workers.load(Ordering::Acquire) >= 8 {
                            drop(stream);
                            continue;
                        }
                        let peer_ip = addr.ip().to_string();
                        let pin_c = pin_http.clone();
                        let snap_c = Arc::clone(&snap_http);
                        let name_c = name_http.clone();
                        let app_c = app_http.clone();
                        let attempts_c = Arc::clone(&attempts_http);
                        let stop_c = Arc::clone(&stop_http);
                        struct WorkerGuard(Arc<AtomicU32>);
                        impl Drop for WorkerGuard {
                            fn drop(&mut self) {
                                self.0.fetch_sub(1, Ordering::AcqRel);
                            }
                        }
                        let workers_c = Arc::clone(&active_workers);
                        workers_c.fetch_add(1, Ordering::AcqRel);
                        thread::spawn(move || {
                            let _guard = WorkerGuard(workers_c);
                            handle_http_client(
                                stream,
                                peer_ip,
                                &pin_c,
                                &snap_c,
                                &name_c,
                                &app_c,
                                &attempts_c,
                                &stop_c,
                            );
                        });
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(80));
                    }
                    Err(_) => break,
                }
            }
        })
    };

    // UDP автопоиск в локальной Wi-Fi сети
    let udp_thread = {
        let stop_udp = Arc::clone(&stop);
        let advertise = DiscoveredSyncDevice {
            name: device_name,
            ip,
            port,
            platform: std::env::consts::OS.to_string(),
        };
        let advertise_json = serde_json::to_vec(&advertise).unwrap_or_default();

        thread::spawn(move || {
            let Ok(udp) = UdpSocket::bind(("0.0.0.0", DISCOVERY_PORT)) else {
                return;
            };
            let _ = udp.set_read_timeout(Some(Duration::from_millis(160)));
            let mut buf = [0u8; 256];
            while !stop_udp.load(Ordering::Acquire) {
                if let Ok((len, src)) = udp.recv_from(&mut buf) {
                    if &buf[..len] == DISCOVERY_MAGIC {
                        let _ = udp.send_to(&advertise_json, src);
                    }
                }
            }
        })
    };

    if let Ok(mut slot) = active_host_slot().lock() {
        *slot = Some(ActiveSyncHost {
            stop,
            http_thread: Some(http_thread),
            udp_thread: Some(udp_thread),
        });
    }

    Ok(info)
}

pub fn discover_lan_hosts() -> Result<Vec<DiscoveredSyncDevice>, String> {
    let udp = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    udp.set_broadcast(true).map_err(|e| e.to_string())?;
    udp.set_read_timeout(Some(Duration::from_millis(200)))
        .map_err(|e| e.to_string())?;

    let mut targets: Vec<SocketAddr> = vec![
        SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), DISCOVERY_PORT),
    ];
    if let Some(local) = detect_local_ipv4() {
        let octets = local.octets();
        let subnet_bcast = Ipv4Addr::new(octets[0], octets[1], octets[2], 255);
        targets.push(SocketAddr::new(IpAddr::V4(subnet_bcast), DISCOVERY_PORT));
    }

    for target in &targets {
        let _ = udp.send_to(DISCOVERY_MAGIC, target);
    }

    let deadline = Instant::now() + Duration::from_millis(1100);
    let mut found = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut buf = [0u8; 1024];

    while Instant::now() < deadline {
        match udp.recv_from(&mut buf) {
            Ok((len, src)) => {
                if let Ok(mut dev) = serde_json::from_slice::<DiscoveredSyncDevice>(&buf[..len]) {
                    if dev.ip.is_empty() || dev.ip == "127.0.0.1" {
                        dev.ip = src.ip().to_string();
                    }
                    let key = format!("{}:{}", dev.ip, dev.port);
                    if seen.insert(key) {
                        found.push(dev);
                    }
                }
            }
            Err(_) => {
                // Повторим еще один широковещательный пинг на случай потери UDP-пакета
                if Instant::now() + Duration::from_millis(550) < deadline {
                    for target in &targets {
                        let _ = udp.send_to(DISCOVERY_MAGIC, target);
                    }
                }
            }
        }
    }

    Ok(found)
}

pub fn fetch_lan_snapshot(ip: &str, port: u16, pin: &str) -> Result<AbyssSyncSnapshot, String> {
    let clean_ip = ip
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .trim_end_matches('/')
        .trim_start_matches('[')
        .trim_end_matches(']');
    let parsed_ip: IpAddr = clean_ip
        .parse()
        .map_err(|_| format!("Некорректный IP-адрес устройства: {}", clean_ip))?;
    let is_lan_ip = match parsed_ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
    };
    if !is_lan_ip {
        return Err("LAN-синхронизация разрешена только для адресов локальной сети".to_string());
    }
    let clean_pin = pin.trim();
    if clean_pin.is_empty() || !clean_pin.chars().all(|c| c.is_ascii_digit()) {
        return Err("Некорректный PIN-код".to_string());
    }
    let addr = SocketAddr::new(parsed_ip, port);
    let url = format!("http://{}/sync?pin={}", addr, clean_pin);

    let lan_client = reqwest::blocking::Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| format!("Ошибка создания LAN HTTP-клиента: {}", e))?;

    let resp = lan_client
        .get(&url)
        .timeout(Duration::from_secs(10))
        .send()
        .map_err(|e| format!("Не удалось подключиться к {}:{} ({})", clean_ip, port, e))?;

    if resp.status().as_u16() == 403 {
        return Err("Неверный 4-значный PIN-код".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("Устройство вернуло ошибку HTTP {}", resp.status().as_u16()));
    }

    resp.json::<AbyssSyncSnapshot>()
        .map_err(|e| format!("Ошибка чтения данных синхронизации: {}", e))
}

// ─── Защищённая облачная синхронизация через Supabase Edge Function ─────────

const EDGE_API_URL: &str = "https://qahvmioaytmvuguxrrdk.supabase.co/functions/v1/abyss-cloud-api";
const SUPABASE_KEY: &str = "sb_publishable_QthZ0YbTQU-HLVaZUj6rNA_REY1sOsE";

static LAST_CLOUD_UPDATED_AT: OnceLock<Mutex<Option<(String, String)>>> = OnceLock::new();

fn last_cloud_stamp_slot() -> &'static Mutex<Option<(String, String)>> {
    LAST_CLOUD_UPDATED_AT.get_or_init(|| Mutex::new(None))
}

fn edge_sync_post(
    yandex_token: &str,
    body: &serde_json::Value,
    timeout_secs: u64,
) -> Result<serde_json::Value, String> {
    let token = yandex_token.trim();
    if token.is_empty() {
        return Err("Войдите в Яндекс ID для облачной синхронизации".to_string());
    }

    let mut last_err = String::new();
    for attempt in 0..2 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(450));
        }
        let client = providers::shared_http_client();
        let resp = match client
            .post(EDGE_API_URL)
            .timeout(Duration::from_secs(timeout_secs))
            .header("apikey", SUPABASE_KEY)
            .header("X-Yandex-Token", token)
            .header("Content-Type", "application/json")
            .json(body)
            .send()
        {
            Ok(r) => r,
            Err(e) => {
                if e.is_connect() || e.is_request() || e.is_timeout() {
                    providers::rebuild_shared_http_client();
                }
                last_err = format!("Ошибка сети облака: {}", e);
                continue;
            }
        };

        let code = resp.status().as_u16();
        let text = resp.text().unwrap_or_default();
        if ! (200..300).contains(&code) {
            if code == 429 || code >= 500 {
                trigger_cloud_backoff(30);
            }
            let parsed_err = serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(|s| s.to_string()))
                .unwrap_or(text);
            return Err(format!("Cloud HTTP {}: {}", code, parsed_err));
        }

        clear_cloud_backoff();
        return serde_json::from_str::<serde_json::Value>(&text)
            .map_err(|e| format!("Ошибка разбора ответа облака: {}", e));
    }

    trigger_cloud_backoff(20);
    Err(last_err)
}

pub fn cloud_pull_snapshot(
    yandex_token: &str,
    yandex_uid: &str,
) -> Result<Option<AbyssSyncSnapshot>, String> {
    let uid = yandex_uid.trim();
    if uid.is_empty() || yandex_token.trim().is_empty() || is_cloud_backed_off() {
        return Ok(None);
    }

    let prev_stamp = last_cloud_stamp_slot()
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .filter(|(cached_uid, _)| cached_uid == uid)
        .map(|(_, st)| st);

    let val = edge_sync_post(
        yandex_token,
        &serde_json::json!({
            "action": "sync_pull_snapshot",
            "prevStamp": prev_stamp,
        }),
        10,
    )?;

    if val.get("upToDate").and_then(|v| v.as_bool()).unwrap_or(false) {
        return Ok(None);
    }

    let Some(snap_val) = val.get("snapshot").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let snapshot: AbyssSyncSnapshot = serde_json::from_value(snap_val.clone())
        .map_err(|e| format!("Ошибка разбора облачного профиля: {}", e))?;

    if let Some(stamp) = val.get("updatedAt").and_then(|v| v.as_str()) {
        if let Ok(mut guard) = last_cloud_stamp_slot().lock() {
            *guard = Some((uid.to_string(), stamp.to_string()));
        }
    }

    Ok(Some(snapshot))
}

// ─── Cloud-First V2: раздельные таблицы и Handoff ────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudPlaybackState {
    pub device_id: String,
    pub device_name: String,
    pub current_track: Option<TrackItem>,
    #[serde(default)]
    pub queue_tracks: Vec<TrackItem>,
    pub position_sec: u64,
    pub is_playing: bool,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SupabaseFavoriteRow {
    track: TrackItem,
    is_liked: bool,
    updated_at: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct SupabasePlaylistRow {
    id: String,
    name: String,
    cover_url: Option<String>,
    #[serde(default)]
    tracks: Vec<TrackItem>,
    #[serde(default)]
    deleted: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct SupabaseUserPrefsRow {
    theme_id: Option<String>,
    is_night_mode: Option<bool>,
    wave_settings: Option<serde_json::Value>,
    #[serde(default)]
    liked_artists: Vec<String>,
    eq_gains: Option<Vec<f32>>,
    crossfade_ms: Option<u32>,
    #[serde(default)]
    play_history: Vec<SyncPlayHistoryRow>,
    #[serde(default)]
    artist_stats: Vec<SyncArtistStatRow>,
    #[serde(default)]
    disliked_tracks: Vec<SyncDislikedRow>,
    hide_ai_tracks: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
struct SupabasePlaybackRow {
    device_id: String,
    device_name: String,
    current_track: Option<TrackItem>,
    #[serde(default)]
    queue_tracks: Vec<TrackItem>,
    #[serde(default)]
    position_sec: i64,
    #[serde(default)]
    is_playing: bool,
    updated_at: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct V2Stamp {
    uid: String,
    fav_stamp: Option<String>,
    pl_stamp: Option<String>,
    prefs_stamp: Option<String>,
}

static LAST_V2_STAMP: OnceLock<Mutex<Option<V2Stamp>>> = OnceLock::new();

fn last_v2_stamp_slot() -> &'static Mutex<Option<V2Stamp>> {
    LAST_V2_STAMP.get_or_init(|| Mutex::new(None))
}

static CLOUD_BACKOFF_UNTIL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn is_cloud_backed_off() -> bool {
    let until = CLOUD_BACKOFF_UNTIL.load(Ordering::Relaxed);
    until > 0 && now_unix_secs() < until
}

fn trigger_cloud_backoff(seconds: u64) {
    CLOUD_BACKOFF_UNTIL.store(now_unix_secs() + seconds, Ordering::Relaxed);
}

fn clear_cloud_backoff() {
    CLOUD_BACKOFF_UNTIL.store(0, Ordering::Relaxed);
}

#[derive(Debug, Clone, Default)]
struct LastPlaybackPush {
    uid: String,
    track_id: String,
    queue_sig: String,
    is_playing: bool,
    position_sec: u64,
}

static LAST_PLAYBACK_PUSH: OnceLock<Mutex<Option<LastPlaybackPush>>> = OnceLock::new();

fn last_playback_push_slot() -> &'static Mutex<Option<LastPlaybackPush>> {
    LAST_PLAYBACK_PUSH.get_or_init(|| Mutex::new(None))
}

pub fn clear_cloud_sync_caches() {
    if let Ok(mut g) = last_v2_stamp_slot().lock() {
        *g = None;
    }
    if let Ok(mut g) = last_playback_push_slot().lock() {
        *g = None;
    }
    if let Ok(mut g) = last_cloud_stamp_slot().lock() {
        *g = None;
    }
    clear_cloud_backoff();
}

enum V2TableKind {
    Favorites,
    Playlists,
    Prefs,
}

fn record_pushed_v2_stamp(uid: &str, kind: V2TableKind, stamp: String) {
    let uid = uid.trim();
    let stamp = stamp.trim();
    if uid.is_empty() || stamp.is_empty() {
        return;
    }
    // Продвигаем локальную метку только для уже синхронизированной таблицы этого uid,
    // чтобы собственный push не вызывал повторную загрузку всех строк в cloud_pull_v2,
    // а первичная синхронизация на новом устройстве/сессии по-прежнему загружала всё.
    if let Ok(mut guard) = last_v2_stamp_slot().lock() {
        let Some(ref mut cur) = *guard else {
            return;
        };
        if cur.uid != uid {
            return;
        }
        let target = match kind {
            V2TableKind::Favorites => &mut cur.fav_stamp,
            V2TableKind::Playlists => &mut cur.pl_stamp,
            V2TableKind::Prefs => &mut cur.prefs_stamp,
        };
        if let Some(existing) = target.as_deref() {
            let new_ts = providers::parse_iso8601_to_unix_ms(stamp);
            let old_ts = providers::parse_iso8601_to_unix_ms(existing);
            let should_advance = match (new_ts, old_ts) {
                (Some(n), Some(o)) => n >= o,
                _ => stamp >= existing,
            };
            if should_advance {
                *target = Some(stamp.to_string());
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn cloud_push_playback(
    yandex_token: &str,
    uid: &str,
    device_id: &str,
    device_name: &str,
    current_track: Option<&TrackItem>,
    queue_tracks: &[TrackItem],
    position_sec: u64,
    is_playing: bool,
) -> Result<(), String> {
    let uid = uid.trim();
    if uid.is_empty() || yandex_token.trim().is_empty() || is_cloud_backed_off() {
        return Ok(());
    }
    let playable_current = current_track.filter(|t| t.source_type != "local");
    let Some(cur) = playable_current else {
        return Ok(());
    };

    let playable_queue: Vec<&TrackItem> = queue_tracks
        .iter()
        .filter(|t| t.source_type != "local")
        .take(25)
        .collect();
    let queue_sig = playable_queue
        .iter()
        .map(|t| t.id.as_str())
        .collect::<Vec<_>>()
        .join(",");

    let prev = last_playback_push_slot()
        .lock()
        .ok()
        .and_then(|g| g.clone());

    if let Some(ref p) = prev {
        if p.uid == uid && p.track_id == cur.id && p.queue_sig == queue_sig {
            if p.is_playing == is_playing && p.position_sec.abs_diff(position_sec) < 2 {
                return Ok(());
            }
            let _ = edge_sync_post(
                yandex_token,
                &serde_json::json!({
                    "action": "sync_push_playback",
                    "patchOnly": true,
                    "deviceId": device_id,
                    "deviceName": device_name,
                    "positionSec": position_sec as i64,
                    "isPlaying": is_playing,
                }),
                8,
            )?;
            if let Ok(mut guard) = last_playback_push_slot().lock() {
                *guard = Some(LastPlaybackPush {
                    uid: uid.to_string(),
                    track_id: cur.id.clone(),
                    queue_sig,
                    is_playing,
                    position_sec,
                });
            }
            return Ok(());
        }
    }

    let _ = edge_sync_post(
        yandex_token,
        &serde_json::json!({
            "action": "sync_push_playback",
            "patchOnly": false,
            "deviceId": device_id,
            "deviceName": device_name,
            "currentTrack": cur,
            "queueTracks": playable_queue,
            "positionSec": position_sec as i64,
            "isPlaying": is_playing,
        }),
        10,
    )?;

    if let Ok(mut guard) = last_playback_push_slot().lock() {
        *guard = Some(LastPlaybackPush {
            uid: uid.to_string(),
            track_id: cur.id.clone(),
            queue_sig,
            is_playing,
            position_sec,
        });
    }
    Ok(())
}

pub fn cloud_pull_playback(
    yandex_token: &str,
    uid: &str,
    my_device_id: &str,
) -> Result<Option<CloudPlaybackState>, String> {
    let uid = uid.trim();
    if uid.is_empty() || yandex_token.trim().is_empty() || is_cloud_backed_off() {
        return Ok(None);
    }
    let val = edge_sync_post(
        yandex_token,
        &serde_json::json!({ "action": "sync_pull_playback" }),
        8,
    )?;
    let Some(pb_val) = val.get("playback").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let row: SupabasePlaybackRow = serde_json::from_value(pb_val.clone())
        .map_err(|e| format!("Ошибка разбора playback_state: {}", e))?;

    if row.device_id == my_device_id {
        return Ok(None);
    }

    // Another device updated playback in cloud — clear local diff cache so our next push sends full state
    if let Ok(mut guard) = last_playback_push_slot().lock() {
        *guard = None;
    }

    if row.current_track.is_none() {
        return Ok(None);
    }

    Ok(Some(CloudPlaybackState {
        device_id: row.device_id,
        device_name: row.device_name,
        current_track: row.current_track,
        queue_tracks: row.queue_tracks,
        position_sec: row.position_sec.max(0) as u64,
        is_playing: row.is_playing,
        updated_at: row.updated_at,
    }))
}

pub fn cloud_push_favorite(
    yandex_token: &str,
    uid: &str,
    track: &TrackItem,
    is_liked: bool,
) -> Result<(), String> {
    let uid = uid.trim();
    if uid.is_empty() || yandex_token.trim().is_empty() {
        return Ok(());
    }
    let val = edge_sync_post(
        yandex_token,
        &serde_json::json!({
            "action": "sync_push_favorite",
            "track": track,
            "isLiked": is_liked,
        }),
        10,
    )?;
    if let Some(stamp) = val.get("updatedAt").and_then(|v| v.as_str()) {
        record_pushed_v2_stamp(uid, V2TableKind::Favorites, stamp.to_string());
    }
    Ok(())
}

pub fn cloud_push_favorites_batch(
    yandex_token: &str,
    uid: &str,
    tracks: &[TrackItem],
) -> Result<(), String> {
    let uid = uid.trim();
    if uid.is_empty() || yandex_token.trim().is_empty() || tracks.is_empty() {
        return Ok(());
    }
    let mut seen = std::collections::HashSet::new();
    let unique_online: Vec<&TrackItem> = tracks
        .iter()
        .filter(|t| t.source_type != "local" && seen.insert(t.id.as_str()))
        .collect();
    if unique_online.is_empty() {
        return Ok(());
    }
    let mut latest_stamp: Option<(i64, String)> = None;
    for chunk in unique_online.chunks(150) {
        let val = edge_sync_post(
            yandex_token,
            &serde_json::json!({
                "action": "sync_push_favorites_batch",
                "tracks": chunk,
            }),
            15,
        )?;
        if let Some(st) = val.get("updatedAt").and_then(|v| v.as_str()) {
            let ts = providers::parse_iso8601_to_unix_ms(st).unwrap_or(0);
            if latest_stamp.as_ref().map_or(true, |(cur_ts, _)| ts >= *cur_ts) {
                latest_stamp = Some((ts, st.to_string()));
            }
        }
    }
    if let Some((_, stamp)) = latest_stamp {
        record_pushed_v2_stamp(uid, V2TableKind::Favorites, stamp);
    }
    Ok(())
}

pub fn cloud_push_playlist(
    yandex_token: &str,
    uid: &str,
    playlist: &PlaylistItem,
    tracks: &[TrackItem],
    deleted: bool,
) -> Result<(), String> {
    let uid = uid.trim();
    if uid.is_empty() || yandex_token.trim().is_empty() {
        return Ok(());
    }
    let online_tracks: Vec<&TrackItem> = tracks
        .iter()
        .filter(|t| t.source_type != "local")
        .collect();
    let val = edge_sync_post(
        yandex_token,
        &serde_json::json!({
            "action": "sync_push_playlist",
            "id": playlist.id,
            "name": playlist.name,
            "coverUrl": playlist.cover_url,
            "tracks": online_tracks,
            "deleted": deleted,
        }),
        12,
    )?;
    if let Some(stamp) = val.get("updatedAt").and_then(|v| v.as_str()) {
        record_pushed_v2_stamp(uid, V2TableKind::Playlists, stamp.to_string());
    }
    Ok(())
}

pub fn cloud_push_user_prefs(
    yandex_token: &str,
    uid: &str,
    prefs: &CloudUserPrefsData,
) -> Result<(), String> {
    let uid = uid.trim();
    if uid.is_empty() || yandex_token.trim().is_empty() {
        return Ok(());
    }
    let val = edge_sync_post(
        yandex_token,
        &serde_json::json!({
            "action": "sync_push_user_prefs",
            "prefs": prefs,
        }),
        12,
    )?;
    if let Some(stamp) = val.get("updatedAt").and_then(|v| v.as_str()) {
        record_pushed_v2_stamp(uid, V2TableKind::Prefs, stamp.to_string());
    }
    Ok(())
}

pub enum CloudV2PullResult {
    UpToDate,
    EmptyInCloud,
    Updated {
        favs: Vec<(TrackItem, bool)>,
        favs_fetched: bool,
        playlists: Vec<CloudPlaylistRowData>,
        prefs: Option<CloudUserPrefsData>,
    },
}

pub fn cloud_pull_v2(yandex_token: &str, uid: &str) -> Result<CloudV2PullResult, String> {
    let uid = uid.trim();
    if uid.is_empty() || yandex_token.trim().is_empty() || is_cloud_backed_off() {
        return Ok(CloudV2PullResult::UpToDate);
    }

    let prev_stamp = last_v2_stamp_slot()
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .filter(|prev| prev.uid == uid);

    let val = edge_sync_post(
        yandex_token,
        &serde_json::json!({
            "action": "sync_pull_v2",
            "prevFavStamp": prev_stamp.as_ref().and_then(|p| p.fav_stamp.clone()),
            "prevPlStamp": prev_stamp.as_ref().and_then(|p| p.pl_stamp.clone()),
            "prevPrefsStamp": prev_stamp.as_ref().and_then(|p| p.prefs_stamp.clone()),
        }),
        14,
    )?;

    let status = val.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if status == "empty" {
        return Ok(CloudV2PullResult::EmptyInCloud);
    }
    if status == "up_to_date" {
        return Ok(CloudV2PullResult::UpToDate);
    }

    let next_stamp = V2Stamp {
        uid: uid.to_string(),
        fav_stamp: val.get("favStamp").and_then(|v| v.as_str()).map(|s| s.to_string()),
        pl_stamp: val.get("plStamp").and_then(|v| v.as_str()).map(|s| s.to_string()),
        prefs_stamp: val.get("prefsStamp").and_then(|v| v.as_str()).map(|s| s.to_string()),
    };

    let favs_fetched = val
        .get("favsFetched")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let favs_raw: Vec<SupabaseFavoriteRow> = if favs_fetched {
        match val.get("favs") {
            Some(v) => serde_json::from_value(v.clone())
                .map_err(|e| format!("Ошибка разбора избранного из облака: {}", e))?,
            None => return Err("Облако вернуло favsFetched=true без массива favs".to_string()),
        }
    } else {
        Vec::new()
    };
    let favs: Vec<(TrackItem, bool)> = favs_raw
        .into_iter()
        .map(|mut r| {
            if r.is_liked && r.track.favorited_at.is_none() {
                r.track.favorited_at = r
                    .updated_at
                    .as_deref()
                    .and_then(providers::parse_iso8601_to_unix_ms);
            }
            (r.track, r.is_liked)
        })
        .collect();

    let playlists_raw: Vec<SupabasePlaylistRow> = match val.get("playlists") {
        Some(v) if !v.is_null() => serde_json::from_value(v.clone())
            .map_err(|e| format!("Ошибка разбора плейлистов из облака: {}", e))?,
        _ => Vec::new(),
    };
    let playlists: Vec<CloudPlaylistRowData> = playlists_raw
        .into_iter()
        .map(|r| CloudPlaylistRowData {
            id: r.id,
            name: r.name,
            cover_url: r.cover_url,
            tracks: r.tracks,
            deleted: r.deleted,
        })
        .collect();

    let prefs_raw: Option<SupabaseUserPrefsRow> = match val.get("prefs") {
        Some(v) if !v.is_null() => Some(
            serde_json::from_value(v.clone())
                .map_err(|e| format!("Ошибка разбора настроек из облака: {}", e))?,
        ),
        _ => None,
    };
    let prefs = prefs_raw.map(|r| CloudUserPrefsData {
        theme_id: r.theme_id,
        is_night_mode: r.is_night_mode,
        wave_settings: r.wave_settings,
        liked_artists: r.liked_artists,
        eq_gains: r.eq_gains,
        crossfade_ms: r.crossfade_ms,
        play_history: r.play_history,
        artist_stats: r.artist_stats,
        disliked_tracks: r.disliked_tracks,
        hide_ai_tracks: r.hide_ai_tracks,
    });

    if let Ok(mut guard) = last_v2_stamp_slot().lock() {
        *guard = Some(next_stamp);
    }

    Ok(CloudV2PullResult::Updated {
        favs,
        favs_fetched,
        playlists,
        prefs,
    })
}

pub fn cloud_wipe_account(
    yandex_token: &str,
    uid: &str,
    wipe_library: bool,
    wipe_prefs: bool,
) -> Result<(), String> {
    if uid.trim().is_empty() || yandex_token.trim().is_empty() {
        return Ok(());
    }
    clear_cloud_sync_caches();
    let _ = edge_sync_post(
        yandex_token,
        &serde_json::json!({
            "action": "sync_wipe_account",
            "wipeLibrary": wipe_library,
            "wipePrefs": wipe_prefs,
        }),
        14,
    )?;
    clear_cloud_sync_caches();
    Ok(())
}

pub fn build_cloud_user_prefs(
    conn: &rusqlite::Connection,
    frontend_prefs: &FrontendSyncPrefs,
) -> CloudUserPrefsData {
    let eq_gains = crate::db::get_setting(conn, "eq_gains")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Vec<f32>>(&s).ok())
        .and_then(|v| crate::audio::migrate_eq_gains(&v))
        .map(|arr| arr.to_vec());
    let crossfade_ms = crate::db::get_setting(conn, "crossfade_ms")
        .ok()
        .flatten()
        .and_then(|s| s.parse::<u32>().ok());
    let play_history = crate::db::get_play_history_rows(conn).unwrap_or_default();
    let artist_stats = crate::db::get_artist_stats_rows(conn).unwrap_or_default();
    let disliked_tracks = crate::db::get_disliked_track_rows(conn).unwrap_or_default();
    let hide_ai_tracks = crate::db::get_setting(conn, "hide_ai_tracks")
        .ok()
        .flatten()
        .map(|s| s == "1" || s.eq_ignore_ascii_case("true"));

    CloudUserPrefsData {
        theme_id: frontend_prefs.theme_id.clone(),
        is_night_mode: frontend_prefs.is_night_mode,
        wave_settings: frontend_prefs.wave_settings.clone(),
        liked_artists: frontend_prefs.liked_artists.clone(),
        eq_gains,
        crossfade_ms,
        play_history,
        artist_stats,
        disliked_tracks,
        hide_ai_tracks,
    }
}

pub fn push_all_v2_from_db(
    yandex_token: &str,
    uid: &str,
    fav_tracks: &[TrackItem],
    playlists: &[(PlaylistItem, Vec<TrackItem>)],
    prefs: &CloudUserPrefsData,
) -> Result<(), String> {
    cloud_push_favorites_batch(yandex_token, uid, fav_tracks)?;
    for (pl, tracks) in playlists {
        cloud_push_playlist(yandex_token, uid, pl, tracks, false)?;
    }
    cloud_push_user_prefs(yandex_token, uid, prefs)?;
    Ok(())
}

pub fn cloud_sync_pull(
    db: &Mutex<rusqlite::Connection>,
    yandex_token: &str,
) -> Result<Option<SyncImportSummary>, String> {
    let token = yandex_token.trim();
    if token.is_empty() {
        return Ok(None);
    }
    let uid = providers::get_yandex_account_uid(token)?;
    let pull_result = cloud_pull_v2(token, &uid)?;

    match pull_result {
        CloudV2PullResult::UpToDate => Ok(None),
        CloudV2PullResult::Updated {
            favs,
            favs_fetched,
            playlists,
            prefs,
        } => {
            let mut conn = db.lock().unwrap_or_else(|e| e.into_inner());
            let summary = crate::db::apply_cloud_v2_to_cache(
                &mut conn,
                &favs,
                favs_fetched,
                &playlists,
                prefs.as_ref(),
            )?;
            Ok(Some(summary))
        }
        CloudV2PullResult::EmptyInCloud => {
            let Some(legacy) = cloud_pull_snapshot(token, &uid)? else {
                return Ok(None);
            };
            let (summary, fav_tracks, playlists, cloud_prefs) = {
                let mut conn = db.lock().unwrap_or_else(|e| e.into_inner());
                let summary = crate::db::import_sync_snapshot(&mut conn, &legacy)?;
                let mut favs = crate::db::get_all_favorite_tracks(&conn)?;
                for t in &summary.frontend_prefs.online_favs {
                    if !favs.iter().any(|existing| existing.id == t.id) {
                        favs.push(t.clone());
                    }
                }
                let playlists = crate::db::get_all_playlists_with_tracks(&conn)?;
                let cloud_prefs = build_cloud_user_prefs(&conn, &summary.frontend_prefs);
                (summary, favs, playlists, cloud_prefs)
            };
            let token_seed = token.to_string();
            let uid_seed = uid;
            thread::spawn(move || {
                let _ = push_all_v2_from_db(
                    &token_seed,
                    &uid_seed,
                    &fav_tracks,
                    &playlists,
                    &cloud_prefs,
                );
            });
            Ok(Some(summary))
        }
    }
}
