use serde::Deserialize;

use crate::backend::models::TrackItem;

pub const DAILY_MIX_BYTES: &[u8] = include_bytes!("../../assets/playlists/daily_mix.jpg");
pub const WINTER_HITS_BYTES: &[u8] = include_bytes!("../../assets/playlists/winter_hits.jpg");
pub const VIRAL_TRENDS_BYTES: &[u8] = include_bytes!("../../assets/playlists/viral_trends.jpg");
pub const NIGHT_VIBE_BYTES: &[u8] = include_bytes!("../../assets/playlists/night_vibe.jpg");

const BUNDLED_PLAYLISTS_JSON: &str = include_str!("../../playlists.json");

#[derive(Debug, Clone)]
pub struct CuratedPlaylist {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub description: String,
    pub badge: String,
    pub cover_key: String,
    pub cover_url: Option<String>,
    pub accent_hex: String,
    pub is_daily: bool,
    pub tracks: Vec<TrackItem>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPlaylistSpec {
    id: String,
    title: String,
    subtitle: Option<String>,
    description: Option<String>,
    badge: Option<String>,
    cover_key: Option<String>,
    cover_url: Option<String>,
    accent: Option<String>,
    #[serde(default)]
    tracks: Vec<RawTrackSpec>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTrackSpec {
    id: Option<String>,
    artist: String,
    title: String,
    album: Option<String>,
    duration_seconds: Option<u64>,
    audio_url: Option<String>,
    cover_url: Option<String>,
    source_type: Option<String>,
    origin_source: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawPlaylistsFile {
    playlists: Vec<RawPlaylistSpec>,
}

fn stable_hash_num(input: &str) -> u64 {
    let mut h: u32 = 2166136261;
    for b in input.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    (h as u64 % 899_999_999) + 100_000_000
}

fn url_encode_simple(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

pub fn load_bundled_curated_playlists() -> Vec<CuratedPlaylist> {
    let parsed: Vec<RawPlaylistSpec> =
        if let Ok(file) = serde_json::from_str::<RawPlaylistsFile>(BUNDLED_PLAYLISTS_JSON) {
            file.playlists
        } else if let Ok(list) = serde_json::from_str::<Vec<RawPlaylistSpec>>(BUNDLED_PLAYLISTS_JSON)
        {
            list
        } else {
            Vec::new()
        };

    parsed
        .into_iter()
        .map(|spec| {
            let slug = spec.id.clone();
            let tracks = spec
                .tracks
                .into_iter()
                .map(|t| {
                    let artist = t.artist.trim().to_string();
                    let title = t.title.trim().to_string();
                    let dur = t.duration_seconds.filter(|&d| d > 0).unwrap_or(195);
                    let num_id = stable_hash_num(&format!(
                        "{}::{}",
                        artist.to_lowercase(),
                        title.to_lowercase()
                    ));
                    let audio_url = t
                        .audio_url
                        .filter(|u| !u.trim().is_empty())
                        .unwrap_or_else(|| {
                            format!(
                                "sp://track/{}?a={}&t={}&d={}",
                                num_id,
                                url_encode_simple(&artist),
                                url_encode_simple(&title),
                                dur
                            )
                        });
                    let id = t
                        .id
                        .filter(|i| !i.trim().is_empty())
                        .unwrap_or_else(|| format!("cur-{}-{}", slug, num_id));
                    let origin = t.origin_source.unwrap_or_else(|| {
                        if audio_url.starts_with("ym://") {
                            "yandex".to_string()
                        } else if audio_url.starts_with("sc://") {
                            "soundcloud".to_string()
                        } else {
                            "spotify".to_string()
                        }
                    });
                    let source_type = t.source_type.unwrap_or_else(|| origin.clone());
                    TrackItem {
                        id,
                        title,
                        artist,
                        album: t.album.unwrap_or_else(|| spec.title.clone()),
                        duration_seconds: dur,
                        source_type,
                        audio_url,
                        cover_url: t.cover_url,
                        is_favorite: false,
                        favorited_at: None,
                        artist_id: None,
                        origin_source: Some(origin),
                        is_explicit: false,
                    }
                })
                .collect();

            CuratedPlaylist {
                id: spec.id,
                title: spec.title,
                subtitle: spec.subtitle.unwrap_or_else(|| "Подборка Abyss".to_string()),
                description: spec.description.unwrap_or_default(),
                badge: spec.badge.unwrap_or_else(|| "ПОДБОРКА".to_string()),
                cover_key: spec.cover_key.unwrap_or_else(|| "winter".to_string()),
                cover_url: spec.cover_url,
                accent_hex: spec.accent.unwrap_or_else(|| "#a855f7".to_string()),
                is_daily: false,
                tracks,
            }
        })
        .collect()
}

pub fn build_daily_mix(
    favorites: &[TrackItem],
    recent: &[TrackItem],
    curated: &[CuratedPlaylist],
) -> CuratedPlaylist {
    let mut pool = Vec::new();
    let mut seen = std::collections::HashSet::new();

    for t in favorites.iter().take(10).chain(recent.iter().take(10)) {
        if seen.insert(t.id.clone()) {
            pool.push(t.clone());
        }
    }
    for pl in curated {
        for t in pl.tracks.iter().take(6) {
            if pool.len() >= 24 {
                break;
            }
            if seen.insert(t.id.clone()) {
                pool.push(t.clone());
            }
        }
    }

    CuratedPlaylist {
        id: "daily-mix".to_string(),
        title: "Микс дня".to_string(),
        subtitle: "Обновляется каждый день".to_string(),
        description: "Персональный микс из ваших любимых треков, истории прослушиваний и актуальных хитов.".to_string(),
        badge: "МИКС ДНЯ".to_string(),
        cover_key: "daily".to_string(),
        cover_url: None,
        accent_hex: "#a855f7".to_string(),
        is_daily: true,
        tracks: pool,
    }
}

pub fn bundled_cover_bytes(cover_key: &str) -> &'static [u8] {
    match cover_key.to_lowercase().as_str() {
        "daily" => DAILY_MIX_BYTES,
        "viral" | "tiktok" => VIRAL_TRENDS_BYTES,
        "night" => NIGHT_VIBE_BYTES,
        _ => WINTER_HITS_BYTES,
    }
}
