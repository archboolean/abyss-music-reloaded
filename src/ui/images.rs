use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};

use crate::state::curated;

pub const APP_ICON_BYTES: &[u8] = include_bytes!("../../assets/icons/app_icon.png");
pub const APP_ICON_SILVER_BYTES: &[u8] = include_bytes!("../../assets/icons/silver.png");
pub const APP_ICON_VIOLET_BYTES: &[u8] = include_bytes!("../../assets/icons/violet.png");
pub const APP_ICON_OBSIDIAN_BYTES: &[u8] = include_bytes!("../../assets/icons/obsidian.png");

const IMAGE_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const IMAGE_ACCEPT: &str = "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8";
const FAILED_RETRY_COOLDOWN: Duration = Duration::from_secs(8);

struct LoadedImage {
    key: String,
    image: ColorImage,
    dominant: Color32,
}

enum ImageTaskOutcome {
    Loaded(LoadedImage),
    Failed(String),
}

pub struct ImageCache {
    textures: HashMap<String, TextureHandle>,
    dominants: HashMap<String, Color32>,
    in_flight: HashSet<String>,
    failed: HashMap<String, Instant>,
    tx: Sender<ImageTaskOutcome>,
    rx: Receiver<ImageTaskOutcome>,
}

impl ImageCache {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            textures: HashMap::new(),
            dominants: HashMap::new(),
            in_flight: HashSet::new(),
            failed: HashMap::new(),
            tx,
            rx,
        }
    }

    pub fn poll_uploads(&mut self, ctx: &Context) {
        while let Ok(outcome) = self.rx.try_recv() {
            match outcome {
                ImageTaskOutcome::Loaded(item) => {
                    self.in_flight.remove(&item.key);
                    self.failed.remove(&item.key);
                    let tex =
                        ctx.load_texture(item.key.clone(), item.image, TextureOptions::LINEAR);
                    self.textures.insert(item.key.clone(), tex);
                    self.dominants.insert(item.key, item.dominant);
                }
                ImageTaskOutcome::Failed(key) => {
                    self.in_flight.remove(&key);
                    self.failed.insert(key, Instant::now());
                }
            }
        }
        // Keep GPU texture memory bounded
        if self.textures.len() > 260 {
            let keys: Vec<String> = self
                .textures
                .keys()
                .filter(|k| !k.starts_with("bundled:"))
                .take(80)
                .cloned()
                .collect();
            for k in keys {
                self.textures.remove(&k);
            }
        }
    }

    pub fn get_app_icon(&mut self, ctx: &Context) -> Option<&TextureHandle> {
        let key = "bundled:app_icon";
        if !self.textures.contains_key(key) {
            if let Ok((img, _)) = decode_to_color_image(APP_ICON_BYTES, 128) {
                let tex = ctx.load_texture(key, img, TextureOptions::LINEAR);
                self.textures.insert(key.to_string(), tex);
            }
        }
        self.textures.get(key)
    }

    pub fn get_app_icon_variant(&mut self, ctx: &Context, icon_id: &str) -> Option<&TextureHandle> {
        let norm = match icon_id.trim().to_ascii_lowercase().as_str() {
            "silver" => "silver",
            "obsidian" => "obsidian",
            "violet" => "violet",
            _ => "default",
        };
        if norm == "default" {
            return self.get_app_icon(ctx);
        }
        let key = format!("bundled:app_icon:{}", norm);
        if !self.textures.contains_key(&key) {
            let bytes = match norm {
                "silver" => APP_ICON_SILVER_BYTES,
                "obsidian" => APP_ICON_OBSIDIAN_BYTES,
                _ => APP_ICON_VIOLET_BYTES,
            };
            if let Ok((img, _)) = decode_to_color_image(bytes, 128) {
                let tex = ctx.load_texture(key.clone(), img, TextureOptions::LINEAR);
                self.textures.insert(key.clone(), tex);
            }
        }
        self.textures.get(&key)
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
            return self.textures.get(&url);
        }
        if self.in_flight.contains(&url) {
            return None;
        }
        if let Some(&failed_at) = self.failed.get(&url) {
            if failed_at.elapsed() < FAILED_RETRY_COOLDOWN {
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
        let req_url = url;

        thread::spawn(move || {
            let bytes = if req_url.starts_with("http://") || req_url.starts_with("https://") {
                crate::backend::providers::shared_http_client()
                    .get(&req_url)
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
            } else {
                std::fs::read(&req_url).ok()
            };

            let decoded = bytes
                .as_deref()
                .and_then(|b| decode_to_color_image(b, 320).ok());

            match decoded {
                Some((image, dominant)) => {
                    let _ = tx.send(ImageTaskOutcome::Loaded(LoadedImage {
                        key: req_url,
                        image,
                        dominant,
                    }));
                }
                None => {
                    let _ = tx.send(ImageTaskOutcome::Failed(req_url));
                }
            }
            ctx_clone.request_repaint();
        });

        None
    }

    pub fn dominant_color(&self, raw_url: &str) -> Option<Color32> {
        let url = normalize_cover_url(raw_url);
        self.dominants.get(&url).copied()
    }
}

pub fn normalize_cover_url(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s.is_empty() {
        return s;
    }
    if s.starts_with("//") {
        s = format!("https:{}", s);
    }
    if let Some(rest) = s.strip_prefix("http://") {
        let lower = rest.to_ascii_lowercase();
        if lower.contains("avatars.yandex.net")
            || lower.contains("i.scdn.co")
            || lower.contains("i1.sndcdn.com")
        {
            s = format!("https://{}", rest);
        }
    }
    if s.contains("avatars.yandex.net/") {
        s = s.replace("%%", "400x400");
    }
    s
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
