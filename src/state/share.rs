use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde_json::{json, Map, Value};

use crate::backend::models::TrackItem;

const SHARE_PREFIX_SHORT: &str = "abyss://pl/";
const SHARE_PREFIX_COMPACT: &str = "abyss://p/";
const SHARE_PREFIX: &str = "abyss://playlist/";
const SHARE_PREFIX_ALT: &str = "abyss-music://playlist/";

const SUPABASE_SHARED_PLAYLISTS_URL: &str =
    "https://qahvmioaytmvuguxrrdk.supabase.co/rest/v1/abyss_shared_playlists";
const SUPABASE_PUBLISHABLE_KEY: &str = "sb_publishable_QthZ0YbTQU-HLVaZUj6rNA_REY1sOsE";

const SHORT_CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const MAX_DECOMPRESSED_BYTES: u64 = 2 * 1024 * 1024;

static CODE_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Clone)]
enum DecodedSlot {
    Yandex {
        ym_id: String,
    },
    Embedded {
        track: TrackItem,
    },
    Local {
        query: String,
        title: String,
        artist: String,
        album: Option<String>,
        cover_url: Option<String>,
        artist_id: Option<String>,
        duration_seconds: u64,
    },
}

struct ParsedSharePayload {
    name: String,
    slots: Vec<DecodedSlot>,
    yandex_ids: Vec<String>,
    local_queries: Vec<String>,
}

pub fn is_abyss_share_link(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    lower.starts_with(SHARE_PREFIX_SHORT)
        || lower.starts_with(SHARE_PREFIX_COMPACT)
        || lower.starts_with(SHARE_PREFIX)
        || lower.starts_with(SHARE_PREFIX_ALT)
}

fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'!' | b'\''
            | b'(' | b')' | b'*' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn stable_hash_num(input: &str) -> u64 {
    let mut h: u32 = 2166136261;
    for b in input.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    (h as u64 % 899_999_999) + 100_000_000
}

fn generate_short_code(len: usize) -> String {
    let mut out = String::with_capacity(len);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    for i in 0..len {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(nanos);
        hasher.write_usize(i);
        hasher.write_u64(CODE_COUNTER.fetch_add(1, Ordering::Relaxed));
        let rnd = hasher.finish() as usize;
        let ch = SHORT_CODE_ALPHABET[rnd % SHORT_CODE_ALPHABET.len()] as char;
        out.push(ch);
    }
    out
}

fn build_compact_payload(name: &str, tracks: &[TrackItem]) -> Value {
    let entries: Vec<Value> = tracks
        .iter()
        .map(|track| {
            if let Some(rest) = track.audio_url.strip_prefix("ym://") {
                let raw_id = rest.trim();
                if !raw_id.is_empty() {
                    return Value::String(format!("y:{}", raw_id));
                }
            }
            if let Some(rest) = track.id.strip_prefix("ym-") {
                let raw_id = rest.trim();
                if !raw_id.is_empty() {
                    return Value::String(format!("y:{}", raw_id));
                }
            }
            if let Some(rest) = track.audio_url.strip_prefix("sp://track/") {
                let sp_num = rest.split('?').next().unwrap_or("").trim();
                if !sp_num.is_empty() && sp_num.chars().all(|c| c.is_ascii_digit()) {
                    let dur = track.duration_seconds;
                    let exp = if track.is_explicit { "1" } else { "0" };
                    let clean_art = track.artist.replace('\t', " ").trim().to_string();
                    let clean_title = track.title.replace('\t', " ").trim().to_string();
                    return Value::String(format!(
                        "p:{}:{}:{}:{}\t{}",
                        sp_num, dur, exp, clean_art, clean_title
                    ));
                }
            }
            if track.source_type == "local" || track.id.starts_with("local-") {
                let mut map = Map::new();
                map.insert("l".to_string(), json!(1));
                map.insert("t".to_string(), json!(track.title));
                map.insert("a".to_string(), json!(track.artist));
                let album_trimmed = track.album.trim();
                if !album_trimmed.is_empty() {
                    map.insert("b".to_string(), json!(album_trimmed));
                }
                if track.duration_seconds > 0 {
                    map.insert("d".to_string(), json!(track.duration_seconds));
                }
                if let Some(ref cover) = track.cover_url {
                    let c = cover.trim();
                    if !c.is_empty() && !c.starts_with("data:") {
                        map.insert("c".to_string(), json!(c));
                    }
                }
                if let Some(ref artist_id) = track.artist_id {
                    let ai = artist_id.trim();
                    if !ai.is_empty() {
                        map.insert("ai".to_string(), json!(ai));
                    }
                }
                return Value::Object(map);
            }

            let mut map = Map::new();
            map.insert("i".to_string(), json!(track.id));
            map.insert("t".to_string(), json!(track.title));
            map.insert("a".to_string(), json!(track.artist));
            let album_trimmed = track.album.trim();
            if !album_trimmed.is_empty() {
                map.insert("b".to_string(), json!(album_trimmed));
            }
            map.insert("d".to_string(), json!(track.duration_seconds));
            map.insert("s".to_string(), json!(track.source_type));
            map.insert("u".to_string(), json!(track.audio_url));
            if let Some(ref cover) = track.cover_url {
                let c = cover.trim();
                if !c.is_empty() && !c.starts_with("data:") {
                    map.insert("c".to_string(), json!(c));
                }
            }
            if let Some(ref artist_id) = track.artist_id {
                let ai = artist_id.trim();
                if !ai.is_empty() {
                    map.insert("ai".to_string(), json!(ai));
                }
            }
            if let Some(ref origin) = track.origin_source {
                if !origin.is_empty() && origin != &track.source_type {
                    map.insert("o".to_string(), json!(origin));
                }
            }
            if track.is_explicit {
                map.insert("e".to_string(), json!(1));
            }
            Value::Object(map)
        })
        .collect();

    let clean_name = {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            "Плейлист Abyss Music"
        } else {
            trimmed
        }
    };

    json!({
        "v": 1,
        "n": clean_name,
        "t": entries,
    })
}

