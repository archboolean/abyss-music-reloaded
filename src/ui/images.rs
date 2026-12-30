use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};

use crate::state::curated;

pub const APP_ICON_BYTES: &[u8] = include_bytes!("../../assets/icons/app_icon.png");
pub const APP_ICON_SILVER_BYTES: &[u8] = include_bytes!("../../assets/icons/silver.png");
pub const APP_ICON_VIOLET_BYTES: &[u8] = include_bytes!("../../assets/icons/violet.png");
pub const APP_ICON_OBSIDIAN_BYTES: &[u8] = include_bytes!("../../assets/icons/obsidian.png");

const IMAGE_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const IMAGE_ACCEPT: &str = "image/jpeg,image/png,image/webp;q=0.9,*/*;q=0.5";
const FAILED_RETRY_COOLDOWN: Duration = Duration::from_secs(4);
const META_FAILED_RETRY_COOLDOWN: Duration = Duration::from_secs(30);
const MAX_CACHED_TEXTURES: usize = 600;
const MAX_IN_FLIGHT: usize = 32;
const LRU_MIN_AGE_FRAMES: u64 = 60;
const MAX_UPLOADS_PER_FRAME: usize = 3;
const WORKER_THREADS: usize = 6;
const MAX_META_KEY_CACHE: usize = 2048;

fn covers_cache_dir() -> Option<std::path::PathBuf> {
    static DIR: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = dirs::data_dir()?.join("abyss-music").join("covers");
        let _ = std::fs::create_dir_all(&dir);
        Some(dir)
    })
    .clone()
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => {
                out.push('%');
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push(HEX[(b >> 4) as usize] as char);
                out.push(HEX[(b & 0x0F) as usize] as char);
            }
        }
    }
    out
}

fn clean_cover_query_part(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut depth_paren = 0usize;
    let mut depth_brack = 0usize;
    for ch in s.chars() {
        match ch {
            '(' => depth_paren += 1,
            ')' => depth_paren = depth_paren.saturating_sub(1),
            '[' => depth_brack += 1,
            ']' => depth_brack = depth_brack.saturating_sub(1),
            _ if depth_paren == 0 && depth_brack == 0 => out.push(ch),
            _ => {}
        }
    }
    let cleaned = out.trim();
    if cleaned.is_empty() {
        s.trim().to_string()
    } else {
        cleaned.to_string()
    }
}

fn primary_artist_name(artist: &str) -> String {
    let base = clean_cover_query_part(artist);
    for sep in [",", " feat.", " ft.", " & ", " x ", " X ", " / ", " — "] {
        if let Some(idx) = base.to_lowercase().find(sep) {
            let head = base[..idx].trim();
            if !head.is_empty() {
                return head.to_string();
            }
        }
    }
    base
}

fn track_meta_hash(artist: &str, title: &str) -> String {
    let mut ctx = md5::Context::new();
    let mut buf = [0u8; 4];
    for ch in artist.trim().chars().flat_map(|c| c.to_lowercase()) {
        ctx.consume(ch.encode_utf8(&mut buf).as_bytes());
    }
    ctx.consume(b"|");
    for ch in title.trim().chars().flat_map(|c| c.to_lowercase()) {
        ctx.consume(ch.encode_utf8(&mut buf).as_bytes());
    }
    format!("{:x}", ctx.compute())
}

#[inline]
fn fast_pair_hash(a: &str, b: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    a.hash(&mut hasher);
    0xffu8.hash(&mut hasher);
    b.hash(&mut hasher);
    hasher.finish()
}

