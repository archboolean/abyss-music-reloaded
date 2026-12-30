use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DISCORD_APP_ID: &str = "1577728655059058710";
pub const DEFAULT_TG_BUTTON_URL: &str = "https://t.me/abyssmus1c";
pub const DEFAULT_TG_BUTTON_LABEL: &str = "Слушать";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscordRpcPayload {
    pub enabled: bool,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub cover_url: Option<String>,
    pub is_playing: bool,
    pub position_sec: u64,
    pub duration_sec: u64,
    #[serde(default)]
    pub button_url: Option<String>,
    #[serde(default)]
    pub button_label: Option<String>,
}

enum RpcCommand {
    Update(DiscordRpcPayload),
    Clear,
}

pub struct DiscordRpcClient {
    tx: mpsc::SyncSender<RpcCommand>,
    status: Arc<Mutex<String>>,
}

#[cfg(windows)]
type IpcStream = std::fs::File;

#[cfg(unix)]
type IpcStream = std::os::unix::net::UnixStream;

struct DiscordPipe {
    stream: IpcStream,
    client_id: String,
    nonce: u64,
}

impl DiscordPipe {
    fn connect(client_id: &str) -> Result<Self, String> {
        let mut stream = open_discord_ipc_stream()?;
        let handshake = json!({
            "v": 1,
            "client_id": client_id,
        });
        write_frame(&mut stream, 0, &handshake)?;
        let (_, resp) = read_frame(&mut stream)?;
        if resp.get("evt").and_then(|v| v.as_str()) == Some("ERROR") {
            let msg = resp
                .pointer("/data/message")
                .and_then(|v| v.as_str())
                .unwrap_or("Неверный Discord Application ID");
            return Err(msg.to_string());
        }

        Ok(Self {
            stream,
            client_id: client_id.to_string(),
            nonce: 1,
        })
    }

    fn set_activity(&mut self, payload: &DiscordRpcPayload) -> Result<String, String> {
        match self.send_activity_inner(payload, true, true) {
            Ok(()) => return Ok("Подключено к Discord • Кнопка активна".to_string()),
            Err(err) => {
                if err.contains("type") || err.contains("Invalid") {
                    if self.send_activity_inner(payload, false, true).is_ok() {
                        return Ok("Подключено к Discord • Кнопка активна".to_string());
                    }
                }
                if err.contains("button") || err.contains("Invalid") {
                    if self.send_activity_inner(payload, true, false).is_ok() {
                        return Ok(format!("Подключено к Discord (кнопка отклонена: {})", err));
                    }
                    if self.send_activity_inner(payload, false, false).is_ok() {
                        return Ok(format!("Подключено к Discord (кнопка отклонена: {})", err));
                    }
                }
                return Err(err);
            }
        }
    }

    fn send_activity_inner(
        &mut self,
        payload: &DiscordRpcPayload,
        include_type: bool,
        include_buttons: bool,
    ) -> Result<(), String> {
        self.nonce += 1;
        let pid = std::process::id();

        let activity = if let Some(ref title) = payload.title {
            let details = pad_min_discord_len(&truncate_str(title, 120));
            let state = payload
                .artist
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .map(|s| pad_min_discord_len(&truncate_str(s, 120)))
                .unwrap_or_else(|| "Неизвестный исполнитель".to_string());

            let mut act = json!({
                "details": details,
                "state": if payload.is_playing { state } else { format!("{} • На паузе", state) },
            });
            if include_type {
                act["type"] = json!(2);
            }

            if payload.is_playing && payload.duration_sec > 0 {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let pos = payload.position_sec.min(payload.duration_sec);
                let start = now.saturating_sub(pos);
                let end = start.saturating_add(payload.duration_sec);
                act["timestamps"] = json!({
                    "start": start,
                    "end": end,
                });
            }

            let large_text = payload
                .album
                .as_deref()
                .filter(|s| !s.trim().is_empty() && *s != "Яндекс Музыка" && *s != "Локальная медиатека")
                .map(|s| truncate_str(s, 120))
                .unwrap_or_else(|| "Abyss Music".to_string());

            let mut assets = json!({
                "large_text": large_text,
                "small_text": if payload.is_playing { "Слушает в Abyss Music" } else { "На паузе" },
            });

            if let Some(ref cover) = payload.cover_url {
                if cover.starts_with("https://") || cover.starts_with("http://") {
                    assets["large_image"] = json!(cover);
                }
            }

            act["assets"] = assets;

            if include_buttons {
                let raw_url = payload
                    .button_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(DEFAULT_TG_BUTTON_URL);
                let normalized_url = if raw_url.starts_with("https://") || raw_url.starts_with("http://") {
                    raw_url.to_string()
                } else if raw_url.starts_with("t.me/") {
                    format!("https://{}", raw_url)
                } else if let Some(handle) = raw_url.strip_prefix('@') {
                    let h = handle.trim();
                    if h.is_empty() {
                        DEFAULT_TG_BUTTON_URL.to_string()
                    } else {
                        format!("https://t.me/{}", h)
                    }
                } else {
                    DEFAULT_TG_BUTTON_URL.to_string()
                };

                let label = payload
                    .button_label
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(DEFAULT_TG_BUTTON_LABEL);

                if normalized_url.starts_with("https://") || normalized_url.starts_with("http://") {
                    act["buttons"] = json!([
                        {
                            "label": truncate_utf8_bytes(label, 32),
                            "url": normalized_url,
                        }
                    ]);
                }
            }

            Some(act)
        } else {
            None
        };

        let frame = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": pid,
                "activity": activity,
            },
            "nonce": format!("abyss-{}", self.nonce),
        });

        write_frame(&mut self.stream, 1, &frame)?;
        let (_, resp) = read_frame(&mut self.stream)?;
        if resp.get("evt").and_then(|v| v.as_str()) == Some("ERROR") {
            let msg = resp
                .pointer("/data/message")
                .and_then(|v| v.as_str())
                .unwrap_or("Ошибка SET_ACTIVITY");
            return Err(format!("Discord вернул ошибку: {}", msg));
        }
        Ok(())
    }

    fn clear_activity(&mut self) -> Result<(), String> {
        self.nonce += 1;
        let frame = json!({
            "cmd": "SET_ACTIVITY",
            "args": {
                "pid": std::process::id(),
                "activity": Value::Null,
            },
            "nonce": format!("abyss-{}", self.nonce),
        });
        write_frame(&mut self.stream, 1, &frame)?;
        let _ = read_frame(&mut self.stream);
        Ok(())
    }
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    let trimmed = s.trim();
    if trimmed.len() <= max_bytes {
        return trimmed.to_string();
    }
    let ellipsis = '…';
    let limit = max_bytes.saturating_sub(ellipsis.len_utf8());
    let mut out = String::new();
    for ch in trimmed.chars() {
        if out.len() + ch.len_utf8() > limit {
            break;
        }
        out.push(ch);
    }
    out.push(ellipsis);
    out
}

