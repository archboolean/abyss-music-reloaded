use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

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

pub fn parse_curated_playlists_json(json_str: &str) -> Vec<CuratedPlaylist> {
    let parsed: Vec<RawPlaylistSpec> =
        if let Ok(file) = serde_json::from_str::<RawPlaylistsFile>(json_str) {
            file.playlists
        } else if let Ok(list) = serde_json::from_str::<Vec<RawPlaylistSpec>>(json_str) {
            list
        } else {
            Vec::new()
        };

    parsed
        .into_iter()
        .filter(|spec| {
            !spec.id.trim().is_empty()
                && !spec.title.trim().is_empty()
                && !spec.tracks.is_empty()
        })
        .map(|spec| {
            let slug = spec.id.trim().to_string();
            let title_clean = spec.title.trim().to_string();
            let tracks: Vec<TrackItem> = spec
                .tracks
                .into_iter()
                .filter(|t| !t.artist.trim().is_empty() && !t.title.trim().is_empty())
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
                        .map(|u| u.trim().to_string())
                        .filter(|u| !u.is_empty())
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
                        .map(|i| i.trim().to_string())
                        .filter(|i| !i.is_empty())
                        .unwrap_or_else(|| format!("cur-{}", num_id));
                    let raw_origin = t.origin_source.unwrap_or_else(|| {
                        if audio_url.starts_with("ym://") {
                            "yandex".to_string()
                        } else if audio_url.starts_with("sc://") {
                            "soundcloud".to_string()
                        } else {
                            "spotify".to_string()
                        }
                    });
                    let origin = match raw_origin.as_str() {
                        "yandex" | "spotify" | "soundcloud" | "local" => raw_origin,
                        _ => "spotify".to_string(),
                    };
                    let raw_source = t.source_type.unwrap_or_else(|| origin.clone());
                    let source_type = match raw_source.as_str() {
                        "yandex" | "spotify" | "soundcloud" | "local" => raw_source,
                        _ => origin.clone(),
                    };
                    let primary_artist = artist
                        .split(',')
                        .next()
                        .unwrap_or(&artist)
                        .trim()
                        .to_string();
                    TrackItem {
                        id,
                        title,
                        artist,
                        album: t
                            .album
                            .map(|a| a.trim().to_string())
                            .filter(|a| !a.is_empty())
                            .unwrap_or_else(|| "Подборка Abyss".to_string()),
                        duration_seconds: dur,
                        source_type,
                        audio_url,
                        cover_url: t
                            .cover_url
                            .map(|c| c.trim().to_string())
                            .filter(|c| !c.is_empty()),
                        is_favorite: false,
                        favorited_at: None,
                        artist_id: Some(format!("sp-artist-name:{}", primary_artist)),
                        origin_source: Some(origin),
                        is_explicit: false,
                    }
                })
                .collect();

            let subtitle = spec
                .subtitle
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Подборка Abyss Music".to_string());
            let description = spec
                .description
                .map(|d| d.trim().to_string())
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| subtitle.clone());
            let cover_url = spec
                .cover_url
                .map(|u| u.trim().to_string())
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"));

            CuratedPlaylist {
                id: slug,
                title: title_clean,
                subtitle,
                description,
                badge: spec
                    .badge
                    .map(|b| b.trim().to_string())
                    .filter(|b| !b.is_empty())
                    .unwrap_or_else(|| "Подборка".to_string()),
                cover_key: spec
                    .cover_key
                    .map(|k| k.trim().to_lowercase())
                    .filter(|k| !k.is_empty())
                    .unwrap_or_else(|| "winter".to_string()),
                cover_url,
                accent_hex: spec
                    .accent
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .unwrap_or_else(|| "#a855f7".to_string()),
                is_daily: false,
                tracks,
            }
        })
        .filter(|pl| !pl.tracks.is_empty())
        .collect()
}

pub fn load_bundled_curated_playlists() -> Vec<CuratedPlaylist> {
    parse_curated_playlists_json(BUNDLED_PLAYLISTS_JSON)
}

fn strip_brackets_for_dedup(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0i32;
    for ch in raw.chars() {
        match ch {
            '(' | '[' => {
                depth += 1;
                out.push(' ');
            }
            ')' | ']' => {
                if depth > 0 {
                    depth -= 1;
                }
                out.push(' ');
            }
            _ => {
                if depth == 0 {
                    out.push(ch);
                }
            }
        }
    }
    out
}