fn resolve_cover_url_via_deezer(client: &reqwest::blocking::Client, query: &str) -> Option<String> {
    let url = format!(
        "https://api.deezer.com/search?q={}&limit=3",
        percent_encode(query)
    );
    let resp = client
        .get(&url)
        .header("User-Agent", IMAGE_USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().ok()?;
    let data = json.get("data")?.as_array()?;
    for item in data {
        if let Some(alb) = item.get("album") {
            for field in ["cover_medium", "cover_big", "cover"] {
                if let Some(u) = alb.get(field).and_then(|v| v.as_str()) {
                    let trimmed = u.trim();
                    if !trimmed.is_empty() && !trimmed.contains("/images/cover//") {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }
    }
    None
}

fn resolve_cover_url_via_itunes(client: &reqwest::blocking::Client, query: &str) -> Option<String> {
    let url = format!(
        "https://itunes.apple.com/search?term={}&entity=song&limit=3",
        percent_encode(query)
    );
    let resp = client
        .get(&url)
        .header("User-Agent", IMAGE_USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: serde_json::Value = resp.json().ok()?;
    let results = json.get("results")?.as_array()?;
    for item in results {
        if let Some(u) = item.get("artworkUrl100").and_then(|v| v.as_str()) {
            let trimmed = u.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.replace("100x100bb", "400x400bb"));
            }
        }
    }
    None
}

fn fetch_track_cover_by_metadata(
    client: &reqwest::blocking::Client,
    artist: &str,
    title: &str,
) -> Option<(ColorImage, Color32)> {
    let title_clean = clean_cover_query_part(title);
    let artist_primary = primary_artist_name(artist);
    if title_clean.is_empty() && artist_primary.is_empty() {
        return None;
    }

    let hash = track_meta_hash(artist, title);
    let disk_path = covers_cache_dir().map(|d| d.join(format!("meta_{}.img", hash)));

    // 1. Instant disk cache hit
    if let Some(ref p) = disk_path {
        if let Ok(bytes) = std::fs::read(p) {
            if let Ok(decoded) = decode_to_color_image(&bytes, 320) {
                return Some(decoded);
            }
        }
    }

    // 2. Build clean search queries
    let mut queries = Vec::with_capacity(2);
    let q1 = format!("{} {}", artist_primary, title_clean).trim().to_string();
    if !q1.is_empty() {
        queries.push(q1);
    }
    let full_artist = clean_cover_query_part(artist);
    let q2 = format!("{} {}", full_artist, title.trim()).trim().to_string();
    if !q2.is_empty() && !queries.contains(&q2) {
        queries.push(q2);
    }

    for q in &queries {
        // Deezer first (great Russian + international catalog), then iTunes fallback
        let candidate_urls = [
            resolve_cover_url_via_deezer(client, q),
            resolve_cover_url_via_itunes(client, q),
        ];
        for cand in candidate_urls.into_iter().flatten() {
            if let Some(bytes) = fetch_image_bytes(client, &cand) {
                if let Ok(decoded) = decode_to_color_image(&bytes, 320) {
                    if let Some(ref p) = disk_path {
                        let _ = std::fs::write(p, &bytes);
                    }
                    return Some(decoded);
                }
            }
        }
    }

    None
}

fn image_http_client() -> &'static reqwest::blocking::Client {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(12))
            .redirect(reqwest::redirect::Policy::limited(10))
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new())
    })
}

fn fetch_image_bytes(client: &reqwest::blocking::Client, url: &str) -> Option<Vec<u8>> {
    client
        .get(url)
        .header("User-Agent", IMAGE_USER_AGENT)
        .header("Accept", IMAGE_ACCEPT)
        .send()
        .ok()
        .and_then(|r| {
            if r.status().is_success() {
                r.bytes().ok()
            } else {
                None
            }
        })
        .map(|b| b.to_vec())
}