fn pad_min_discord_len(s: &str) -> String {
    let trimmed = s.trim();
    match trimmed.chars().count() {
        0 => "\u{200B}\u{200B}".to_string(),
        1 => format!("{}\u{200B}", trimmed),
        _ => trimmed.to_string(),
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

#[cfg(windows)]
fn open_discord_ipc_stream() -> Result<IpcStream, String> {
    use std::fs::OpenOptions;
    for i in 0..10 {
        let path = format!(r"\\.\pipe\discord-ipc-{}", i);
        if let Ok(file) = OpenOptions::new().read(true).write(true).open(&path) {
            return Ok(file);
        }
    }
    Err("Discord не запущен (откройте клиент Discord)".to_string())
}

#[cfg(unix)]
fn open_discord_ipc_stream() -> Result<IpcStream, String> {
    use std::os::unix::net::UnixStream;
    let base_dirs = [
        std::env::var("XDG_RUNTIME_DIR").ok(),
        std::env::var("TMPDIR").ok(),
        Some("/tmp".to_string()),
    ];
    for dir in base_dirs.into_iter().flatten() {
        for i in 0..10 {
            let path = format!("{}/discord-ipc-{}", dir.trim_end_matches('/'), i);
            if let Ok(stream) = UnixStream::connect(&path) {
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(5)));
                let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(5)));
                return Ok(stream);
            }
        }
    }
    Err("Discord не запущен (откройте клиент Discord)".to_string())
}

fn write_frame(stream: &mut IpcStream, op: u32, payload: &Value) -> Result<(), String> {
    let json_bytes = serde_json::to_vec(payload).map_err(|e| e.to_string())?;
    let len = json_bytes.len() as u32;
    let mut buf = Vec::with_capacity(8 + json_bytes.len());
    buf.extend_from_slice(&op.to_le_bytes());
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(&json_bytes);
    stream.write_all(&buf).map_err(|e| e.to_string())?;
    stream.flush().map_err(|e| e.to_string())
}