pub fn encode_deflate_playlist_share_link(
    name: &str,
    tracks: &[TrackItem],
) -> Result<String, String> {
    if tracks.is_empty() {
        return Err("В плейлисте пока нет треков для отправки".to_string());
    }
    let payload = build_compact_payload(name, tracks);
    let raw_bytes =
        serde_json::to_vec(&payload).map_err(|e| format!("Ошибка сериализации плейлиста: {}", e))?;

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    if encoder.write_all(&raw_bytes).is_ok() {
        if let Ok(compressed) = encoder.finish() {
            let encoded = URL_SAFE_NO_PAD.encode(&compressed);
            return Ok(format!("{}{}", SHARE_PREFIX_COMPACT, encoded));
        }
    }

    let fallback_b64 = URL_SAFE_NO_PAD.encode(&raw_bytes);
    Ok(format!("{}{}", SHARE_PREFIX, fallback_b64))
}

pub fn create_playlist_share_link(name: &str, tracks: &[TrackItem]) -> Result<String, String> {
    if tracks.is_empty() {
        return Err("В плейлисте пока нет треков для отправки".to_string());
    }
    let payload = build_compact_payload(name, tracks);
    let payload_name = payload
        .get("n")
        .and_then(|v| v.as_str())
        .unwrap_or("Плейлист Abyss Music")
        .to_string();

    #[cfg(not(test))]
    {
        let code = generate_short_code(8);
        let body = json!({
            "code": code,
            "name": payload_name,
            "payload": payload,
        });
        let resp_res = crate::backend::providers::shared_http_client()
            .post(SUPABASE_SHARED_PLAYLISTS_URL)
            .timeout(Duration::from_millis(3500))
            .header("apikey", SUPABASE_PUBLISHABLE_KEY)
            .header(
                "Authorization",
                format!("Bearer {}", SUPABASE_PUBLISHABLE_KEY),
            )
            .header("Content-Type", "application/json")
            .header("Prefer", "return=minimal")
            .json(&body)
            .send();

        if let Ok(resp) = resp_res {
            if resp.status().is_success() {
                return Ok(format!("{}{}", SHARE_PREFIX_SHORT, code));
            }
        }
    }

    let _ = payload_name;
    let _ = generate_short_code;
    encode_deflate_playlist_share_link(name, tracks)
}