fn fetch_url_cover_with_disk_cache(
    client: &reqwest::blocking::Client,
    url: &str,
) -> Option<(ColorImage, Color32)> {
    let disk_path = covers_cache_dir().map(|d| {
        let digest = md5::compute(url.as_bytes());
        d.join(format!("url_{:x}.img", digest))
    });

    if let Some(ref p) = disk_path {
        if let Ok(bytes) = std::fs::read(p) {
            if let Ok(decoded) = decode_to_color_image(&bytes, 320) {
                return Some(decoded);
            }
        }
    }

    if let Some(bytes) = fetch_image_bytes(client, url) {
        if let Ok(decoded) = decode_to_color_image(&bytes, 320) {
            if let Some(ref p) = disk_path {
                let _ = std::fs::write(p, &bytes);
            }
            return Some(decoded);
        }
    }

    let fallback_url = if url.contains("avatars.yandex.net") && url.contains("/400x400") {
        Some(url.replace("/400x400", "/200x200"))
    } else if url.contains("sndcdn.com") && url.contains("-t500x500") {
        Some(url.replace("-t500x500", "-large"))
    } else {
        None
    };

    if let Some(fb) = fallback_url {
        if let Some(bytes) = fetch_image_bytes(client, &fb) {
            if let Ok(decoded) = decode_to_color_image(&bytes, 320) {
                if let Some(ref p) = disk_path {
                    let _ = std::fs::write(p, &bytes);
                }
                return Some(decoded);
            }
        }
    }

    None
}

struct LoadedImage {
    key: String,
    image: ColorImage,
    dominant: Color32,
}

enum ImageTaskOutcome {
    Loaded(LoadedImage),
    Failed(String),
}

struct ImageLoadJob {
    key: String,
    req_url: Option<String>,
    artist: Option<String>,
    title: Option<String>,
    ctx: Context,
}

struct CacheEntry {
    tex: TextureHandle,
    dominant: Color32,
    last_used: u64,
}

pub struct ImageCache {
    entries: HashMap<String, CacheEntry>,
    meta_key_cache: HashMap<u64, (String, String, String)>,
    frame: u64,
    in_flight: HashSet<String>,
    failed: HashMap<String, Instant>,
    job_tx: Sender<ImageLoadJob>,
    rx: Receiver<ImageTaskOutcome>,
}

impl ImageCache {
    pub fn new() -> Self {
        let (job_tx, job_rx) = crossbeam_channel::unbounded::<ImageLoadJob>();
        let (res_tx, rx) = crossbeam_channel::unbounded::<ImageTaskOutcome>();

        for idx in 0..WORKER_THREADS {
            let rx_worker = job_rx.clone();
            let tx_worker = res_tx.clone();
            let _ = thread::Builder::new()
                .name(format!("abyss-img-{}", idx))
                .spawn(move || {
                    let client = image_http_client();
                    while let Ok(job) = rx_worker.recv() {
                        let mut decoded = None;

                        if let Some(ref url) = job.req_url {
                            decoded = if url.starts_with("http://") || url.starts_with("https://") {
                                fetch_url_cover_with_disk_cache(client, url)
                            } else {
                                std::fs::read(url)
                                    .ok()
                                    .as_deref()
                                    .and_then(|b| decode_to_color_image(b, 320).ok())
                            };
                        }

                        if decoded.is_none() {
                            if let (Some(ref artist), Some(ref title)) = (&job.artist, &job.title) {
                                if !artist.trim().is_empty() || !title.trim().is_empty() {
                                    decoded = fetch_track_cover_by_metadata(client, artist, title);
                                }
                            }
                        }

                        let outcome = match decoded {
                            Some((image, dominant)) => ImageTaskOutcome::Loaded(LoadedImage {
                                key: job.key,
                                image,
                                dominant,
                            }),
                            None => ImageTaskOutcome::Failed(job.key),
                        };
                        let _ = tx_worker.send(outcome);
                        job.ctx.request_repaint();
                    }
                });
        }

        Self {
            entries: HashMap::new(),
            meta_key_cache: HashMap::new(),
            frame: 0,
            in_flight: HashSet::new(),
            failed: HashMap::new(),
            job_tx,
            rx,
        }
    }

