use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};

use crate::state::curated;

pub const APP_ICON_BYTES: &[u8] = include_bytes!("../../assets/icons/app_icon.png");

enum LoadOutcome {
    Ok {
        key: String,
        image: ColorImage,
        dominant: Color32,
    },
    Err {
        key: String,
    },
}

pub struct ImageCache {
    textures: HashMap<String, TextureHandle>,
    last_used: HashMap<String, u64>,
    dominants: HashMap<String, Color32>,
    in_flight: HashSet<String>,
    failed: HashMap<String, Instant>,
    frame: u64,
    tx: Sender<LoadOutcome>,
    rx: Receiver<LoadOutcome>,
}

impl ImageCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            textures: HashMap::new(),
            last_used: HashMap::new(),
            dominants: HashMap::new(),
            in_flight: HashSet::new(),
            failed: HashMap::new(),
            frame: 0,
            tx,
            rx,
        }
    }

    pub fn poll_uploads(&mut self, ctx: &Context) {
        self.frame = self.frame.wrapping_add(1);
        while let Ok(outcome) = self.rx.try_recv() {
            match outcome {
                LoadOutcome::Ok {
                    key,
                    image,
                    dominant,
                } => {
                    self.in_flight.remove(&key);
                    let tex = ctx.load_texture(key.clone(), image, TextureOptions::LINEAR);
                    self.textures.insert(key.clone(), tex);
                    self.last_used.insert(key.clone(), self.frame);
                    self.dominants.insert(key, dominant);
                }
                LoadOutcome::Err { key } => {
                    self.in_flight.remove(&key);
                    self.failed.insert(key, Instant::now());
                }
            }
        }
        // Настоящий LRU: вытесняем ТОЛЬКО самые давно не используемые текстуры (не трогаем видимые на экране!)
        if self.textures.len() > 600 {
            let cur = self.frame;
            let mut candidates: Vec<(String, u64)> = self
                .textures
                .keys()
                .filter(|k| !k.starts_with("bundled:"))
                .map(|k| (k.clone(), self.last_used.get(k).copied().unwrap_or(0)))
                .filter(|(_, ts)| cur.saturating_sub(*ts) > 60)
                .collect();
            candidates.sort_by_key(|(_, ts)| *ts);
            let remove_count = self.textures.len().saturating_sub(480).min(candidates.len());
            for (k, _) in candidates.into_iter().take(remove_count) {
                self.textures.remove(&k);
                self.last_used.remove(&k);
            }
        }
    }

    pub fn get_app_icon(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        let key = "bundled:app_icon";
        if !self.textures.contains_key(key) {
            if let Ok(img) = decode_to_color_image(APP_ICON_BYTES, 128) {
                let tex = ctx.load_texture(key, img.0, TextureOptions::LINEAR);
                self.textures.insert(key.to_string(), tex);
            }
        }
        self.textures.get(key)
    }

    pub fn get_bundled_cover(&mut self, ctx: &Context, cover_key: &str) -> Option<&TextureHandle> {
        let key = format!("bundled:cover:{}", cover_key);
        if !self.textures.contains_key(&key) {
            let bytes = curated::bundled_cover_bytes(cover_key);
            if let Ok((img, dom)) = decode_to_color_image(bytes, 300) {
                let tex = ctx.load_texture(key.clone(), img, TextureOptions::LINEAR);
                self.textures.insert(key.clone(), tex);
                self.dominants.insert(key.clone(), dom);
            }
        }
        self.textures.get(&key)
    }

    pub fn get_or_load(&mut self, ctx: &Context, raw_url: &str) -> Option<&TextureHandle> {
        let url = normalize_cover_url(raw_url);
        if url.is_empty() {
            return None;
        }
        if self.textures.contains_key(&url) {
            self.last_used.insert(url.clone(), self.frame);
            return self.textures.get(&url);
        }
        if self.in_flight.contains(&url) {
            return None;
        }
        if let Some(failed_at) = self.failed.get(&url) {
            if failed_at.elapsed() < Duration::from_secs(8) {
                return None;
            }
            self.failed.remove(&url);
        }
        if self.in_flight.len() >= 16 {
            return None;
        }

        self.in_flight.insert(url.clone());
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();
        let req_url = url.clone();

        thread::spawn(move || {
            let bytes = if req_url.starts_with("http://") || req_url.starts_with("https://") {
                crate::backend::providers::shared_http_client()
                    .get(&req_url)
                    .header(
                        "User-Agent",
                        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
                    )
                    .header("Accept", "image/avif,image/webp,image/apng,image/*,*/*;q=0.8")
                    .send()
                    .ok()
                    .and_then(|r| if r.status().is_success() { r.bytes().ok() } else { None })
                    .map(|b| b.to_vec())
            } else {
                std::fs::read(&req_url).ok()
            };

            if let Some(b) = bytes {
                if let Ok((image, dominant)) = decode_to_color_image(&b, 320) {
                    let _ = tx.send(LoadOutcome::Ok {
                        key: req_url,
                        image,
                        dominant,
                    });
                    ctx_clone.request_repaint();
                    return;
                }
            }
            let _ = tx.send(LoadOutcome::Err { key: req_url });
        });

        None
    }

    pub fn dominant_color(&self, raw_url: &str) -> Option<Color32> {
        let url = normalize_cover_url(raw_url);
        self.dominants.get(&url).copied()
    }
}

fn normalize_cover_url(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.is_empty() {
        return s;
    }
    if s.starts_with("//") {
        s = format!("https:{}", s);
    } else if s.starts_with("http://")
        && (s.contains("avatars.yandex.net/")
            || s.contains("i.scdn.co/")
            || s.contains("i1.sndcdn.com/"))
    {
        s = s.replacen("http://", "https://", 1);
    }
    if s.contains("avatars.yandex.net/") {
        s = s.replace("%%", "400x400");
    }
    s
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
    let resized = if cropped.width() > max_dim {
        cropped.resize_exact(max_dim, max_dim, image::imageops::FilterType::Triangle)
    } else {
        cropped
    };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();

    // Fast dominant accent extraction (average saturated pixels)
    let mut r_sum = 0u64;
    let mut g_sum = 0u64;
    let mut b_sum = 0u64;
    let mut count = 0u64;
    for px in rgba.pixels().step_by(11) {
        let [r, g, b, a] = px.0;
        if a < 180 {
            continue;
        }
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        if max_c > 35 && (max_c - min_c) > 20 {
            r_sum += r as u64;
            g_sum += g as u64;
            b_sum += b as u64;
            count += 1;
        }
    }
    let dominant = if count > 0 {
        Color32::from_rgb(
            (r_sum / count) as u8,
            (g_sum / count) as u8,
            (b_sum / count) as u8,
        )
    } else {
        Color32::from_rgb(120, 80, 190)
    };

    let size = [w as usize, h as usize];
    let color_img = ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    Ok((color_img, dominant))
}