fn decode_base64url(encoded: &str) -> Result<Vec<u8>, String> {
    let clean = encoded
        .trim()
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_");
    URL_SAFE_NO_PAD
        .decode(clean.as_bytes())
        .map_err(|_| "Не удалось прочитать ссылку на плейлист (данные повреждены)".to_string())
}

fn parse_share_payload_value(parsed: &Value) -> Result<ParsedSharePayload, String> {
    let obj = parsed
        .as_object()
        .ok_or_else(|| "Неверный формат ссылки на плейлист".to_string())?;

    let version = obj.get("v").and_then(|v| v.as_u64()).unwrap_or(0);
    let arr = obj
        .get("t")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "Неподдерживаемая версия ссылки на плейлист".to_string())?;
    if version != 1 {
        return Err("Неподдерживаемая версия ссылки на плейлист".to_string());
    }

    let name = obj
        .get("n")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("Плейлист друга")
        .to_string();

    let mut slots = Vec::with_capacity(arr.len());
    let mut yandex_ids = Vec::new();
    let mut yandex_seen = HashSet::new();
    let mut local_queries = Vec::new();

    for item in arr {
        if let Some(s) = item.as_str() {
            if let Some(rest) = s.strip_prefix("y:") {
                let raw_id = rest.trim().to_string();
                if !raw_id.is_empty() {
                    slots.push(DecodedSlot::Yandex {
                        ym_id: raw_id.clone(),
                    });
                    if yandex_seen.insert(raw_id.clone()) {
                        yandex_ids.push(raw_id);
                    }
                }
                continue;
            }
            if let Some(rest) = s.strip_prefix("p:") {
                let mut parts = rest.splitn(4, ':');
                let sp_num = parts.next().unwrap_or("").trim();
                let dur_str = parts.next().unwrap_or("0").trim();
                let exp_str = parts.next().unwrap_or("0").trim();
                let meta = parts.next().unwrap_or("");
                if !sp_num.is_empty() && !meta.is_empty() {
                    let dur = dur_str.parse::<u64>().unwrap_or(0);
                    let is_explicit = exp_str == "1";
                    let (artist_raw, title_raw) = match meta.split_once('\t') {
                        Some((a, t)) => (a.trim(), t.trim()),
                        None => ("", meta.trim()),
                    };
                    let artist = if artist_raw.is_empty() {
                        "Неизвестный исполнитель".to_string()
                    } else {
                        artist_raw.to_string()
                    };
                    let title = title_raw.to_string();
                    if !title.is_empty() {
                        let primary_artist = artist
                            .split(',')
                            .next()
                            .unwrap_or(&artist)
                            .trim()
                            .to_string();
                        let audio_url = format!(
                            "sp://track/{}?a={}&t={}&d={}",
                            sp_num,
                            url_encode_component(&artist),
                            url_encode_component(&title),
                            dur
                        );
                        slots.push(DecodedSlot::Embedded {
                            track: TrackItem {
                                id: format!("sp-{}", sp_num),
                                title,
                                artist,
                                album: "Spotify".to_string(),
                                duration_seconds: dur,
                                source_type: "spotify".to_string(),
                                audio_url,
                                cover_url: None,
                                is_favorite: false,
                                favorited_at: None,
                                artist_id: Some(format!("sp-artist-name:{}", primary_artist)),
                                origin_source: Some("spotify".to_string()),
                                is_explicit,
                            },
                        });
                    }
                }
                continue;
            }
        }

        if let Some(map) = item.as_object() {
            if map.get("l").and_then(|v| v.as_u64()) == Some(1) {
                let artist = map
                    .get("a")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .unwrap_or("")
                    .to_string();
                let title = map
                    .get("t")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .unwrap_or("")
                    .to_string();
                let duration_seconds = map.get("d").and_then(|v| v.as_u64()).unwrap_or(0);
                let album = map
                    .get("b")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                let cover_url = map
                    .get("c")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                let artist_id = map
                    .get("ai")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                if !title.is_empty() {
                    let query = if artist.is_empty() {
                        title.clone()
                    } else {
                        format!("{} - {}", artist, title)
                    };
                    local_queries.push(query.clone());
                    slots.push(DecodedSlot::Local {
                        query,
                        title,
                        artist,
                        album,
                        cover_url,
                        artist_id,
                        duration_seconds,
                    });
                }
                continue;
            }

            let id = map
                .get("i")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let title = map
                .get("t")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let audio_url = map
                .get("u")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();

            if !id.is_empty() && !title.is_empty() && !audio_url.is_empty() {
                let artist = map
                    .get("a")
                    .and_then(|v| v.as_str())
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Неизвестный исполнитель")
                    .to_string();
                let album = map
                    .get("b")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let duration_seconds = map.get("d").and_then(|v| v.as_u64()).unwrap_or(0);
                let raw_source = map.get("s").and_then(|v| v.as_str()).unwrap_or("yandex");
                let source_type = match raw_source {
                    "spotify" | "soundcloud" | "yandex" | "local" => raw_source.to_string(),
                    _ => "yandex".to_string(),
                };
                let cover_url = map
                    .get("c")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.to_string());
                let artist_id = map
                    .get("ai")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.to_string());
                let origin_source = map
                    .get("o")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.to_string())
                    .or_else(|| Some(source_type.clone()));
                let is_explicit = map.get("e").and_then(|v| v.as_u64()) == Some(1);

                slots.push(DecodedSlot::Embedded {
                    track: TrackItem {
                        id,
                        title,
                        artist,
                        album,
                        duration_seconds,
                        source_type,
                        audio_url,
                        cover_url,
                        is_favorite: false,
                        favorited_at: None,
                        artist_id,
                        origin_source,
                        is_explicit,
                    },
                });
            }
        }
    }

    if slots.is_empty() {
        return Err("В этом плейлисте нет треков".to_string());
    }

    Ok(ParsedSharePayload {
        name,
        slots,
        yandex_ids,
        local_queries,
    })
}