    fn prune_expired_failed(&mut self) {
        self.failed.retain(|k, ts| {
            let ttl = if k.starts_with("trackmeta:") {
                META_FAILED_RETRY_COOLDOWN
            } else {
                FAILED_RETRY_COOLDOWN
            };
            ts.elapsed() < ttl
        });
    }

    pub fn poll_uploads(&mut self, ctx: &Context) {
        self.frame = self.frame.wrapping_add(1);
        let mut uploaded = 0usize;
        let mut has_more = false;

        loop {
            if uploaded >= MAX_UPLOADS_PER_FRAME {
                if !self.rx.is_empty() {
                    has_more = true;
                }
                break;
            }
            match self.rx.try_recv() {
                Ok(ImageTaskOutcome::Loaded(item)) => {
                    self.in_flight.remove(&item.key);
                    self.failed.remove(&item.key);
                    let tex =
                        ctx.load_texture(item.key.clone(), item.image, TextureOptions::LINEAR);
                    self.entries.insert(
                        item.key,
                        CacheEntry {
                            tex,
                            dominant: item.dominant,
                            last_used: self.frame,
                        },
                    );
                    uploaded += 1;
                }
                Ok(ImageTaskOutcome::Failed(key)) => {
                    self.in_flight.remove(&key);
                    self.failed.insert(key, Instant::now());
                }
                Err(_) => break,
            }
        }

        if has_more {
            ctx.request_repaint();
        }

        // Keep GPU texture memory bounded via true LRU (only evict non-bundled keys untouched > 60 frames)
        if self.entries.len() > MAX_CACHED_TEXTURES {
            let mut candidates: Vec<(String, u64)> = self
                .entries
                .iter()
                .filter(|(k, _)| !k.starts_with("bundled:"))
                .filter_map(|(k, e)| {
                    if self.frame.saturating_sub(e.last_used) > LRU_MIN_AGE_FRAMES {
                        Some((k.clone(), e.last_used))
                    } else {
                        None
                    }
                })
                .collect();
            candidates.sort_by_key(|(_, used)| *used);
            let target_evict = self.entries.len().saturating_sub(MAX_CACHED_TEXTURES - 80);
            for (k, _) in candidates.into_iter().take(target_evict) {
                self.entries.remove(&k);
            }
            self.prune_expired_failed();
        } else if self.failed.len() > 256 {
            self.prune_expired_failed();
        }
    }

    pub fn get_app_icon(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        const KEY: &str = "bundled:app_icon";
        if !self.entries.contains_key(KEY) {
            if let Ok((img, dom)) = decode_to_color_image(APP_ICON_BYTES, 128) {
                let tex = ctx.load_texture(KEY, img, TextureOptions::LINEAR);
                self.entries.insert(
                    KEY.to_string(),
                    CacheEntry {
                        tex,
                        dominant: dom,
                        last_used: u64::MAX,
                    },
                );
            }
        }
        self.entries.get(KEY).map(|e| &e.tex)
    }

    pub fn get_app_icon_variant(&mut self, ctx: &Context, icon_id: &str) -> Option<&TextureHandle> {
        let trimmed = icon_id.trim();
        let (key, bytes): (&'static str, &[u8]) = if trimmed.eq_ignore_ascii_case("silver") {
            ("bundled:app_icon:silver", APP_ICON_SILVER_BYTES)
        } else if trimmed.eq_ignore_ascii_case("obsidian") {
            ("bundled:app_icon:obsidian", APP_ICON_OBSIDIAN_BYTES)
        } else if trimmed.eq_ignore_ascii_case("violet") {
            ("bundled:app_icon:violet", APP_ICON_VIOLET_BYTES)
        } else {
            return self.get_app_icon(ctx);
        };
        if !self.entries.contains_key(key) {
            if let Ok((img, dom)) = decode_to_color_image(bytes, 128) {
                let tex = ctx.load_texture(key, img, TextureOptions::LINEAR);
                self.entries.insert(
                    key.to_string(),
                    CacheEntry {
                        tex,
                        dominant: dom,
                        last_used: u64::MAX,
                    },
                );
            }
        }
        self.entries.get(key).map(|e| &e.tex)
    }