#[cfg(windows)]
fn wait_pipe_readable(stream: &IpcStream, deadline: std::time::Instant) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;

    #[link(name = "kernel32")]
    extern "system" {
        fn PeekNamedPipe(
            h_named_pipe: *mut std::ffi::c_void,
            lp_buffer: *mut std::ffi::c_void,
            n_buffer_size: u32,
            lp_bytes_read: *mut u32,
            lp_total_bytes_avail: *mut u32,
            lp_bytes_left_this_message: *mut u32,
        ) -> i32;
    }

    let handle = stream.as_raw_handle();
    loop {
        let mut avail: u32 = 0;
        let ok = unsafe {
            PeekNamedPipe(
                handle,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut avail,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err("Discord IPC pipe closed".to_string());
        }
        if avail > 0 {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            return Err("Discord IPC read timeout".to_string());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn read_exact_bounded(
    stream: &mut IpcStream,
    buf: &mut [u8],
    timeout: std::time::Duration,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let deadline = std::time::Instant::now() + timeout;
        let mut offset = 0usize;
        while offset < buf.len() {
            wait_pipe_readable(stream, deadline)?;
            let n = stream.read(&mut buf[offset..]).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("Discord IPC unexpected EOF".to_string());
            }
            offset += n;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = timeout;
        stream.read_exact(buf).map_err(|e| e.to_string())
    }
}

fn read_frame(stream: &mut IpcStream) -> Result<(u32, Value), String> {
    let read_timeout = std::time::Duration::from_secs(4);
    for _ in 0..8 {
        let mut header = [0u8; 8];
        read_exact_bounded(stream, &mut header, read_timeout)?;
        let op = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > 1024 * 1024 {
            return Err("Discord IPC frame too large".to_string());
        }
        let mut body = vec![0u8; len];
        if len > 0 {
            read_exact_bounded(stream, &mut body, read_timeout)?;
        }
        if op == 2 {
            return Err("Discord IPC closed connection".to_string());
        }
        if op == 3 {
            // PING -> reply PONG (op == 4) with the same payload
            let mut pong = Vec::with_capacity(8 + body.len());
            pong.extend_from_slice(&4u32.to_le_bytes());
            pong.extend_from_slice(&(body.len() as u32).to_le_bytes());
            pong.extend_from_slice(&body);
            stream.write_all(&pong).map_err(|e| e.to_string())?;
            stream.flush().map_err(|e| e.to_string())?;
            continue;
        }
        let val: Value = serde_json::from_slice(&body)
            .map_err(|e| format!("Discord IPC invalid JSON: {}", e))?;
        return Ok((op, val));
    }
    Err("Discord IPC: слишком много PING без ответа".to_string())
}

impl DiscordRpcClient {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::sync_channel::<RpcCommand>(16);
        let status = Arc::new(Mutex::new("Ожидание трека".to_string()));
        let status_thread = Arc::clone(&status);

        let set_status = move |msg: String| {
            if let Ok(mut guard) = status_thread.lock() {
                *guard = msg;
            }
        };

        thread::spawn(move || {
            let mut pipe: Option<DiscordPipe> = None;
            let mut last_active: Option<DiscordRpcPayload> = None;

            loop {
                let cmd = if pipe.is_none() && last_active.is_some() {
                    match rx.recv_timeout(std::time::Duration::from_secs(5)) {
                        Ok(c) => c,
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            if let Some(ref payload) = last_active {
                                RpcCommand::Update(payload.clone())
                            } else {
                                continue;
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                } else {
                    match rx.recv() {
                        Ok(c) => c,
                        Err(_) => break,
                    }
                };

                // Схлопываем накопившиеся обновления, берём самое свежее
                let mut latest = cmd;
                while let Ok(newer) = rx.try_recv() {
                    latest = newer;
                }

                match latest {
                    RpcCommand::Clear => {
                        last_active = None;
                        if let Some(ref mut p) = pipe {
                            if p.clear_activity().is_err() {
                                pipe = None;
                            }
                        }
                        set_status("Отключено".to_string());
                    }
                    RpcCommand::Update(payload) => {
                        let cid = DISCORD_APP_ID;
                        if !payload.enabled {
                            last_active = None;
                            if let Some(ref mut p) = pipe {
                                let _ = p.clear_activity();
                            }
                            pipe = None;
                            set_status("Отключено".to_string());
                            continue;
                        }

                        if payload.title.is_none() {
                            last_active = None;
                            if let Some(ref mut p) = pipe {
                                if p.clear_activity().is_err() {
                                    pipe = None;
                                }
                            }
                            set_status("Ожидание трека".to_string());
                            continue;
                        }

                        last_active = Some(payload.clone());

                        let needs_reconnect = match pipe {
                            Some(ref p) => p.client_id != cid,
                            None => true,
                        };

                        if needs_reconnect {
                            match DiscordPipe::connect(cid) {
                                Ok(new_pipe) => pipe = Some(new_pipe),
                                Err(err) => {
                                    pipe = None;
                                    set_status(err);
                                    continue;
                                }
                            }
                        }

                        if let Some(ref mut p) = pipe {
                            match p.set_activity(&payload) {
                                Ok(ok_status) => {
                                    set_status(ok_status);
                                }
                                Err(err) => {
                                    // Do not infinitely drop/reconnect on application-level Discord payload errors
                                    if err.contains("Discord вернул ошибку") || err.contains("ERROR") {
                                        last_active = None;
                                        set_status(err);
                                    } else {
                                        pipe = None;
                                        match DiscordPipe::connect(cid) {
                                            Ok(mut p2) => match p2.set_activity(&payload) {
                                                Ok(ok_status) => {
                                                    pipe = Some(p2);
                                                    set_status(ok_status);
                                                }
                                                Err(err2) => {
                                                    last_active = None;
                                                    set_status(err2);
                                                }
                                            },
                                            Err(_) => set_status(err),
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });

        Self { tx, status }
    }

    pub fn update(&self, payload: DiscordRpcPayload) {
        let _ = self.tx.try_send(RpcCommand::Update(payload));
    }

    pub fn clear(&self) {
        let _ = self.tx.try_send(RpcCommand::Clear);
    }

    pub fn get_status(&self) -> String {
        self.status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "Неизвестно".to_string())
    }
}