fn norm_match_text(s: &str) -> String {
    s.to_lowercase()
        .replace('ё', "е")
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn resolve_public_yandex_tracks_no_token(track_ids: &[String]) -> Vec<TrackItem> {
    if track_ids.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for chunk in track_ids.chunks(50) {
        let joined = chunk.join(",");
        let Ok(resp) = crate::backend::providers::shared_http_client()
            .post("https://api.music.yandex.net/tracks")
            .header("X-Yandex-Music-Client", "YandexMusicAndroid/24023621")
            .header("Accept-Language", "ru")
            .timeout(Duration::from_millis(4500))
            .form(&[("track-ids", joined.as_str())])
            .send()
        else {
            continue;
        };
        let Ok(val) = resp.json::<Value>() else {
            continue;
        };
        let Some(arr) = val.get("result").and_then(|v| v.as_array()) else {
            continue;
        };
        for item in arr {
            let id_raw = item
                .get("id")
                .and_then(|v| {
                    v.as_str()
                        .map(|s| s.to_string())
                        .or_else(|| v.as_i64().map(|n| n.to_string()))
                })
                .unwrap_or_default();
            if id_raw.is_empty() {
                continue;
            }
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if title.is_empty() {
                continue;
            }
            let artists_vec: Vec<String> = item
                .get("artists")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|ar| ar.get("name").and_then(|n| n.as_str()))
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();
            let artist = if artists_vec.is_empty() {
                "Неизвестный исполнитель".to_string()
            } else {
                artists_vec.join(", ")
            };
            let artist_id = item
                .pointer("/artists/0/id")
                .and_then(|v| {
                    v.as_str()
                        .map(|s| s.to_string())
                        .or_else(|| v.as_i64().map(|n| n.to_string()))
                });
            let album = item
                .pointer("/albums/0/title")
                .and_then(|v| v.as_str())
                .unwrap_or("Яндекс Музыка")
                .to_string();
            let duration_seconds = item
                .get("durationMs")
                .and_then(|v| v.as_u64())
                .map(|ms| ms / 1000)
                .unwrap_or(0);
            let cover_url = item
                .get("coverUri")
                .or_else(|| item.pointer("/albums/0/coverUri"))
                .and_then(|v| v.as_str())
                .map(|uri| format!("https://{}", uri.replace("%%", "400x400")));
            let is_explicit = item
                .get("contentWarning")
                .and_then(|v| v.as_str())
                .map(|w| w.eq_ignore_ascii_case("explicit"))
                .unwrap_or(false);

            out.push(TrackItem {
                id: format!("ym-{}", id_raw),
                title,
                artist,
                album,
                duration_seconds,
                source_type: "yandex".to_string(),
                audio_url: format!("ym://{}", id_raw),
                cover_url,
                is_favorite: false,
                favorited_at: None,
                artist_id,
                origin_source: Some("yandex".to_string()),
                is_explicit,
            });
        }
    }
    out
}