    pub fn get_bundled_cover(&mut self, ctx: &Context, cover_key: &str) -> Option<&TextureHandle> {
        let key = format!("bundled:cover:{}", cover_key);
        if !self.entries.contains_key(&key) {
            let bytes = curated::bundled_cover_bytes(cover_key);
            if let Ok((img, dom)) = decode_to_color_image(bytes, 300) {
                let tex = ctx.load_texture(key.clone(), img, TextureOptions::LINEAR);
                self.entries.insert(
                    key.clone(),
                    CacheEntry {
                        tex,
                        dominant: dom,
                        last_used: u64::MAX,
                    },
                );
            }
        }
        self.entries.get(&key).map(|e| &e.tex)
    }

    pub fn get_or_load(&mut self, ctx: &Context, raw_url: &str) -> Option<&TextureHandle> {
        let url = normalize_cover_url(raw_url);
        if url.is_empty() {
            return None;
        }
        if let Some(entry) = self.entries.get_mut(url.as_ref()) {
            entry.last_used = self.frame;
            return Some(&entry.tex);
        }
        if self.in_flight.contains(url.as_ref()) {
            return None;
        }
        if let Some(&failed_at) = self.failed.get(url.as_ref()) {
            if failed_at.elapsed() < FAILED_RETRY_COOLDOWN {
                return None;
            }
            self.failed.remove(url.as_ref());
        }
        if self.in_flight.len() >= MAX_IN_FLIGHT {
            return None;
        }

        let owned_url = url.into_owned();
        self.in_flight.insert(owned_url.clone());
        let _ = self.job_tx.send(ImageLoadJob {
            key: owned_url.clone(),
            req_url: Some(owned_url),
            artist: None,
            title: None,
            ctx: ctx.clone(),
        });

        None
    }

    pub fn dominant_color(&self, raw_url: &str) -> Option<Color32> {
        let url = normalize_cover_url(raw_url);
        self.entries.get(url.as_ref()).map(|e| e.dominant)
    }

    pub fn track_cover_key(cover_url: Option<&str>, artist: &str, title: &str) -> Option<String> {
        if let Some(raw) = cover_url {
            let norm = normalize_cover_url(raw);
            if !norm.is_empty() {
                return Some(norm.into_owned());
            }
        }
        if artist.trim().is_empty() && title.trim().is_empty() {
            return None;
        }
        Some(format!("trackmeta:{}", track_meta_hash(artist, title)))
    }

    pub fn dominant_color_for_track(
        &self,
        cover_url: Option<&str>,
        artist: &str,
        title: &str,
    ) -> Option<Color32> {
        if let Some(raw) = cover_url {
            let norm = normalize_cover_url(raw);
            if !norm.is_empty() {
                return self.entries.get(norm.as_ref()).map(|e| e.dominant);
            }
        }
        if artist.trim().is_empty() && title.trim().is_empty() {
            return None;
        }
        let pair_h = fast_pair_hash(artist, title);
        if let Some((a, t, cached_key)) = self.meta_key_cache.get(&pair_h) {
            if a == artist && t == title {
                return self.entries.get(cached_key.as_str()).map(|e| e.dominant);
            }
        }
        let key = format!("trackmeta:{}", track_meta_hash(artist, title));
        self.entries.get(&key).map(|e| e.dominant)
    }