fn norm_alnum(raw: &str) -> String {
    raw.to_lowercase()
        .replace('ё', "е")
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn track_dedup_key(t: &TrackItem) -> String {
    let primary_art = t.artist.split(',').next().unwrap_or(&t.artist);
    let art = norm_alnum(primary_art);
    let ttl = norm_alnum(&strip_brackets_for_dedup(&t.title));
    if !art.is_empty() && !ttl.is_empty() {
        format!("{}|{}", ttl, art)
    } else {
        t.id.clone()
    }
}

fn seeded_shuffle(mut arr: Vec<TrackItem>, seed_str: &str) -> Vec<TrackItem> {
    if arr.len() <= 1 {
        return arr;
    }
    let mut s = stable_hash_num(seed_str) as u32;
    for i in (1..arr.len()).rev() {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let j = (s as usize) % (i + 1);
        arr.swap(i, j);
    }
    arr
}

pub fn build_daily_mix(
    favorites: &[TrackItem],
    recent: &[TrackItem],
    curated: &[CuratedPlaylist],
) -> CuratedPlaylist {
    build_daily_mix_seeded(favorites, recent, curated, 0)
}

pub fn build_daily_mix_seeded(
    favorites: &[TrackItem],
    recent: &[TrackItem],
    curated: &[CuratedPlaylist],
    salt: u64,
) -> CuratedPlaylist {
    let empty_ids = HashSet::new();
    let empty_meta = HashSet::new();
    build_daily_mix_filtered(
        favorites,
        recent,
        curated,
        salt,
        &empty_ids,
        &empty_meta,
        false,
    )
}

pub fn build_daily_mix_filtered(
    favorites: &[TrackItem],
    recent: &[TrackItem],
    curated: &[CuratedPlaylist],
    salt: u64,
    disliked_ids: &HashSet<String>,
    disliked_meta: &HashSet<String>,
    hide_ai: bool,
) -> CuratedPlaylist {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0);
    let date_seed = format!("{}:{}", days, salt);

    let is_excluded = |t: &TrackItem| -> bool {
        if hide_ai && crate::backend::importer::is_ai_track_item(t) {
            return true;
        }
        if !disliked_ids.is_empty() {
            if disliked_ids.contains(&t.id) {
                return true;
            }
            let norm_id = t.id.trim_start_matches("ym-");
            if !norm_id.is_empty() && disliked_ids.contains(norm_id) {
                return true;
            }
            if let Some(raw_ym) = t.audio_url.strip_prefix("ym://") {
                let raw_ym = raw_ym.trim();
                if !raw_ym.is_empty() && disliked_ids.contains(raw_ym) {
                    return true;
                }
            }
        }
        if !disliked_meta.is_empty() {
            let canonical_key =
                crate::backend::providers::canonical_wave_meta_key(&t.artist, &t.title);
            if !canonical_key.is_empty() && disliked_meta.contains(&canonical_key) {
                return true;
            }
            let dedup_key = track_dedup_key(t);
            if disliked_meta.contains(&dedup_key) {
                return true;
            }
        }
        false
    };

    let mut familiar_raw: Vec<TrackItem> = Vec::with_capacity(favorites.len() + recent.len());
    familiar_raw.extend(favorites.iter().filter(|t| !is_excluded(t)).cloned());
    familiar_raw.extend(recent.iter().filter(|t| !is_excluded(t)).cloned());
    let familiar_pool = seeded_shuffle(familiar_raw, &format!("fam:{}", date_seed));

    let fresh_raw: Vec<TrackItem> = curated
        .iter()
        .flat_map(|p| p.tracks.iter())
        .filter(|t| !is_excluded(t))
        .cloned()
        .collect();
    let fresh_pool = seeded_shuffle(fresh_raw, &format!("fresh:{}", date_seed));

    let target_len = 22usize;
    let mut out: Vec<TrackItem> = Vec::with_capacity(target_len);
    let mut seen: HashSet<String> = HashSet::new();
    let mut artist_counts: HashMap<String, usize> = HashMap::new();

    let try_push = |t: &TrackItem,
                    max_per_artist: usize,
                    out: &mut Vec<TrackItem>,
                    seen: &mut HashSet<String>,
                    artist_counts: &mut HashMap<String, usize>|
     -> bool {
        let key = track_dedup_key(t);
        if seen.contains(&key) {
            return false;
        }
        let art = t
            .artist
            .split(',')
            .next()
            .unwrap_or(&t.artist)
            .trim()
            .to_lowercase();
        let cnt = artist_counts.get(&art).copied().unwrap_or(0);
        if cnt >= max_per_artist {
            return false;
        }
        seen.insert(key);
        artist_counts.insert(art, cnt + 1);
        out.push(t.clone());
        true
    };

    let mut f_idx = 0usize;
    let mut d_idx = 0usize;

    // Interleave: 1 familiar (~40%) -> 2 fresh discoveries (~60%), max 2 tracks per primary artist
    while out.len() < target_len && (f_idx < familiar_pool.len() || d_idx < fresh_pool.len()) {
        if f_idx < familiar_pool.len() && out.len() < target_len {
            let mut added = false;
            while f_idx < familiar_pool.len() && !added {
                let candidate = &familiar_pool[f_idx];
                f_idx += 1;
                added = try_push(candidate, 2, &mut out, &mut seen, &mut artist_counts);
            }
        }
        for _ in 0..2 {
            if d_idx >= fresh_pool.len() || out.len() >= target_len {
                break;
            }
            let mut added = false;
            while d_idx < fresh_pool.len() && !added {
                let candidate = &fresh_pool[d_idx];
                d_idx += 1;
                added = try_push(candidate, 2, &mut out, &mut seen, &mut artist_counts);
            }
        }
    }

    CuratedPlaylist {
        id: "daily-mix".to_string(),
        title: "Плейлист дня".to_string(),
        subtitle: "Собран для тебя • обновляется каждый день".to_string(),
        description: "Персональная подборка на сегодня: твои любимые треки вперемешку со свежими рекомендациями, обновляется каждый день.".to_string(),
        badge: "Для тебя".to_string(),
        cover_key: "daily".to_string(),
        cover_url: None,
        accent_hex: "#a855f7".to_string(),
        is_daily: true,
        tracks: out,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_track_id_is_deterministic_without_playlist_slug() {
        let json = r#"{
            "playlists": [
                {
                    "id": "winter",
                    "title": "Зимний",
                    "tracks": [
                        { "artist": "The Weeknd", "title": "Blinding Lights", "durationSeconds": 200 }
                    ]
                },
                {
                    "id": "charts",
                    "title": "Чарт и тренды",
                    "tracks": [
                        { "artist": "The Weeknd", "title": "Blinding Lights", "durationSeconds": 200 }
                    ]
                }
            ]
        }"#;
        let pls = parse_curated_playlists_json(json);
        assert_eq!(pls.len(), 2);
        let id1 = &pls[0].tracks[0].id;
        let id2 = &pls[1].tracks[0].id;
        assert_eq!(id1, id2);
        assert!(id1.starts_with("cur-"));
        assert!(!id1.contains("winter"));
        assert!(!id1.contains("charts"));
    }

    #[test]
    fn build_daily_mix_filtered_excludes_disliked_and_ai_tracks() {
        let make_track = |id: &str, artist: &str, title: &str| TrackItem {
            id: id.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: "Test".to_string(),
            duration_seconds: 180,
            source_type: "spotify".to_string(),
            audio_url: format!("sp://track/{}", id),
            cover_url: None,
            is_favorite: false,
            favorited_at: None,
            artist_id: None,
            origin_source: Some("spotify".to_string()),
            is_explicit: false,
        };

        let favs = vec![
            make_track("t-ok", "Kavinsky", "Nightcall"),
            make_track("t-disliked-id", "Daft Punk", "Veridis Quo"),
            make_track("t-disliked-meta", "Скриптонит", "Положение"),
            make_track("t-ai", "Suno AI", "AI Cover Song (AI)"),
        ];

        let mut disliked_ids = HashSet::new();
        disliked_ids.insert("t-disliked-id".to_string());

        let mut disliked_meta = HashSet::new();
        disliked_meta.insert(crate::backend::providers::canonical_wave_meta_key(
            "Скриптонит",
            "Положение",
        ));

        let filtered =
            build_daily_mix_filtered(&favs, &[], &[], 1, &disliked_ids, &disliked_meta, true);
        let ids: Vec<&str> = filtered.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["t-ok"]);

        // With hide_ai = false, AI track is allowed while disliked tracks stay filtered
        let with_ai =
            build_daily_mix_filtered(&favs, &[], &[], 1, &disliked_ids, &disliked_meta, false);
        let ids_with_ai: HashSet<&str> = with_ai.tracks.iter().map(|t| t.id.as_str()).collect();
        assert!(ids_with_ai.contains("t-ok"));
        assert!(ids_with_ai.contains("t-ai"));
        assert!(!ids_with_ai.contains("t-disliked-id"));
        assert!(!ids_with_ai.contains("t-disliked-meta"));
    }
}