pub fn decode_playlist_share_link_with_token(
    raw: &str,
    ym_token: Option<&str>,
) -> Result<(String, Vec<TrackItem>), String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();

    let payload_val: Value = if lower.starts_with(SHARE_PREFIX_SHORT) {
        let after = &trimmed[SHARE_PREFIX_SHORT.len()..];
        let code = after
            .split(|c: char| c.is_whitespace() || c == '?' || c == '#' || c == '/')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();

        let valid_code = (4..=24).contains(&code.len())
            && code
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_' || c == '-');
        if !valid_code {
            return Err("Некорректный код плейлиста Abyss Music".to_string());
        }

        let url = format!(
            "{}?code=eq.{}&select=payload&limit=1",
            SUPABASE_SHARED_PLAYLISTS_URL,
            url_encode_component(&code)
        );
        let resp = crate::backend::providers::shared_http_client()
            .get(&url)
            .timeout(Duration::from_millis(6000))
            .header("apikey", SUPABASE_PUBLISHABLE_KEY)
            .header(
                "Authorization",
                format!("Bearer {}", SUPABASE_PUBLISHABLE_KEY),
            )
            .send()
            .map_err(|_| "Не удалось загрузить плейлист по короткой ссылке".to_string())?;

        if !resp.status().is_success() {
            return Err("Не удалось загрузить плейлист по короткой ссылке".to_string());
        }
        let rows: Value = resp
            .json()
            .map_err(|_| "Не удалось разобрать ответ короткой ссылки".to_string())?;
        rows.as_array()
            .and_then(|arr| arr.first())
            .and_then(|row| row.get("payload"))
            .filter(|p| !p.is_null())
            .cloned()
            .ok_or_else(|| format!("Плейлист с кодом {} не найден", code))?
    } else if lower.starts_with(SHARE_PREFIX_COMPACT) {
        let after = &trimmed[SHARE_PREFIX_COMPACT.len()..];
        let encoded = after
            .split(|c: char| c.is_whitespace() || c == '?' || c == '#')
            .next()
            .unwrap_or("")
            .trim();
        if encoded.is_empty() {
            return Err("Ссылка на плейлист пуста".to_string());
        }
        let compressed = decode_base64url(encoded)?;
        let decoder = DeflateDecoder::new(&compressed[..]);
        let mut limited = Read::take(decoder, MAX_DECOMPRESSED_BYTES + 1);
        let mut decompressed = Vec::new();
        limited
            .read_to_end(&mut decompressed)
            .map_err(|_| "Не удалось распаковать сжатую ссылку на плейлист".to_string())?;
        if decompressed.len() as u64 > MAX_DECOMPRESSED_BYTES {
            return Err("Слишком большой плейлист в ссылке".to_string());
        }
        serde_json::from_slice(&decompressed)
            .map_err(|_| "Не удалось распаковать сжатую ссылку на плейлист".to_string())?
    } else if lower.starts_with(SHARE_PREFIX) || lower.starts_with(SHARE_PREFIX_ALT) {
        let prefix_len = if lower.starts_with(SHARE_PREFIX) {
            SHARE_PREFIX.len()
        } else {
            SHARE_PREFIX_ALT.len()
        };
        let after = &trimmed[prefix_len..];
        let encoded = after
            .split(|c: char| c.is_whitespace() || c == '?' || c == '#')
            .next()
            .unwrap_or("")
            .trim();
        if encoded.is_empty() {
            return Err("Ссылка на плейлист пуста".to_string());
        }
        let raw_bytes = decode_base64url(encoded)?;
        serde_json::from_slice(&raw_bytes)
            .map_err(|_| "Не удалось прочитать ссылку на плейлист (данные повреждены)".to_string())?
    } else {
        return Err("Это не ссылка на плейлист Abyss Music".to_string());
    };

    let decoded = parse_share_payload_value(&payload_val)?;

    // Resolve Yandex IDs when online
    #[cfg(not(test))]
    let ym_map: HashMap<String, TrackItem> = {
        let mut map = HashMap::new();
        if !decoded.yandex_ids.is_empty() {
            let resolved = if let Some(tok) = ym_token.filter(|t| !t.trim().is_empty()) {
                match crate::backend::providers::resolve_yandex_tracks_batched(
                    tok,
                    &decoded.yandex_ids,
                ) {
                    Ok(v) if !v.is_empty() => v,
                    _ => resolve_public_yandex_tracks_no_token(&decoded.yandex_ids),
                }
            } else {
                resolve_public_yandex_tracks_no_token(&decoded.yandex_ids)
            };
            for tr in resolved {
                let raw_id = tr
                    .audio_url
                    .strip_prefix("ym://")
                    .or_else(|| tr.id.strip_prefix("ym-"))
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if !raw_id.is_empty() {
                    map.insert(raw_id, tr);
                }
            }
        }
        map
    };
    #[cfg(test)]
    let ym_map: HashMap<String, TrackItem> = {
        let _ = (&decoded.yandex_ids, ym_token, resolve_public_yandex_tracks_no_token);
        HashMap::new()
    };

    // Resolve local queries via catalog matcher when online
    #[cfg(not(test))]
    let local_map: HashMap<String, TrackItem> = {
        let mut map = HashMap::new();
        if !decoded.local_queries.is_empty() {
            let joined = decoded.local_queries.join("\n");
            if let Ok(matched) =
                crate::backend::importer::import_external_tracks(&joined, ym_token.unwrap_or(""))
            {
                let mut remaining = matched.tracks;
                for query in &decoded.local_queries {
                    let (q_art, q_ttl) = match query.split_once(" - ") {
                        Some((a, t)) => (norm_match_text(a), norm_match_text(t)),
                        None => (String::new(), norm_match_text(query)),
                    };
                    let mut found_idx = remaining.iter().position(|t| {
                        let t_ttl = norm_match_text(&t.title);
                        let t_art = norm_match_text(&t.artist);
                        let ttl_ok = !q_ttl.is_empty()
                            && (t_ttl == q_ttl
                                || t_ttl.contains(&q_ttl)
                                || q_ttl.contains(&t_ttl));
                        let art_ok = q_art.is_empty()
                            || t_art.contains(&q_art)
                            || q_art.contains(&t_art);
                        ttl_ok && art_ok
                    });
                    if found_idx.is_none() && !q_ttl.is_empty() {
                        found_idx = remaining
                            .iter()
                            .position(|t| norm_match_text(&t.title) == q_ttl);
                    }
                    if let Some(idx) = found_idx {
                        map.insert(query.clone(), remaining.remove(idx));
                    }
                }
            }
        }
        map
    };
    #[cfg(test)]
    let local_map: HashMap<String, TrackItem> = {
        let _ = (&decoded.local_queries, norm_match_text);
        HashMap::new()
    };

    let mut final_tracks = Vec::with_capacity(decoded.slots.len());
    let mut seen_ids = HashSet::new();

    for slot in decoded.slots {
        let track = match slot {
            DecodedSlot::Yandex { ym_id } => ym_map.get(&ym_id).cloned().unwrap_or_else(|| TrackItem {
                id: format!("ym-{}", ym_id),
                title: format!("Трек #{}", ym_id),
                artist: "Яндекс Музыка".to_string(),
                album: "Яндекс Музыка".to_string(),
                duration_seconds: 0,
                source_type: "yandex".to_string(),
                audio_url: format!("ym://{}", ym_id),
                cover_url: None,
                is_favorite: false,
                favorited_at: None,
                artist_id: None,
                origin_source: Some("yandex".to_string()),
                is_explicit: false,
            }),
            DecodedSlot::Embedded { track } => track,
            DecodedSlot::Local {
                query,
                title,
                artist,
                album,
                cover_url,
                artist_id,
                duration_seconds,
            } => local_map.get(&query).cloned().unwrap_or_else(|| {
                let disp_artist = if artist.is_empty() {
                    "Неизвестный исполнитель".to_string()
                } else {
                    artist
                };
                let dur = if duration_seconds > 0 {
                    duration_seconds
                } else {
                    180
                };
                let num_id = stable_hash_num(&format!(
                    "{}::{}",
                    disp_artist.to_lowercase(),
                    title.to_lowercase()
                ));
                let primary_art = disp_artist
                    .split(',')
                    .next()
                    .unwrap_or(&disp_artist)
                    .trim()
                    .to_string();
                TrackItem {
                    id: format!("sp-{}", num_id),
                    title: title.clone(),
                    artist: disp_artist.clone(),
                    album: album.unwrap_or_else(|| "Abyss Share".to_string()),
                    duration_seconds: dur,
                    source_type: "spotify".to_string(),
                    audio_url: format!(
                        "sp://track/{}?a={}&t={}&d={}",
                        num_id,
                        url_encode_component(&disp_artist),
                        url_encode_component(&title),
                        dur
                    ),
                    cover_url,
                    is_favorite: false,
                    favorited_at: None,
                    artist_id: artist_id
                        .or_else(|| Some(format!("sp-artist-name:{}", primary_art))),
                    origin_source: Some("spotify".to_string()),
                    is_explicit: false,
                }
            }),
        };

        if seen_ids.insert(track.id.clone()) {
            final_tracks.push(track);
        }
    }

    if final_tracks.is_empty() {
        return Err("Не удалось восстановить треки из ссылки на плейлист".to_string());
    }

    Ok((decoded.name, final_tracks))
}