    /// Loads a track's cover from `cover_url` if available, AND falls back to resolving by
    /// `(artist, title)` via disk cache -> Deezer -> iTunes when `cover_url` is `None` or fails!
    pub fn get_or_resolve_track_cover(
        &mut self,
        ctx: &Context,
        cover_url: Option<&str>,
        artist: &str,
        title: &str,
    ) -> Option<&TextureHandle> {
        // Fast path: direct normalized cover URL (zero heap alloc on cache hit for clean https:// URLs)
        if let Some(raw) = cover_url {
            let norm = normalize_cover_url(raw);
            if !norm.is_empty() {
                if let Some(entry) = self.entries.get_mut(norm.as_ref()) {
                    entry.last_used = self.frame;
                    return Some(&entry.tex);
                }
                if self.in_flight.contains(norm.as_ref()) {
                    return None;
                }
                if let Some(&failed_at) = self.failed.get(norm.as_ref()) {
                    if failed_at.elapsed() < FAILED_RETRY_COOLDOWN {
                        return None;
                    }
                    self.failed.remove(norm.as_ref());
                }
                if self.in_flight.len() >= MAX_IN_FLIGHT {
                    return None;
                }

                let owned = norm.into_owned();
                self.in_flight.insert(owned.clone());
                let _ = self.job_tx.send(ImageLoadJob {
                    key: owned.clone(),
                    req_url: Some(owned),
                    artist: Some(artist.to_string()),
                    title: Some(title.to_string()),
                    ctx: ctx.clone(),
                });
                return None;
            }
        }

        if artist.trim().is_empty() && title.trim().is_empty() {
            return None;
        }

        // Metadata-only cover path: zero-alloc & zero-MD5 lookup via meta_key_cache
        let pair_h = fast_pair_hash(artist, title);
        let needs_insert = match self.meta_key_cache.get(&pair_h) {
            Some((a, t, _)) => a != artist || t != title,
            None => true,
        };
        if needs_insert {
            if self.meta_key_cache.len() >= MAX_META_KEY_CACHE {
                self.meta_key_cache.clear();
            }
            let computed = format!("trackmeta:{}", track_meta_hash(artist, title));
            self.meta_key_cache
                .insert(pair_h, (artist.to_string(), title.to_string(), computed));
        }

        let key_str = self
            .meta_key_cache
            .get(&pair_h)
            .map(|(_, _, k)| k.as_str())?;

        if let Some(entry) = self.entries.get_mut(key_str) {
            entry.last_used = self.frame;
            return Some(&entry.tex);
        }
        if self.in_flight.contains(key_str) {
            return None;
        }
        if let Some(&failed_at) = self.failed.get(key_str) {
            if failed_at.elapsed() < META_FAILED_RETRY_COOLDOWN {
                return None;
            }
            self.failed.remove(key_str);
        }
        if self.in_flight.len() >= MAX_IN_FLIGHT {
            return None;
        }

        let owned_key = key_str.to_string();
        self.in_flight.insert(owned_key.clone());
        let _ = self.job_tx.send(ImageLoadJob {
            key: owned_key,
            req_url: None,
            artist: Some(artist.to_string()),
            title: Some(title.to_string()),
            ctx: ctx.clone(),
        });

        None
    }
}

#[inline]
fn starts_with_ascii_ci(haystack: &str, prefix: &str) -> bool {
    haystack
        .as_bytes()
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix.as_bytes()))
}

#[inline]
fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    let hb = haystack.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return false;
    }
    hb.windows(nb.len()).any(|w| w.eq_ignore_ascii_case(nb))
}

pub fn normalize_cover_url<'a>(raw: &'a str) -> Cow<'a, str> {
    let s = raw.trim();
    if s.is_empty() {
        return Cow::Borrowed("");
    }

    // Fast path: already-clean https:// URL without Yandex %% template -> ZERO heap allocations!
    if s.starts_with("https://") {
        if s.contains("avatars.yandex.net/") && s.contains("%%") {
            return Cow::Owned(s.replace("%%", "400x400"));
        }
        return Cow::Borrowed(s);
    }

    if s.starts_with("//") {
        let mut owned = String::with_capacity(6 + s.len());
        owned.push_str("https:");
        owned.push_str(s);
        if owned.contains("avatars.yandex.net/") && owned.contains("%%") {
            return Cow::Owned(owned.replace("%%", "400x400"));
        }
        return Cow::Owned(owned);
    }

    if let Some(rest) = s.strip_prefix("http://") {
        if contains_ascii_ci(rest, "avatars.yandex.net")
            || contains_ascii_ci(rest, "i.scdn.co")
            || contains_ascii_ci(rest, "i1.sndcdn.com")
            || contains_ascii_ci(rest, "dzcdn.net")
        {
            let mut owned = String::with_capacity(8 + rest.len());
            owned.push_str("https://");
            owned.push_str(rest);
            if owned.contains("avatars.yandex.net/") && owned.contains("%%") {
                return Cow::Owned(owned.replace("%%", "400x400"));
            }
            return Cow::Owned(owned);
        }
        if s.contains("avatars.yandex.net/") && s.contains("%%") {
            return Cow::Owned(s.replace("%%", "400x400"));
        }
        return Cow::Borrowed(s);
    }

    if starts_with_ascii_ci(s, "avatars.yandex.net/")
        || starts_with_ascii_ci(s, "i.scdn.co/")
        || starts_with_ascii_ci(s, "cdn-images.dzcdn.net/")
        || starts_with_ascii_ci(s, "e-cdns-images.dzcdn.net/")
        || starts_with_ascii_ci(s, "i1.sndcdn.com/")
    {
        let mut owned = String::with_capacity(8 + s.len());
        owned.push_str("https://");
        owned.push_str(s);
        if owned.contains("avatars.yandex.net/") && owned.contains("%%") {
            return Cow::Owned(owned.replace("%%", "400x400"));
        }
        return Cow::Owned(owned);
    }

    Cow::Borrowed(s)
}

/// Exact 1:1 port of `extractAccentFromImage` from `src/utils/color_extractor.ts`:
/// Samples a `24x24` grid, skips `max < 45` and `max - min < 20`, averages RGB + 35 clamped to `245`.
pub fn extract_accent_from_image(img: &image::DynamicImage) -> Option<Color32> {
    let thumb = img
        .resize_exact(24, 24, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut r_sum = 0u64;
    let mut g_sum = 0u64;
    let mut b_sum = 0u64;
    let mut count = 0u64;

    for px in thumb.pixels() {
        let [cr, cg, cb, ca] = px.0;
        if ca < 128 {
            continue;
        }
        let max_c = cr.max(cg).max(cb);
        let min_c = cr.min(cg).min(cb);
        if max_c < 45 || (max_c - min_c) < 20 {
            continue;
        }
        r_sum += cr as u64;
        g_sum += cg as u64;
        b_sum += cb as u64;
        count += 1;
    }

    if count == 0 {
        return None;
    }

    let fr = ((r_sum as f64 / count as f64 + 35.0).round() as u32).min(245) as u8;
    let fg = ((g_sum as f64 / count as f64 + 35.0).round() as u32).min(245) as u8;
    let fb = ((b_sum as f64 / count as f64 + 35.0).round() as u32).min(245) as u8;
    Some(Color32::from_rgb(fr, fg, fb))
}

fn decode_to_color_image(bytes: &[u8], max_dim: u32) -> Result<(ColorImage, Color32), String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    // Center-crop to 1:1 square (exact CSS `object-fit: cover`) so covers never stretch or squish!
    let (iw, ih) = (img.width(), img.height());
    let cropped = if iw != ih {
        let side = iw.min(ih);
        let x = (iw - side) / 2;
        let y = (ih - side) / 2;
        img.crop_imm(x, y, side, side)
    } else {
        img
    };

    let dominant =
        extract_accent_from_image(&cropped).unwrap_or_else(|| Color32::from_rgb(168, 85, 247));

    let resized = if cropped.width() > max_dim {
        cropped.resize_exact(max_dim, max_dim, image::imageops::FilterType::Triangle)
    } else {
        cropped
    };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();

    let size = [w as usize, h as usize];
    let color_img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Ok((color_img, dominant))
}