pub fn decode_playlist_share_link(raw: &str) -> Result<(String, Vec<TrackItem>), String> {
    decode_playlist_share_link_with_token(raw, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_abyss_share_link_prefixes() {
        assert!(is_abyss_share_link("  abyss://pl/K7M9P2XQ "));
        assert!(is_abyss_share_link("abyss://p/eJyrVkrLz1eyUkpKLFKqBQAdegZB"));
        assert!(is_abyss_share_link("ABYSS://PLAYLIST/eyJ2IjoxfQ"));
        assert!(is_abyss_share_link("abyss-music://playlist/eyJ2IjoxfQ"));
        assert!(!is_abyss_share_link("https://open.spotify.com/playlist/123"));
    }

    #[test]
    fn test_round_trip_deflate_share_link() {
        let sample_tracks = vec![
            TrackItem {
                id: "sp-987654321".to_string(),
                title: "After Hours".to_string(),
                artist: "The Weeknd".to_string(),
                album: "After Hours".to_string(),
                duration_seconds: 361,
                source_type: "spotify".to_string(),
                audio_url: "sp://track/987654321?a=The%20Weeknd&t=After%20Hours&d=361".to_string(),
                cover_url: None,
                is_favorite: false,
                favorited_at: None,
                artist_id: Some("sp-artist-name:The Weeknd".to_string()),
                origin_source: Some("spotify".to_string()),
                is_explicit: true,
            },
            TrackItem {
                id: "sc-555111".to_string(),
                title: "Nightcall".to_string(),
                artist: "Kavinsky".to_string(),
                album: "OutRun".to_string(),
                duration_seconds: 258,
                source_type: "soundcloud".to_string(),
                audio_url: "sc://track/555111".to_string(),
                cover_url: None,
                is_favorite: false,
                favorited_at: None,
                artist_id: None,
                origin_source: Some("soundcloud".to_string()),
                is_explicit: false,
            },
            TrackItem {
                id: "ym-43210".to_string(),
                title: "Положение".to_string(),
                artist: "Скриптонит".to_string(),
                album: "Дом с нормальными явлениями".to_string(),
                duration_seconds: 284,
                source_type: "yandex".to_string(),
                audio_url: "ym://43210".to_string(),
                cover_url: None,
                is_favorite: true,
                favorited_at: None,
                artist_id: None,
                origin_source: Some("yandex".to_string()),
                is_explicit: true,
            },
            TrackItem {
                id: "local-1".to_string(),
                title: "Судно".to_string(),
                artist: "Молчат Дома".to_string(),
                album: "Этажи".to_string(),
                duration_seconds: 141,
                source_type: "local".to_string(),
                audio_url: "C:\\Music\\sudno.mp3".to_string(),
                cover_url: None,
                is_favorite: false,
                favorited_at: None,
                artist_id: None,
                origin_source: Some("local".to_string()),
                is_explicit: false,
            },
        ];

        let link = encode_deflate_playlist_share_link("Ночной драйв", &sample_tracks)
            .expect("deflate encode should succeed");
        assert!(link.starts_with("abyss://p/"), "expected abyss://p/ link, got {}", link);
        assert!(is_abyss_share_link(&link));

        let (decoded_name, decoded_tracks) =
            decode_playlist_share_link(&link).expect("deflate decode should succeed");
        assert_eq!(decoded_name, "Ночной драйв");
        assert_eq!(decoded_tracks.len(), 4);

        assert_eq!(decoded_tracks[0].id, "sp-987654321");
        assert_eq!(decoded_tracks[0].title, "After Hours");
        assert_eq!(decoded_tracks[0].artist, "The Weeknd");
        assert_eq!(decoded_tracks[0].duration_seconds, 361);
        assert!(decoded_tracks[0].is_explicit);

        assert_eq!(decoded_tracks[1].id, "sc-555111");
        assert_eq!(decoded_tracks[1].title, "Nightcall");
        assert_eq!(decoded_tracks[1].source_type, "soundcloud");

        assert_eq!(decoded_tracks[2].id, "ym-43210");
        assert_eq!(decoded_tracks[2].audio_url, "ym://43210");

        assert_eq!(decoded_tracks[3].title, "Судно");
        assert_eq!(decoded_tracks[3].artist, "Молчат Дома");
        assert_eq!(decoded_tracks[3].duration_seconds, 141);
        assert_eq!(decoded_tracks[3].album, "Этажи");
    }

    #[test]
    fn test_deflate_zip_bomb_is_rejected() {
        // Compress > 2 MB of repetitive bytes (high compression ratio deflate bomb)
        let huge = vec![b'A'; (MAX_DECOMPRESSED_BYTES as usize) + 64 * 1024];
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(&huge).expect("deflate write");
        let compressed = encoder.finish().expect("deflate finish");
        assert!(
            compressed.len() < 16 * 1024,
            "bomb should compress very small"
        );

        let link = format!("{}{}", SHARE_PREFIX_COMPACT, URL_SAFE_NO_PAD.encode(&compressed));
        let err = decode_playlist_share_link(&link).expect_err("zip bomb must be rejected");
        assert_eq!(err, "Слишком большой плейлист в ссылке");
    }

    #[test]
    fn test_share_preserves_optional_album_cover_and_artist_id() {
        let tracks = vec![
            TrackItem {
                id: "sc-777".to_string(),
                title: "Resonance".to_string(),
                artist: "HOME".to_string(),
                album: "Odyssey".to_string(),
                duration_seconds: 212,
                source_type: "soundcloud".to_string(),
                audio_url: "sc://track/777".to_string(),
                cover_url: Some("https://i1.sndcdn.com/artworks-test.jpg".to_string()),
                is_favorite: false,
                favorited_at: None,
                artist_id: Some("sc-artist-123".to_string()),
                origin_source: Some("soundcloud".to_string()),
                is_explicit: false,
            },
            TrackItem {
                id: "local-42".to_string(),
                title: "Клетка".to_string(),
                artist: "Молчат Дома".to_string(),
                album: "Этажи".to_string(),
                duration_seconds: 245,
                source_type: "local".to_string(),
                audio_url: "C:\\Music\\kletka.mp3".to_string(),
                cover_url: Some("https://example.com/etazhi.jpg".to_string()),
                is_favorite: false,
                favorited_at: None,
                artist_id: Some("local-artist-md".to_string()),
                origin_source: Some("local".to_string()),
                is_explicit: false,
            },
        ];

        let link = encode_deflate_playlist_share_link("Synthwave", &tracks)
            .expect("encode should succeed");
        let (_, decoded) = decode_playlist_share_link(&link).expect("decode should succeed");
        assert_eq!(decoded.len(), 2);

        assert_eq!(decoded[0].album, "Odyssey");
        assert_eq!(
            decoded[0].cover_url.as_deref(),
            Some("https://i1.sndcdn.com/artworks-test.jpg")
        );
        assert_eq!(decoded[0].artist_id.as_deref(), Some("sc-artist-123"));

        assert_eq!(decoded[1].album, "Этажи");
        assert_eq!(
            decoded[1].cover_url.as_deref(),
            Some("https://example.com/etazhi.jpg")
        );
        assert_eq!(decoded[1].artist_id.as_deref(), Some("local-artist-md"));
    }
}
