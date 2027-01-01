use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use crate::models::TrackItem;

const YM_API: &str = "https://api.music.yandex.net";
const YM_CLIENT_HEADER: &str = "YandexMusicAndroid/24023621";
const LRCLIB_API: &str = "https://lrclib.net/api";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackLyrics {
    pub synced_lyrics: Option<String>,
    pub plain_lyrics: Option<String>,
    pub instrumental: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistAlbum {
    pub id: String,
    pub title: String,
    pub year: Option<u64>,
    pub release_date: Option<String>,
    pub cover_url: Option<String>,
    pub album_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimilarArtist {
    pub id: String,
    pub name: String,
    pub cover_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchArtistItem {
    pub id: String,
    pub name: String,
    pub cover_url: Option<String>,
    pub tracks_count: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YandexSearchResult {
    pub artists: Vec<SearchArtistItem>,
    pub tracks: Vec<TrackItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPlatformCatalog {
    pub tracks: Vec<TrackItem>,
    pub albums: Vec<ArtistAlbum>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPlatformCatalogs {
    pub spotify: ArtistPlatformCatalog,
    pub yandex: ArtistPlatformCatalog,
    pub soundcloud: ArtistPlatformCatalog,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistProfile {
    pub id: String,
    pub name: String,
    pub cover_url: Option<String>,
    pub genres: Vec<String>,
    pub tracks_count: u64,
    pub albums_count: u64,
    pub likes_count: u64,
    pub monthly_listeners: u64,
    pub popular_tracks: Vec<TrackItem>,
    pub all_tracks: Vec<TrackItem>,
    pub albums: Vec<ArtistAlbum>,
    pub similar_artists: Vec<SimilarArtist>,
    #[serde(default)]
    pub listening_sec: u64,
    #[serde(default)]
    pub platform_catalogs: ArtistPlatformCatalogs,
}

pub fn format_unix_iso8601(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let sod = (secs % 86400) as i64;

    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };

    let hour = sod / 3600;
    let min = (sod % 3600) / 60;
    let sec = sod % 60;

    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, m, d, hour, min, sec
    )
}

fn iso_timestamp_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format_unix_iso8601(secs)
}

pub fn current_utc_year() -> u64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = (secs / 86400) as i64;
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    year.max(2025) as u64
}

/// Парсит ISO-8601 строку (например `2026-12-09T16:20:00Z` или `+03:00`) в Unix миллисекунды
pub fn parse_iso8601_to_unix_ms(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 19 {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let min: i64 = s.get(14..16)?.parse().ok()?;
    let sec: i64 = s.get(17..19)?.parse().ok()?;
    if !(1..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = (if month > 2 { month - 3 } else { month + 9 }) as u64;
    let doy = (153 * mp + 2) / 5 + (day as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + (doe as i64) - 719468;

    let mut total_secs = days
        .checked_mul(86400)?
        .checked_add(hour * 3600 + min * 60 + sec)?;
    let mut frac_ms: i64 = 0;

    let tail = s.get(19..)?;
    let tz_part = if let Some(after_dot) = tail.strip_prefix('.') {
        let digits: String = after_dot.chars().take_while(|c| c.is_ascii_digit()).collect();
        let rest = &after_dot[digits.len()..];
        if !digits.is_empty() {
            let mut padded = digits.chars().take(3).collect::<String>();
            while padded.len() < 3 {
                padded.push('0');
            }
            frac_ms = padded.parse::<i64>().unwrap_or(0);
        }
        rest
    } else {
        tail
    };

    if tz_part.starts_with('+') || tz_part.starts_with('-') {
        let sign = if tz_part.starts_with('+') { 1i64 } else { -1i64 };
        let rest = &tz_part[1..];
        let (tzh, tzm) = if rest.len() >= 5 && rest.as_bytes()[2] == b':' {
            (
                rest.get(0..2).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
                rest.get(3..5).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
            )
        } else if rest.len() >= 4 && rest.as_bytes()[..4].iter().all(|b| b.is_ascii_digit()) {
            (
                rest.get(0..2).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
                rest.get(2..4).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
            )
        } else if rest.len() >= 2 && rest.as_bytes()[..2].iter().all(|b| b.is_ascii_digit()) {
            (
                rest.get(0..2).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0),
                0,
            )
        } else {
            (0, 0)
        };
        total_secs -= sign * (tzh * 3600 + tzm * 60);
    }

    total_secs.checked_mul(1000)?.checked_add(frac_ms)
}

pub fn normalize_artist_key(raw: &str) -> String {
    raw.trim()
        .to_lowercase()
        .replace('ё', "е")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn names_match_ci(a: &str, b: &str) -> bool {
    let na = normalize_artist_key(a);
    let nb = normalize_artist_key(b);
    !na.is_empty() && na == nb
}

fn build_http_client() -> Arc<reqwest::blocking::Client> {
    Arc::new(
        reqwest::blocking::Client::builder()
            .connect_timeout(Duration::from_secs(6))
            .pool_max_idle_per_host(12)
            .pool_idle_timeout(Duration::from_secs(25))
            .tcp_keepalive(Duration::from_secs(20))
            .timeout(Duration::from_secs(12))
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new()),
    )
}

fn build_stream_http_client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(45))
        .pool_max_idle_per_host(6)
        .pool_idle_timeout(Duration::from_secs(20))
        .tcp_keepalive(Duration::from_secs(15))
        .build()
        .unwrap_or_else(|_| reqwest::blocking::Client::new())
}

static SHARED_HTTP_CLIENT: OnceLock<RwLock<Arc<reqwest::blocking::Client>>> = OnceLock::new();
static STREAM_HTTP_CLIENT: OnceLock<RwLock<reqwest::blocking::Client>> = OnceLock::new();
static LAST_HTTP_REBUILD: OnceLock<Mutex<Instant>> = OnceLock::new();

/// Единый пул HTTP-соединений с Keep-Alive и автоматическим gzip/deflate сжатием
pub fn shared_http_client() -> Arc<reqwest::blocking::Client> {
    let lock = SHARED_HTTP_CLIENT.get_or_init(|| RwLock::new(build_http_client()));
    Arc::clone(&lock.read().unwrap_or_else(|e| e.into_inner()))
}

/// Отдельный потоковый HTTP-клиент для аудио: короткий connect/read таймаут (быстро отлавливает зависшие VPN-сокеты),
/// без общего `.timeout(...)`, чтобы длинные миксы не обрывались.
pub fn stream_http_client() -> reqwest::blocking::Client {
    let lock = STREAM_HTTP_CLIENT.get_or_init(|| RwLock::new(build_stream_http_client()));
    lock.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Пересоздаёт пул HTTP-соединений (помогает восстановиться после переключения VPN/прокси без перезапуска)
pub fn rebuild_shared_http_client() {
    let rate = LAST_HTTP_REBUILD.get_or_init(|| Mutex::new(Instant::now() - Duration::from_secs(10)));
    if let Ok(mut last) = rate.lock() {
        if last.elapsed() < Duration::from_secs(3) {
            return;
        }
        *last = Instant::now();
    }
    let lock = SHARED_HTTP_CLIENT.get_or_init(|| RwLock::new(build_http_client()));
    if let Ok(mut guard) = lock.write() {
        *guard = build_http_client();
    }
    let stream_lock = STREAM_HTTP_CLIENT.get_or_init(|| RwLock::new(build_stream_http_client()));
    if let Ok(mut guard) = stream_lock.write() {
        *guard = build_stream_http_client();
    }
}

#[derive(Clone)]
struct YmClient<'a> {
    http: Arc<reqwest::blocking::Client>,
    token: &'a str,
}

impl<'a> YmClient<'a> {
    fn get(&self, url: &str) -> reqwest::blocking::RequestBuilder {
        self.http
            .get(url)
            .header(reqwest::header::AUTHORIZATION, format!("OAuth {}", self.token))
            .header("X-Yandex-Music-Client", YM_CLIENT_HEADER)
    }

    fn post(&self, url: &str) -> reqwest::blocking::RequestBuilder {
        self.http
            .post(url)
            .header(reqwest::header::AUTHORIZATION, format!("OAuth {}", self.token))
            .header("X-Yandex-Music-Client", YM_CLIENT_HEADER)
    }
}

fn validate_ym_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == ':' || c == '-' || c == '_')
    {
        return Err("Некорректный идентификатор Яндекс Музыки".to_string());
    }
    Ok(trimmed.to_string())
}

fn send_json(req: reqwest::blocking::RequestBuilder) -> Result<Value, String> {
    let resp = req.send().map_err(|e| {
        if e.is_connect() || e.is_request() || e.is_timeout() {
            rebuild_shared_http_client();
        }
        e.to_string()
    })?;
    resp.error_for_status()
        .map_err(|e| format!("Ошибка API Яндекс Музыки: {}", e))?
        .json::<Value>()
        .map_err(|e| e.to_string())
}

fn ym_client(token: &str) -> Result<YmClient<'_>, String> {
    let clean = token.trim();
    if clean.is_empty() {
        return Err("Токен Яндекс Музыки не задан. Войдите в аккаунт Яндекс ID.".to_string());
    }
    Ok(YmClient {
        http: shared_http_client(),
        token: clean,
    })
}

fn extract_track_year(t: &Value) -> Option<u64> {
    t.get("year")
        .and_then(|v| v.as_u64())
        .or_else(|| {
            t.get("albums")
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .and_then(|a| a.get("year"))
                .and_then(|v| v.as_u64())
        })
        .or_else(|| {
            t.get("albums")
                .and_then(|a| a.as_array())
                .and_then(|a| a.first())
                .and_then(|a| a.get("releaseDate"))
                .and_then(|v| v.as_str())
                .and_then(|s| s.get(0..4))
                .and_then(|y| y.parse::<u64>().ok())
        })
}

fn extract_json_id_str(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    } else if let Some(n) = v.as_u64() {
        return Some(n.to_string());
    } else if let Some(n) = v.as_i64() {
        return Some(n.to_string());
    }
    None
}

fn raw_track_belongs_to_artist(raw: &Value, target_id: &str, target_norm_name: &str) -> bool {
    let Some(artists) = raw.get("artists").and_then(|v| v.as_array()) else {
        return false;
    };
    artists.iter().any(|item| {
        let id_ok = !target_id.is_empty()
            && item
                .get("id")
                .and_then(extract_json_id_str)
                .map(|id| id == target_id)
                .unwrap_or(false);
        if id_ok {
            return true;
        }
        !target_norm_name.is_empty()
            && item
                .get("name")
                .and_then(|n| n.as_str())
                .map(|n| normalize_artist_key(n) == target_norm_name)
                .unwrap_or(false)
    })
}

fn raw_album_belongs_to_artist(raw: &Value, target_id: &str, target_norm_name: &str) -> bool {
    if raw.get("various").and_then(|v| v.as_bool()).unwrap_or(false) {
        return false;
    }
    let raw_type = raw
        .get("type")
        .or_else(|| raw.get("metaType"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if raw_type == "compilation" {
        return false;
    }
    if let Some(artists) = raw.get("artists").and_then(|v| v.as_array()) {
        if !artists.is_empty() {
            return artists.iter().any(|item| {
                let id_ok = !target_id.is_empty()
                    && item
                        .get("id")
                        .and_then(extract_json_id_str)
                        .map(|id| id == target_id)
                        .unwrap_or(false);
                if id_ok {
                    return true;
                }
                !target_norm_name.is_empty()
                    && item
                        .get("name")
                        .and_then(|n| n.as_str())
                        .map(|n| normalize_artist_key(n) == target_norm_name)
                        .unwrap_or(false)
            });
        }
    }
    true
}

fn parse_ym_track(t: &Value) -> Option<TrackItem> {
    let id = extract_json_id_str(t.get("id")?)?;
    let title = t.get("title")?.as_str()?.to_string();

    let artists_arr = t.get("artists").and_then(|a| a.as_array());
    let primary_artist_id = artists_arr
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("id"))
        .and_then(extract_json_id_str);

    let artist = artists_arr
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Неизвестный исполнитель".to_string());

    let album_obj = t.get("albums").and_then(|a| a.as_array()).and_then(|a| a.first());
    let album = album_obj
        .and_then(|a| a.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("Яндекс Музыка")
        .to_string();

    let duration_ms = t.get("durationMs").and_then(|v| v.as_u64()).unwrap_or(0);

    let cover_url = t
        .get("coverUri")
        .or_else(|| album_obj.and_then(|a| a.get("coverUri")))
        .and_then(|v| v.as_str())
        .map(|uri| format!("https://{}", uri.replace("%%", "400x400")));

    let is_explicit = t
        .get("contentWarning")
        .and_then(|v| v.as_str())
        .map(|s| s.eq_ignore_ascii_case("explicit"))
        .unwrap_or(false)
        || t.get("explicit").and_then(|v| v.as_bool()).unwrap_or(false)
        || album_obj
            .and_then(|a| a.get("contentWarning"))
            .and_then(|v| v.as_str())
            .map(|s| s.eq_ignore_ascii_case("explicit"))
            .unwrap_or(false);

    Some(TrackItem {
        id: format!("ym-{}", id),
        title,
        artist,
        album,
        duration_seconds: duration_ms / 1000,
        source_type: "yandex".to_string(),
        audio_url: format!("ym://{}", id),
        cover_url,
        is_favorite: false,
        favorited_at: None,
        artist_id: primary_artist_id,
        origin_source: None,
        is_explicit,
    })
}

fn parse_ym_cover(obj: &Value, size: &str) -> Option<String> {
    obj.pointer("/cover/uri")
        .or_else(|| obj.get("coverUri"))
        .or_else(|| obj.get("ogImage"))
        .and_then(|v| v.as_str())
        .map(|uri| format!("https://{}", uri.replace("%%", size)))
}

fn parse_ym_album(a: &Value) -> Option<ArtistAlbum> {
    let id = a.get("id")?.to_string().trim_matches('"').to_string();
    let title = a.get("title")?.as_str()?.to_string();
    let release_date = a
        .get("releaseDate")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let year = a.get("year").and_then(|v| v.as_u64()).or_else(|| {
        release_date
            .as_deref()
            .and_then(|s| s.get(0..4))
            .and_then(|y| y.parse::<u64>().ok())
    });
    let cover_url = parse_ym_cover(a, "400x400");
    let raw_type = a
        .get("type")
        .or_else(|| a.get("metaType"))
        .and_then(|v| v.as_str())
        .unwrap_or("album");
    let album_type = match raw_type {
        "single" => "Сингл".to_string(),
        "ep" => "EP".to_string(),
        "compilation" => "Сборник".to_string(),
        _ => "Альбом".to_string(),
    };

    Some(ArtistAlbum {
        id,
        title,
        year,
        release_date,
        cover_url,
        album_type,
    })
}

fn is_valid_yandex_track_id(raw: &str) -> Option<String> {
    let clean = raw
        .trim()
        .trim_start_matches("ym-")
        .trim_start_matches("ym://")
        .trim();
    if clean.is_empty() {
        return None;
    }
    let id_part = clean.split(':').next().unwrap_or("");
    if id_part.is_empty() || !id_part.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(clean.to_string())
}

fn resolve_wave_station(genre: Option<&str>, language: Option<&str>) -> &'static str {
    let lang_low = language.unwrap_or("").trim().to_lowercase();
    let is_rus = lang_low.contains("рус") || lang_low == "russian" || lang_low == "ru";
    let is_eng = lang_low.contains("англ")
        || lang_low.contains("иностр")
        || lang_low == "english"
        || lang_low == "en";
    let genre_low = genre.map(|g| g.trim().to_lowercase());
    match genre_low.as_deref() {
        Some("хип-хоп") | Some("хип хоп") | Some("рэп") | Some("hip-hop") | Some("hip hop")
        | Some("rap") => {
            if is_rus {
                "genre:rusrap"
            } else if is_eng {
                "genre:foreignrap"
            } else {
                "genre:rap"
            }
        }
        Some("рок") | Some("rock") => {
            if is_rus {
                "genre:rusrock"
            } else if is_eng {
                "genre:rock"
            } else {
                "genre:allrock"
            }
        }
        Some("электроника") | Some("electronic") | Some("electronics") => "genre:electronics",
        Some("инди") | Some("indie") => {
            if is_rus {
                "genre:local-indie"
            } else {
                "genre:indie"
            }
        }
        Some("лоу-фай") | Some("лоу фай") | Some("lofi") | Some("lo-fi") => {
            "micro-genre:lofi-hip-hop"
        }
        Some("акустика") | Some("acoustic") => "micro-genre:acoustic",
        Some("поп") | Some("pop") => {
            if is_rus {
                "genre:ruspop"
            } else {
                "genre:pop"
            }
        }
        Some("r'n'b") | Some("r&b") | Some("rnb") | Some("рнб") => "genre:rnb",
        Some("джаз") | Some("jazz") => "genre:jazz",
        Some("фонк") | Some("phonk") => "genre:phonkgenre",
        Some("бибоп") | Some("bebop") => "genre:bebopgenre",
        Some("биг-бит") | Some("биг бит") | Some("big-beat") | Some("big beat") => {
            "micro-genre:big-beat"
        }
        Some("битпоп") | Some("bitpop") => "micro-genre:bitpop",
        Some("синтвейв") | Some("ночной вайб") | Some("synthwave") => "micro-genre:synthwave",
        Some("метал") | Some("металл") | Some("metal") => "genre:metal",
        Some("классика") | Some("classical") => "genre:classicalmusic",
        Some("шансон") | Some("shanson") | Some("chanson") => "genre:shanson",
        _ => "user:onyourwave",
    }
}

fn resolve_wave_primary_station(
    genre: Option<&str>,
    mood: Option<&str>,
    activity: Option<&str>,
    language: Option<&str>,
) -> &'static str {
    let genre_clean = genre.map(str::trim).filter(|s| !s.is_empty());
    if genre_clean.is_some() {
        return resolve_wave_station(genre_clean, language);
    }

    let activity_clean = activity.map(str::trim).filter(|s| !s.is_empty());
    if let Some(act) = activity_clean {
        match act {
            "Для фокуса" => return "activity:study-background",
            "Для кода" => return "activity:work-background",
            "В дорогу" => return "activity:road-trip",
            "Тренировка" => return "activity:workout",
            "Вечерний чилл" => return "mood:relaxed",
            "Ночью" => return "activity:fall-asleep",
            _ => {}
        }
    }

    let mood_clean = mood.map(str::trim).filter(|s| !s.is_empty());
    if let Some(m) = mood_clean {
        match m {
            "Мрачное" => return "mood:dark",
            "Романтичное" => return "activity:beloved",
            "Бодрое" => return "mood:energetic",
            "Весёлое" => return "mood:happy",
            "Спокойное" => return "mood:calm",
            "Грустное" => return "mood:sad",
            _ => {}
        }
    }

    "user:onyourwave"
}

fn fallback_wave_stations(
    primary: &str,
    genre: Option<&str>,
    language: Option<&str>,
) -> Vec<&'static str> {
    let lang_low = language.unwrap_or("").trim().to_lowercase();
    let is_eng = lang_low.contains("англ")
        || lang_low.contains("иностр")
        || lang_low == "english"
        || lang_low == "en";
    let is_instrumental = lang_low.contains("без слов")
        || lang_low.contains("инструм")
        || lang_low == "instrumental";

    let mut out: Vec<&'static str> = Vec::new();
    let mut push_unique = |st: &'static str| {
        if st != primary && !out.contains(&st) {
            out.push(st);
        }
    };

    match primary {
        "micro-genre:lofi-hip-hop" => {
            push_unique("genre:lounge");
            push_unique("user:onyourwave");
        }
        "micro-genre:acoustic" => {
            push_unique("genre:folkgenre");
            push_unique("user:onyourwave");
        }
        "genre:phonkgenre" => {
            push_unique("genre:rap");
            push_unique("user:onyourwave");
        }
        "genre:bebopgenre" => {
            push_unique("genre:jazz");
            push_unique("user:onyourwave");
        }
        "micro-genre:big-beat" | "micro-genre:bitpop" | "micro-genre:synthwave" => {
            push_unique("genre:electronics");
            push_unique("user:onyourwave");
        }
        "genre:local-indie" => {
            push_unique("genre:indie");
            push_unique("user:onyourwave");
        }
        "genre:ruspop" => {
            push_unique("genre:pop");
            push_unique("user:onyourwave");
        }
        "genre:rusrap" | "genre:foreignrap" => {
            push_unique("genre:rap");
            push_unique("user:onyourwave");
        }
        "genre:rusrock" | "genre:rock" => {
            push_unique("genre:allrock");
            push_unique("user:onyourwave");
        }
        "activity:road-trip" => {
            push_unique("activity:driving");
            push_unique("user:onyourwave");
        }
        "user:onyourwave" => {
            if is_instrumental {
                push_unique("genre:lounge");
            } else if is_eng && genre.map(str::trim).filter(|s| !s.is_empty()).is_none() {
                push_unique("genre:pop");
            }
        }
        _ => {
            if let Some(g) = genre.map(str::trim).filter(|s| !s.is_empty()) {
                let neutral_genre_station = resolve_wave_station(Some(g), None);
                if neutral_genre_station != "user:onyourwave" {
                    push_unique(neutral_genre_station);
                }
            }
            push_unique("user:onyourwave");
        }
    }

    if is_instrumental && primary != "genre:lounge" && !out.contains(&"genre:lounge") {
        if let Some(pos) = out.iter().position(|&s| s == "user:onyourwave") {
            out.insert(pos, "genre:lounge");
        } else {
            out.push("genre:lounge");
        }
    }

    out
}

fn resolve_settings2_language(language: Option<&str>) -> &'static str {
    let lang_low = language.unwrap_or("").trim().to_lowercase();
    let is_rus = lang_low.contains("рус") || lang_low == "russian" || lang_low == "ru";
    let is_eng = lang_low.contains("англ")
        || lang_low.contains("иностр")
        || lang_low == "english"
        || lang_low == "en";
    let is_instrumental = lang_low.contains("без слов")
        || lang_low.contains("инструм")
        || lang_low == "instrumental";

    if is_rus {
        "russian"
    } else if is_eng {
        "not-russian"
    } else if is_instrumental {
        "without-words"
    } else {
        "any"
    }
}

fn levenshtein_chars(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    if a_chars.is_empty() {
        return b_chars.len();
    }
    if b_chars.is_empty() {
        return a_chars.len();
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];
    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_chars.len()]
}

/// Проверяет нормализованное/транслитерированное сходство имён артистов,
/// чтобы `nocorrect=false` от Яндекса не подменял неизвестного артиста случайным чужим.
fn artist_names_similar(a: &str, b: &str) -> bool {
    if names_match_ci(a, b) {
        return true;
    }
    let ka = translit_cyr_to_lat_key(&normalize_lyrics_match_key(a));
    let kb = translit_cyr_to_lat_key(&normalize_lyrics_match_key(b));
    if ka.is_empty() || kb.is_empty() {
        return false;
    }
    if ka == kb {
        return true;
    }
    let ca: String = ka.chars().filter(|c| !c.is_whitespace()).collect();
    let cb: String = kb.chars().filter(|c| !c.is_whitespace()).collect();
    if ca.is_empty() || cb.is_empty() {
        return false;
    }
    if ca == cb {
        return true;
    }
    let a_len = ca.chars().count();
    let b_len = cb.chars().count();
    let min_len = a_len.min(b_len);
    let max_len = a_len.max(b_len);
    if min_len >= 4 && min_len * 10 >= max_len * 6 && (ca.contains(&cb) || cb.contains(&ca)) {
        return true;
    }
    let a_toks: Vec<&str> = ka.split_whitespace().filter(|t| t.len() >= 2).collect();
    let b_toks: Vec<&str> = kb.split_whitespace().filter(|t| t.len() >= 2).collect();
    if !a_toks.is_empty() && !b_toks.is_empty() {
        let shared = a_toks.iter().filter(|t| b_toks.contains(t)).count();
        let min_toks = a_toks.len().min(b_toks.len());
        if (shared >= 2 && shared * 2 >= min_toks)
            || (min_toks == 1 && shared == 1 && a_toks[0].len().min(b_toks[0].len()) >= 4)
        {
            return true;
        }
    }
    if min_len >= 4 {
        let dist = levenshtein_chars(&ca, &cb);
        if dist * 3 <= max_len {
            return true;
        }
    }
    false
}

#[derive(Default)]
struct WaveSessionState {
    last_signature: Option<String>,
    radio_session_id: Option<String>,
    station_id: String,
    batch_id: Option<String>,
    last_ym_track_id: Option<String>,
    last_artist_ym_track_id: Option<String>,
    artist_batch_id: Option<String>,
    artist_station_id: Option<String>,
    seen_ids: HashSet<String>,
    seen_meta: HashSet<String>,
    disliked_ids: HashSet<String>,
    disliked_meta: HashSet<String>,
    recent_ids: VecDeque<String>,
    recent_meta: VecDeque<String>,
}

/// Минимальный интервал (в треках), через который трек в Моей волне может повториться,
/// если свежих неповторявшихся кандидатов больше нет. В обычном режиме треки не повторяются.
pub const WAVE_REPEAT_COOLDOWN: usize = 60;

impl WaveSessionState {
    fn reset_stream(&mut self) {
        self.last_signature = None;
        self.radio_session_id = None;
        self.station_id = "user:onyourwave".to_string();
        self.batch_id = None;
        self.last_ym_track_id = None;
        self.last_artist_ym_track_id = None;
        self.artist_batch_id = None;
        self.artist_station_id = None;
        // ВАЖНО: НЕ очищаем `seen_ids` / `seen_meta` и `disliked_ids` / `disliked_meta`!
        // Иначе при смене фильтра или перезапуске Моей волны сразу начинают повторяться те же треки.
    }

    fn record_seen(&mut self, id: &str, meta_key: &str) {
        if !id.is_empty() {
            if !self.seen_ids.insert(id.to_string()) {
                // Трек уже был в истории — переносим в конец очереди, чтобы обнулить 60-трековый кулдаун
                self.recent_ids.retain(|x| x != id);
            }
            self.recent_ids.push_back(id.to_string());
            while self.recent_ids.len() > 2500 {
                if let Some(old) = self.recent_ids.pop_front() {
                    self.seen_ids.remove(&old);
                }
            }
        }
        if !meta_key.is_empty() {
            if !self.seen_meta.insert(meta_key.to_string()) {
                self.recent_meta.retain(|x| x != meta_key);
            }
            self.recent_meta.push_back(meta_key.to_string());
            while self.recent_meta.len() > 2500 {
                if let Some(old) = self.recent_meta.pop_front() {
                    self.seen_meta.remove(&old);
                }
            }
        }
    }

    fn is_in_recent_cooldown(&self, id: &str, norm_id: &str, meta_key: &str, cooldown: usize) -> bool {
        if !id.is_empty() {
            if self.recent_ids.iter().rev().take(cooldown).any(|r| {
                r == id || (!norm_id.is_empty() && (r == norm_id || r.trim_start_matches("ym-") == norm_id))
            }) {
                return true;
            }
        }
        if !meta_key.is_empty() {
            if self.recent_meta.iter().rev().take(cooldown).any(|r| r == meta_key) {
                return true;
            }
        }
        false
    }
}

#[derive(Clone)]
struct CachedYandexAccount {
    token: String,
    display_name: String,
    uid: String,
    cached_at: Instant,
}

const YANDEX_ACCOUNT_CACHE_TTL: Duration = Duration::from_secs(600);

static YANDEX_ACCOUNT_CACHE: OnceLock<Mutex<Option<CachedYandexAccount>>> = OnceLock::new();
static ARTIST_PROFILE_CACHE: OnceLock<Mutex<HashMap<String, (ArtistProfile, Instant)>>> =
    OnceLock::new();
static WAVE_SESSION_STATE: OnceLock<Mutex<WaveSessionState>> = OnceLock::new();

fn wave_session_slot() -> &'static Mutex<WaveSessionState> {
    WAVE_SESSION_STATE.get_or_init(|| Mutex::new(WaveSessionState::default()))
}

fn translit_cyr_to_lat_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            'а' => out.push('a'),
            'б' => out.push('b'),
            'в' => out.push('v'),
            'г' => out.push('g'),
            'д' => out.push('d'),
            'е' | 'ё' => out.push('e'),
            'ж' => out.push_str("zh"),
            'з' => out.push('z'),
            'и' | 'й' => out.push('i'),
            'к' => out.push('k'),
            'л' => out.push('l'),
            'м' => out.push('m'),
            'н' => out.push('n'),
            'о' => out.push('o'),
            'п' => out.push('p'),
            'р' => out.push('r'),
            'с' => out.push('s'),
            'т' => out.push('t'),
            'у' => out.push('u'),
            'ф' => out.push('f'),
            'х' => out.push_str("kh"),
            'ц' => out.push_str("ts"),
            'ч' => out.push_str("ch"),
            'ш' => out.push_str("sh"),
            'щ' => out.push_str("shch"),
            'ъ' | 'ь' => {}
            'ы' => out.push('y'),
            'э' => out.push('e'),
            'ю' => out.push_str("yu"),
            'я' => out.push_str("ya"),
            other => out.push(other),
        }
    }
    out
}

/// Единый канонический ключ трека `title|primary_artist` (с транслитерацией Kasta ↔ Каста) для
/// кросс-платформенной защиты от повторов и дизлайков между ЯМ, Spotify и SoundCloud.
pub fn canonical_wave_meta_key(artist: &str, title: &str) -> String {
    let primary = extract_primary_artist(artist);
    let artist_norm = normalize_lyrics_match_key(if primary.is_empty() { artist } else { primary });
    let artist_key = translit_cyr_to_lat_key(&artist_norm);
    let clean_t = clean_title_for_search(title);
    let title_norm = normalize_lyrics_match_key(if clean_t.is_empty() { title } else { &clean_t });
    let title_key = translit_cyr_to_lat_key(&title_norm);
    if artist_key.is_empty() || title_key.is_empty() {
        String::new()
    } else {
        format!("{}|{}", title_key, artist_key)
    }
}

/// Загружает сохранённые дизлайки и историю показанных треков волны из SQLite при старте приложения.
/// `seen_ids` и `seen_meta` передаются в хронологическом порядке (от старых к новым).
pub fn hydrate_wave_memory(
    disliked_ids: HashSet<String>,
    disliked_meta: HashSet<String>,
    seen_ids: Vec<String>,
    seen_meta: Vec<String>,
) {
    if let Ok(mut g) = wave_session_slot().lock() {
        g.disliked_ids.extend(disliked_ids);
        g.disliked_meta.extend(disliked_meta);
        for id in seen_ids {
            if !id.is_empty() {
                if !g.seen_ids.insert(id.clone()) {
                    g.recent_ids.retain(|x| x != &id);
                }
                g.recent_ids.push_back(id);
            }
        }
        for mk in seen_meta {
            if !mk.is_empty() {
                if !g.seen_meta.insert(mk.clone()) {
                    g.recent_meta.retain(|x| x != &mk);
                }
                g.recent_meta.push_back(mk);
            }
        }
    }
}

pub fn clear_wave_memory_all() {
    if let Ok(mut g) = wave_session_slot().lock() {
        *g = WaveSessionState::default();
    }
}

pub fn mark_wave_track_disliked_full(track_id: &str, artist: &str, title: &str) {
    let trimmed = track_id.trim();
    let meta = canonical_wave_meta_key(artist, title);
    if let Ok(mut g) = wave_session_slot().lock() {
        if !trimmed.is_empty() {
            let norm = trimmed
                .trim_start_matches("ym-")
                .trim_start_matches("ym://")
                .to_string();
            g.disliked_ids.insert(trimmed.to_string());
            if !norm.is_empty() {
                g.disliked_ids.insert(norm);
            }
        }
        if !meta.is_empty() {
            g.disliked_meta.insert(meta);
        }
    }
}

pub fn record_external_wave_seen(tracks: &[TrackItem]) {
    if let Ok(mut g) = wave_session_slot().lock() {
        for t in tracks {
            let mk = canonical_wave_meta_key(&t.artist, &t.title);
            g.record_seen(&t.id, &mk);
        }
    }
}

pub fn is_wave_track_disliked(track_id: &str, artist: &str, title: &str) -> bool {
    let Ok(g) = wave_session_slot().lock() else {
        return false;
    };
    let trimmed = track_id.trim();
    if !trimmed.is_empty() {
        let norm = trimmed
            .trim_start_matches("ym-")
            .trim_start_matches("ym://");
        if g.disliked_ids.contains(trimmed) || (!norm.is_empty() && g.disliked_ids.contains(norm)) {
            return true;
        }
    }
    let mk = canonical_wave_meta_key(artist, title);
    !mk.is_empty() && g.disliked_meta.contains(&mk)
}

pub fn is_wave_track_seen(track_id: &str, artist: &str, title: &str) -> bool {
    let Ok(g) = wave_session_slot().lock() else {
        return false;
    };
    let trimmed = track_id.trim();
    if !trimmed.is_empty() {
        let norm = trimmed
            .trim_start_matches("ym-")
            .trim_start_matches("ym://");
        if g.seen_ids.contains(trimmed) || (!norm.is_empty() && g.seen_ids.contains(norm)) {
            return true;
        }
    }
    let mk = canonical_wave_meta_key(artist, title);
    !mk.is_empty() && g.seen_meta.contains(&mk)
}

/// Проверяет, встречался ли трек в последних `WAVE_REPEAT_COOLDOWN` (60) треках волны.
/// Используется при мягком фоллбэке, чтобы треки могли повторяться только спустя >= 60 треков.
pub fn is_wave_track_in_cooldown(track_id: &str, artist: &str, title: &str) -> bool {
    let Ok(g) = wave_session_slot().lock() else {
        return false;
    };
    let trimmed = track_id.trim();
    let norm = trimmed
        .trim_start_matches("ym-")
        .trim_start_matches("ym://");
    let mk = canonical_wave_meta_key(artist, title);
    g.is_in_recent_cooldown(trimmed, norm, &mk, WAVE_REPEAT_COOLDOWN)
}

#[allow(dead_code)]
pub fn unmark_wave_track_disliked(track_id: &str, artist: &str, title: &str) {
    let trimmed = track_id.trim();
    let meta = canonical_wave_meta_key(artist, title);
    if let Ok(mut g) = wave_session_slot().lock() {
        if !trimmed.is_empty() {
            let norm = trimmed
                .trim_start_matches("ym-")
                .trim_start_matches("ym://");
            g.disliked_ids.remove(trimmed);
            if !norm.is_empty() {
                g.disliked_ids.remove(norm);
                g.disliked_ids.remove(&format!("ym-{}", norm));
            }
        }
        if !meta.is_empty() {
            g.disliked_meta.remove(&meta);
        }
    }
}

/// Отправляет постоянный дизлайк трека в аккаунт Яндекс Музыки (`users/{uid}/dislikes/tracks/add-multiple`),
/// чтобы сама нейросеть ЯМ перестала рекомендовать этот трек.
pub fn send_yandex_account_dislike(token: &str, track_id: &str) -> Result<(), String> {
    let Some(clean_tid) = is_valid_yandex_track_id(track_id) else {
        return Ok(());
    };
    let pure_id = clean_tid.split(':').next().unwrap_or(&clean_tid);
    let client = ym_client(token)?;
    let uid = get_yandex_account_uid(token)?;
    let url = format!("{}/users/{}/dislikes/tracks/add-multiple", YM_API, uid);
    let _ = client
        .post(&url)
        .form(&[("track-ids", pure_id)])
        .send();
    let _ = send_yandex_wave_feedback(token, None, "dislike", Some(&clean_tid), None, None);
    Ok(())
}

pub fn mark_wave_track_disliked(track_id: &str) {
    let trimmed = track_id.trim();
    if trimmed.is_empty() {
        return;
    }
    let norm = trimmed
        .trim_start_matches("ym-")
        .trim_start_matches("ym://")
        .split(':')
        .next()
        .unwrap_or("");
    if let Ok(mut g) = wave_session_slot().lock() {
        // Не стираем всю историю дизлайков при превышении лимита:
        // удаляем только излишек, если кэш вырос выше 4000 записей
        if g.disliked_ids.len() > 4000 {
            let to_remove: Vec<String> = g.disliked_ids.iter().take(500).cloned().collect();
            for key in to_remove {
                g.disliked_ids.remove(&key);
            }
        }
        g.disliked_ids.insert(trimmed.to_string());
        if !norm.is_empty() {
            g.disliked_ids.insert(norm.to_string());
            g.disliked_ids.insert(format!("ym-{}", norm));
        }
    }
}

pub fn clear_yandex_caches() {
    if let Some(c) = YANDEX_ACCOUNT_CACHE.get() {
        if let Ok(mut g) = c.lock() {
            *g = None;
        }
    }
    if let Some(c) = ARTIST_PROFILE_CACHE.get() {
        if let Ok(mut g) = c.lock() {
            g.clear();
        }
    }
    if let Some(c) = STREAM_URL_CACHE.get() {
        if let Ok(mut g) = c.lock() {
            g.clear();
        }
    }
    if let Some(c) = WAVE_SESSION_STATE.get() {
        if let Ok(mut g) = c.lock() {
            *g = WaveSessionState::default();
        }
    }
}

fn fetch_or_get_yandex_account(token: &str) -> Result<CachedYandexAccount, String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err("Токен Яндекс Музыки не задан. Войдите в аккаунт Яндекс ID.".to_string());
    }
    let cache = YANDEX_ACCOUNT_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        if let Some(acc) = guard.as_ref() {
            if acc.token == trimmed && acc.cached_at.elapsed() < YANDEX_ACCOUNT_CACHE_TTL {
                return Ok(acc.clone());
            }
        }
    }

    let client = ym_client(trimmed)?;
    let url = format!("{}/account/status", YM_API);
    let resp = send_json(client.get(&url))?;

    let display_name = resp
        .pointer("/result/account/displayName")
        .or_else(|| resp.pointer("/result/account/login"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("Невалидный токен Яндекс Музыки")?
        .to_string();

    let uid = if let Some(u) = resp.pointer("/result/account/uid").and_then(|v| v.as_u64()) {
        u.to_string()
    } else if let Some(u_str) = resp
        .pointer("/result/account/uid")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        u_str.to_string()
    } else if let Some(login) = resp
        .pointer("/result/account/login")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        login.to_string()
    } else {
        return Err("Не удалось определить UID аккаунта Яндекс".to_string());
    };

    let acc = CachedYandexAccount {
        token: trimmed.to_string(),
        display_name,
        uid,
        cached_at: Instant::now(),
    };
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(acc.clone());
    }
    Ok(acc)
}

pub fn get_yandex_account_name(token: &str) -> Result<String, String> {
    Ok(fetch_or_get_yandex_account(token)?.display_name)
}

pub fn get_yandex_account_uid(token: &str) -> Result<String, String> {
    Ok(fetch_or_get_yandex_account(token)?.uid)
}

pub fn search_yandex(token: &str, query: &str) -> Result<Vec<TrackItem>, String> {
    if query.trim().is_empty() {
        return Ok(Vec::new());
    }
    let client = ym_client(token)?;
    let url = format!("{}/search", YM_API);
    let resp = send_json(client.get(&url).query(&[
        ("text", query),
        ("type", "track"),
        ("page", "0"),
        ("page-size", "50"),
        ("nocorrect", "false"),
    ]))?;

    let tracks = resp
        .pointer("/result/tracks/results")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(parse_ym_track).collect())
        .unwrap_or_default();

    Ok(tracks)
}

pub fn resolve_yandex_tracks(token: &str, track_ids: &[String]) -> Result<Vec<TrackItem>, String> {
    let clean_ids: Vec<String> = track_ids
        .iter()
        .map(|id| id.trim_start_matches("ym-").trim_start_matches("ym://").trim().to_string())
        .filter(|id| !id.is_empty())
        .collect();

    if clean_ids.is_empty() {
        return Ok(Vec::new());
    }

    let client = ym_client(token)?;
    let url = format!("{}/tracks", YM_API);
    let joined = clean_ids.join(",");
    let resp = send_json(client.post(&url).form(&[("track-ids", joined.as_str())]))?;

    let tracks = resp
        .get("result")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(parse_ym_track).collect())
        .unwrap_or_default();

    Ok(tracks)
}

pub fn search_yandex_artists_only(
    token: &str,
    query: &str,
) -> Result<Vec<SearchArtistItem>, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    let client = ym_client(token)?;
    let url = format!("{}/search", YM_API);
    let resp = send_json(client.get(&url).query(&[
        ("text", trimmed),
        ("type", "artist"),
        ("page", "0"),
        ("nocorrect", "false"),
    ]))?;

    let artists = resp
        .pointer("/result/artists/results")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let id = extract_json_id_str(a.get("id")?)?;
                    let name = a.get("name")?.as_str()?.to_string();
                    let cover_url = parse_ym_cover(a, "200x200");
                    let tracks_count = a
                        .pointer("/counts/tracks")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    Some(SearchArtistItem {
                        id,
                        name,
                        cover_url,
                        tracks_count,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(artists)
}

pub fn search_yandex_all(token: &str, query: &str) -> Result<YandexSearchResult, String> {
    if query.trim().is_empty() {
        return Ok(YandexSearchResult {
            artists: Vec::new(),
            tracks: Vec::new(),
        });
    }
    let client = ym_client(token)?;
    let url = format!("{}/search", YM_API);

    let (all_res, tracks_res) = std::thread::scope(|s| {
        let h_all = s.spawn(|| -> Result<Value, String> {
            send_json(client.get(&url).query(&[
                ("text", query),
                ("type", "all"),
                ("page", "0"),
                ("nocorrect", "false"),
            ]))
        });
        let h_tracks = s.spawn(|| -> Vec<TrackItem> {
            client
                .get(&url)
                .query(&[
                    ("text", query),
                    ("type", "track"),
                    ("page", "0"),
                    ("page-size", "50"),
                    ("nocorrect", "false"),
                ])
                .send()
                .ok()
                .and_then(|r| r.json::<Value>().ok())
                .and_then(|val| {
                    val.pointer("/result/tracks/results")
                        .and_then(|v| v.as_array())
                        .map(|arr| arr.iter().filter_map(parse_ym_track).collect())
                })
                .unwrap_or_default()
        });

        let a = h_all.join().unwrap_or_else(|_| Err("Ошибка потока поиска".to_string()));
        let t = h_tracks.join().unwrap_or_default();
        (a, t)
    });

    let resp = all_res?;

    let artists = resp
        .pointer("/result/artists/results")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| {
                    let id = extract_json_id_str(a.get("id")?)?;
                    let name = a.get("name")?.as_str()?.to_string();
                    let cover_url = parse_ym_cover(a, "200x200");
                    let tracks_count = a
                        .pointer("/counts/tracks")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                    Some(SearchArtistItem {
                        id,
                        name,
                        cover_url,
                        tracks_count,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut tracks: Vec<TrackItem> = resp
        .pointer("/result/tracks/results")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(parse_ym_track).collect())
        .unwrap_or_default();

    for t in tracks_res {
        if !tracks.iter().any(|x| x.id == t.id) {
            tracks.push(t);
        }
    }

    Ok(YandexSearchResult { artists, tracks })
}

fn find_matching_artist_in_results<'a>(artists_arr: &'a [Value], target_name: &str) -> Option<&'a Value> {
    let target_norm = normalize_artist_key(target_name);
    if target_norm.is_empty() {
        return None;
    }
    // 1. Точное регистронезависимое совпадение (включая кириллицу и ё/е)
    if let Some(exact) = artists_arr.iter().find(|a| {
        a.get("name")
            .and_then(|n| n.as_str())
            .map(|n| normalize_artist_key(n) == target_norm)
            .unwrap_or(false)
    }) {
        return Some(exact);
    }
    // 2. Без пробелов/пунктуации (например "Kizaru" == "KIZ ARU", но НЕ "FACE" == "The Face" или "FaceOFF")
    let compact_target: String = target_norm.chars().filter(|c| c.is_alphanumeric()).collect();
    if compact_target.chars().count() >= 4 {
        if let Some(exact_compact) = artists_arr.iter().find(|a| {
            a.get("name")
                .and_then(|n| n.as_str())
                .map(|n| {
                    let c: String = normalize_artist_key(n)
                        .chars()
                        .filter(|ch| ch.is_alphanumeric())
                        .collect();
                    c == compact_target
                })
                .unwrap_or(false)
        }) {
            return Some(exact_compact);
        }
    }
    None
}

fn get_album_tracks_for_artist(
    token: &str,
    album_id: &str,
    target_artist_id: &str,
    target_norm_name: &str,
) -> Result<Vec<TrackItem>, String> {
    let client = ym_client(token)?;
    let safe_album_id = validate_ym_id(album_id)?;
    let url = format!("{}/albums/{}/with-tracks", YM_API, safe_album_id);
    let resp = send_json(client.get(&url))?;

    let mut tracks = Vec::new();
    if let Some(volumes) = resp.pointer("/result/volumes").and_then(|v| v.as_array()) {
        for vol in volumes {
            if let Some(t_arr) = vol.as_array() {
                for t in t_arr {
                    if raw_track_belongs_to_artist(t, target_artist_id, target_norm_name) {
                        if let Some(parsed) = parse_ym_track(t) {
                            tracks.push(parsed);
                        }
                    }
                }
            }
        }
    }
    Ok(tracks)
}

/// Полная карточка артиста: инфо, популярные треки, все собственные треки, прямые альбомы/синглы, похожие артисты
pub fn get_artist_profile(
    token: &str,
    artist_name: &str,
    known_artist_id: Option<&str>,
) -> Result<ArtistProfile, String> {
    let full_trimmed = artist_name.trim();
    let first_part = full_trimmed.split(',').next().unwrap_or(full_trimmed).trim();
    if full_trimmed.is_empty() && first_part.is_empty() {
        return Err("Имя артиста не указано".to_string());
    }

    let profile_cache = ARTIST_PROFILE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let lookup_cache_key = if let Some(kid) = known_artist_id.filter(|s| !s.trim().is_empty()) {
        format!("id:{}", kid.trim())
    } else {
        format!("name:{}", normalize_artist_key(full_trimmed))
    };

    if let Ok(guard) = profile_cache.lock() {
        if let Some((cached, at)) = guard.get(&lookup_cache_key) {
            if at.elapsed() < Duration::from_secs(300) {
                return Ok(cached.clone());
            }
        }
    }

    let client = ym_client(token)?;

    let (artist_id, matched_artist_fallback): (String, Option<Value>) =
        if let Some(kid) = known_artist_id.filter(|s| !s.trim().is_empty()) {
            (kid.trim().to_string(), None)
        } else {
            let search_url = format!("{}/search", YM_API);
            // Сначала ищем по полному имени (корректно обрабатывает сценические имена с запятой вроде "Tyler, The Creator")
            let query_candidates: Vec<&str> = if full_trimmed.contains(',') && first_part != full_trimmed && !first_part.is_empty() {
                vec![full_trimmed, first_part]
            } else {
                vec![if !full_trimmed.is_empty() { full_trimmed } else { first_part }]
            };

            let mut found_pair: Option<(String, Value)> = None;
            for cand_q in query_candidates {
                if let Ok(search_resp) = send_json(client.get(&search_url).query(&[
                    ("text", cand_q),
                    ("type", "artist"),
                    ("page", "0"),
                    ("nocorrect", "false"),
                ])) {
                    if let Some(artists_arr) = search_resp
                        .pointer("/result/artists/results")
                        .and_then(|v| v.as_array())
                    {
                        if let Some(matched) = find_matching_artist_in_results(artists_arr, cand_q) {
                            if let Some(aid) = matched.get("id").and_then(extract_json_id_str) {
                                found_pair = Some((aid, matched.clone()));
                                break;
                            }
                        }
                    }
                }
            }

            let (aid, matched_artist) = found_pair.ok_or("Артист не найден в Яндекс Музыке")?;
            (aid, Some(matched_artist))
        };

    let safe_artist_id = validate_ym_id(&artist_id)?;
    if let Ok(guard) = profile_cache.lock() {
        if let Some((cached, at)) = guard.get(&format!("id:{}", safe_artist_id)) {
            if at.elapsed() < Duration::from_secs(300) {
                return Ok(cached.clone());
            }
        }
    }

    // Загружаем brief-info, треки и прямые альбомы артиста ПАРАЛЛЕЛЬНО
    let brief_url = format!("{}/artists/{}/brief-info", YM_API, safe_artist_id);
    let all_tracks_url = format!("{}/artists/{}/tracks", YM_API, safe_artist_id);
    let direct_albums_url = format!("{}/artists/{}/direct-albums", YM_API, safe_artist_id);

    let (brief_res, raw_tracks_val, raw_albums_val) = std::thread::scope(|s| {
        let brief_handle = s.spawn(|| -> Result<Value, String> { send_json(client.get(&brief_url)) });
        let tracks_handle = s.spawn(|| -> Option<Value> {
            client
                .get(&all_tracks_url)
                .query(&[("page", "0"), ("page-size", "200")])
                .send()
                .ok()
                .and_then(|r| r.error_for_status().ok())
                .and_then(|r| r.json::<Value>().ok())
        });
        let albums_handle = s.spawn(|| -> Option<Value> {
            client
                .get(&direct_albums_url)
                .query(&[("page", "0"), ("page-size", "100"), ("sort-by", "year")])
                .send()
                .ok()
                .and_then(|r| r.error_for_status().ok())
                .and_then(|r| r.json::<Value>().ok())
        });

        let b = brief_handle.join().unwrap_or_else(|_| Err("Ошибка потока brief-info".to_string()));
        let t = tracks_handle.join().unwrap_or(None);
        let da = albums_handle.join().unwrap_or(None);
        (b, t, da)
    });

    let brief_resp = brief_res?;

    let fallback_val = matched_artist_fallback.unwrap_or(Value::Null);
    let artist_obj = brief_resp.pointer("/result/artist").unwrap_or(&fallback_val);
    let name = artist_obj
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or(first_part)
        .to_string();
    let norm_artist_name = normalize_artist_key(&name);
    let cover_url = parse_ym_cover(artist_obj, "600x600");

    let genres: Vec<String> = artist_obj
        .get("genres")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|g| g.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();

    let tracks_count = artist_obj
        .pointer("/counts/tracks")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let albums_count = artist_obj
        .pointer("/counts/directAlbums")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let likes_count = artist_obj
        .get("likesCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let monthly_listeners = brief_resp
        .pointer("/result/stats/lastMonthListeners")
        .or_else(|| artist_obj.pointer("/stats/lastMonthListeners"))
        .or_else(|| brief_resp.pointer("/result/artist/stats/lastMonthListeners"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    // Фильтруем популярные треки строго по участию самого артиста (по ID или нормализованному имени)
    let popular_tracks: Vec<TrackItem> = brief_resp
        .pointer("/result/popularTracks")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|t| raw_track_belongs_to_artist(t, &safe_artist_id, &norm_artist_name))
                .filter_map(parse_ym_track)
                .collect()
        })
        .unwrap_or_default();

    // Фильтруем общий список треков строго по участию самого артиста
    let tracks_res: Vec<TrackItem> = raw_tracks_val
        .as_ref()
        .and_then(|val| val.pointer("/result/tracks"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|t| raw_track_belongs_to_artist(t, &safe_artist_id, &norm_artist_name))
                .filter_map(parse_ym_track)
                .collect()
        })
        .unwrap_or_default();

    // В дискографию берём ТОЛЬКО собственные релизы артиста (без alsoAlbums / чужих сборников)
    let mut albums: Vec<ArtistAlbum> = Vec::new();
    if let Some(da_arr) = raw_albums_val
        .as_ref()
        .and_then(|val| val.pointer("/result/albums"))
        .and_then(|v| v.as_array())
    {
        for a in da_arr {
            if raw_album_belongs_to_artist(a, &safe_artist_id, &norm_artist_name) {
                if let Some(parsed) = parse_ym_album(a) {
                    if !albums.iter().any(|x| x.id == parsed.id) {
                        albums.push(parsed);
                    }
                }
            }
        }
    }
    if let Some(direct) = brief_resp.pointer("/result/albums").and_then(|v| v.as_array()) {
        for a in direct {
            if raw_album_belongs_to_artist(a, &safe_artist_id, &norm_artist_name) {
                if let Some(parsed) = parse_ym_album(a) {
                    if !albums.iter().any(|x| x.id == parsed.id) {
                        albums.push(parsed);
                    }
                }
            }
        }
    }
    albums.sort_by(|a, b| {
        b.year
            .unwrap_or(0)
            .cmp(&a.year.unwrap_or(0))
            .then_with(|| {
                b.release_date
                    .as_deref()
                    .unwrap_or("")
                    .cmp(a.release_date.as_deref().unwrap_or(""))
            })
    });

    // Догружаем треки только для самых свежих собственных релизов текущего года (не более 2),
    // строго отсеивая сольные треки других артистов на совместных альбомах
    let cur_year = current_utc_year();
    let newest_album_ids: Vec<String> = albums
        .iter()
        .filter(|a| a.year.unwrap_or(0) >= cur_year)
        .take(2)
        .map(|a| a.id.clone())
        .collect();
    let newest_release_tracks: Vec<TrackItem> = if !newest_album_ids.is_empty() {
        std::thread::scope(|s| {
            let aid_ref = safe_artist_id.as_str();
            let aname_ref = norm_artist_name.as_str();
            let handles: Vec<_> = newest_album_ids
                .iter()
                .map(|alb_id| {
                    s.spawn(move || {
                        get_album_tracks_for_artist(token, alb_id, aid_ref, aname_ref)
                            .unwrap_or_default()
                    })
                })
                .collect();
            let mut collected = Vec::new();
            for h in handles {
                if let Ok(list) = h.join() {
                    for t in list {
                        if !collected.iter().any(|x: &TrackItem| x.id == t.id) {
                            collected.push(t);
                        }
                    }
                }
            }
            collected
        })
    } else {
        Vec::new()
    };

    let similar_artists: Vec<SimilarArtist> = brief_resp
        .pointer("/result/similarArtists")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .take(12)
                .filter_map(|sa| {
                    let sid = extract_json_id_str(sa.get("id")?)?;
                    let sname = sa.get("name")?.as_str()?.to_string();
                    let scover = parse_ym_cover(sa, "200x200");
                    Some(SimilarArtist {
                        id: sid,
                        name: sname,
                        cover_url: scover,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut all_tracks: Vec<TrackItem> = Vec::new();
    for t in newest_release_tracks {
        if !all_tracks.iter().any(|x| x.id == t.id) {
            all_tracks.push(t);
        }
    }
    for t in tracks_res {
        if !all_tracks.iter().any(|x| x.id == t.id) {
            all_tracks.push(t);
        }
    }
    if all_tracks.is_empty() {
        all_tracks = popular_tracks.clone();
    }

    let final_tracks_count = if tracks_count > 0 {
        tracks_count
    } else {
        all_tracks.len() as u64
    };

    let built = ArtistProfile {
        id: safe_artist_id.clone(),
        name: name.clone(),
        cover_url,
        genres,
        tracks_count: final_tracks_count,
        albums_count: if albums_count > 0 {
            albums_count
        } else {
            albums.len() as u64
        },
        likes_count,
        monthly_listeners,
        popular_tracks,
        all_tracks,
        albums,
        similar_artists,
        listening_sec: 0,
        platform_catalogs: ArtistPlatformCatalogs::default(),
    };

    if let Ok(mut guard) = profile_cache.lock() {
        if guard.len() >= 32 {
            guard.retain(|_, (_, ts)| ts.elapsed() < Duration::from_secs(300));
            if guard.len() >= 32 {
                guard.clear();
            }
        }
        let now = Instant::now();
        guard.insert(format!("id:{}", safe_artist_id), (built.clone(), now));
        guard.insert(format!("name:{}", norm_artist_name), (built.clone(), now));
    }

    Ok(built)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumDetails {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub artist_id: Option<String>,
    pub year: Option<u64>,
    pub release_date: Option<String>,
    pub album_type: String,
    pub cover_url: Option<String>,
    pub source: String,
    pub tracks: Vec<TrackItem>,
}

/// Загрузка полной карточки и всех треков альбома из Яндекс Музыки по названию/артисту или ID
pub fn fetch_yandex_album_details_by_name(
    token: &str,
    album_name: &str,
    artist_hint: Option<&str>,
    known_album_id: Option<&str>,
) -> Result<AlbumDetails, String> {
    if token.trim().is_empty() {
        return Err("Яндекс ID не подключён".to_string());
    }
    let client = ym_client(token)?;
    let target_name = album_name.trim();
    let artist_str = artist_hint
        .map(str::trim)
        .map(|a| a.split(',').next().unwrap_or(a).trim())
        .filter(|s| !s.is_empty());

    let resolved_id: String = if let Some(kid) = known_album_id
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
    {
        kid.to_string()
    } else {
        let search_url = format!("{}/search", YM_API);
        let q = match artist_str {
            Some(a) => format!("{} {}", a, target_name),
            None => target_name.to_string(),
        };
        let resp = send_json(client.get(&search_url).query(&[
            ("text", q.as_str()),
            ("type", "album"),
            ("page", "0"),
            ("nocorrect", "false"),
        ]))?;
        let arr = resp
            .pointer("/result/albums/results")
            .and_then(|v| v.as_array())
            .ok_or_else(|| "Альбом не найден в Яндекс Музыке".to_string())?;
        let norm_target = normalize_artist_key(target_name);
        let norm_artist = artist_str.map(normalize_artist_key).unwrap_or_default();

        let best = arr
            .iter()
            .filter_map(|al| {
                let id = extract_json_id_str(al.get("id")?)?;
                let title = al.get("title").and_then(|v| v.as_str()).unwrap_or("");
                let nt = normalize_artist_key(title);
                if nt.is_empty() {
                    return None;
                }
                let mut score: i64 = 0;
                if nt == norm_target {
                    score += 100;
                } else if nt.contains(&norm_target) || norm_target.contains(&nt) {
                    score += 55;
                } else {
                    return None;
                }
                if !norm_artist.is_empty() {
                    let art_ok = al
                        .get("artists")
                        .and_then(|v| v.as_array())
                        .map(|aarr| {
                            aarr.iter().any(|a| {
                                a.get("name")
                                    .and_then(|v| v.as_str())
                                    .map(|n| {
                                        let na = normalize_artist_key(n);
                                        na == norm_artist || na.contains(&norm_artist) || norm_artist.contains(&na)
                                    })
                                    .unwrap_or(false)
                            })
                        })
                        .unwrap_or(false);
                    if art_ok {
                        score += 80;
                    } else {
                        score -= 40;
                    }
                }
                let tc = al.get("trackCount").and_then(|v| v.as_u64()).unwrap_or(0) as i64;
                score += tc.min(30);
                Some((score, id))
            })
            .max_by_key(|(sc, _)| *sc)
            .map(|(_, id)| id)
            .ok_or_else(|| "Альбом не найден в Яндекс Музыке".to_string())?;
        best
    };

    let safe_id = validate_ym_id(&resolved_id)?;
    let url = format!("{}/albums/{}/with-tracks", YM_API, safe_id);
    let resp = send_json(client.get(&url))?;
    let res = resp.get("result").ok_or("Пустой ответ альбома ЯМ")?;

    let title = res
        .get("title")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(target_name)
        .to_string();
    let cover_url = parse_ym_cover(res, "600x600");
    let year = res.get("year").and_then(|v| v.as_u64());
    let release_date = res
        .get("releaseDate")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let raw_type = res
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("album");
    let album_type = match raw_type {
        "single" => "Сингл",
        "podcast" => "Подкаст",
        "compilation" => "Сборник",
        _ => "Альбом",
    }
    .to_string();

    let (artist, artist_id) = res
        .get("artists")
        .and_then(|v| v.as_array())
        .map(|aarr| {
            let names: Vec<String> = aarr
                .iter()
                .filter_map(|a| a.get("name").and_then(|v| v.as_str()).map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect();
            let first_id = aarr.first().and_then(|a| a.get("id")).and_then(extract_json_id_str);
            (
                if names.is_empty() {
                    artist_str.unwrap_or("Неизвестный исполнитель").to_string()
                } else {
                    names.join(", ")
                },
                first_id,
            )
        })
        .unwrap_or_else(|| (artist_str.unwrap_or("Неизвестный исполнитель").to_string(), None));

    let mut tracks = Vec::new();
    if let Some(volumes) = res.get("volumes").and_then(|v| v.as_array()) {
        for vol in volumes {
            if let Some(t_arr) = vol.as_array() {
                for t in t_arr {
                    if let Some(parsed) = parse_ym_track(t) {
                        tracks.push(parsed);
                    }
                }
            }
        }
    }

    Ok(AlbumDetails {
        id: safe_id.to_string(),
        title,
        artist,
        artist_id,
        year,
        release_date,
        album_type,
        cover_url,
        source: "yandex".to_string(),
        tracks,
    })
}

/// Загрузка треков конкретного альбома/сингла артиста
pub fn get_album_tracks(token: &str, album_id: &str) -> Result<Vec<TrackItem>, String> {
    let client = ym_client(token)?;
    let safe_album_id = validate_ym_id(album_id)?;
    let url = format!("{}/albums/{}/with-tracks", YM_API, safe_album_id);
    let resp = send_json(client.get(&url))?;

    let mut tracks = Vec::new();
    if let Some(volumes) = resp.pointer("/result/volumes").and_then(|v| v.as_array()) {
        for vol in volumes {
            if let Some(t_arr) = vol.as_array() {
                for t in t_arr {
                    if let Some(parsed) = parse_ym_track(t) {
                        tracks.push(parsed);
                    }
                }
            }
        }
    }
    Ok(tracks)
}

fn ym_raw_is_russian_genre(raw: &Value) -> bool {
    if let Some(isrc) = raw.get("isrc").and_then(|v| v.as_str()) {
        if crate::importer::isrc_is_cis_country(isrc) {
            return true;
        }
    }
    if let Some(g) = raw.pointer("/albums/0/genre").and_then(|v| v.as_str()) {
        let gl = g.trim().to_lowercase();
        if gl.starts_with("rus")
            || matches!(
                gl.as_str(),
                "local-indie" | "soviet" | "shanson" | "chanson" | "estrada" | "bard"
            )
        {
            return true;
        }
    }
    if let Some(labels) = raw.pointer("/albums/0/labels").and_then(|v| v.as_array()) {
        for lbl in labels {
            let name = lbl
                .get("name")
                .and_then(|v| v.as_str())
                .or_else(|| lbl.as_str())
                .unwrap_or("");
            if has_cyrillic(name) {
                return true;
            }
            let low = name.to_lowercase();
            if [
                "gazgolder",
                "rhymes",
                "vk music",
                "hajime",
                "black star",
                "zvonko",
                "dnk music",
                "effective records",
                "legacy music",
                "cplus",
                "rndm crew",
                "melon music",
                "viperr",
                "dead dynasty",
                "booking machine",
                "musica36",
                "kaufman",
                "s&p digital",
                "russia",
                "mts label",
                "yandex",
            ]
            .iter()
            .any(|k| low.contains(k))
            {
                return true;
            }
        }
    }
    false
}

fn ym_raw_fails_english(raw: &Value) -> bool {
    if ym_raw_is_russian_genre(raw) {
        return true;
    }
    if let Some(isrc) = raw.get("isrc").and_then(|v| v.as_str()) {
        if crate::importer::isrc_is_non_english_country(isrc) {
            return true;
        }
    }
    if let Some(alb_title) = raw.pointer("/albums/0/title").and_then(|v| v.as_str()) {
        if has_cyrillic(alb_title) {
            return true;
        }
    }
    false
}

fn has_word_bounded_instrumental_beat_marker(low_title: &str) -> bool {
    if low_title.contains("(beat)") || low_title.contains("[beat]") {
        return true;
    }
    let words: Vec<&str> = low_title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if words.iter().any(|&w| w == "beats") {
        return true;
    }
    words
        .windows(2)
        .any(|pair| pair[0] == "type" && pair[1] == "beat")
}

fn genre_to_english_search_keyword(genre: &str) -> String {
    let trimmed = genre.trim();
    match trimmed.to_lowercase().as_str() {
        "хип-хоп" | "хип хоп" | "рэп" | "hip-hop" | "hip hop" | "rap" => "hip hop".to_string(),
        "рок" | "rock" => "rock".to_string(),
        "поп" | "pop" => "pop".to_string(),
        "электроника" | "electronic" | "electronics" => "electronic".to_string(),
        "инди" | "indie" => "indie".to_string(),
        "лоу-фай" | "лоу фай" | "lofi" | "lo-fi" => "lofi".to_string(),
        "акустика" | "acoustic" => "acoustic".to_string(),
        "r'n'b" | "r&b" | "rnb" | "рнб" => "rnb".to_string(),
        "джаз" | "jazz" => "jazz".to_string(),
        "фонк" | "phonk" => "phonk".to_string(),
        "бибоп" | "bebop" => "bebop jazz".to_string(),
        "биг-бит" | "биг бит" | "big-beat" | "big beat" => "big beat".to_string(),
        "битпоп" | "bitpop" => "bitpop".to_string(),
        "синтвейв" | "ночной вайб" | "synthwave" => "synthwave".to_string(),
        "метал" | "металл" | "metal" => "metal".to_string(),
        "классика" | "classical" => "classical".to_string(),
        "шансон" | "shanson" | "chanson" => "chanson".to_string(),
        _ => trimmed.to_string(),
    }
}

fn build_fresh_releases_search_query(genre: Option<&str>, is_eng: bool, cur_year: u64) -> String {
    let g_clean = genre.map(str::trim).filter(|s| !s.is_empty());
    if is_eng {
        match g_clean {
            Some(g) => format!("{} new music {}", genre_to_english_search_keyword(g), cur_year),
            None => format!("new music {}", cur_year),
        }
    } else {
        match g_clean {
            Some(g) => format!("{} {}", g, cur_year),
            None => format!("новинки {}", cur_year),
        }
    }
}

fn matches_yandex_wave_language(
    raw: Option<&Value>,
    parsed: &TrackItem,
    language: Option<&str>,
    _prefer_russian_cyrillic: bool,
) -> bool {
    let Some(lang) = language.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let lower = lang.to_lowercase();
    if lower.contains("люб") || lower == "any" {
        return true;
    }
    if lower.contains("без слов") || lower.contains("инструм") || lower == "instrumental" {
        let low_title = parsed.title.to_lowercase();
        let explicit_inst = low_title.contains("instrumental")
            || low_title.contains("инструментал")
            || low_title.contains("minus")
            || low_title.contains("минус")
            || has_word_bounded_instrumental_beat_marker(&low_title);
        let vocal_marker = low_title.contains("feat.")
            || low_title.contains("ft.")
            || low_title.contains("при уч.")
            || low_title.contains("vocal")
            || low_title.contains("karaoke");
        let has_text = raw.map(raw_track_has_lyrics).unwrap_or(false);
        return explicit_inst || (!has_text && !vocal_marker);
    }
    if lower.contains("англ")
        || lower.contains("иностр")
        || lower == "english"
        || lower == "en"
    {
        if raw.map(ym_raw_fails_english).unwrap_or(false) {
            return false;
        }
        if crate::importer::is_likely_russian_track(&parsed.title, &parsed.artist) {
            return false;
        }
        return crate::importer::matches_wave_language_filter(
            &parsed.title,
            &parsed.artist,
            Some("Английский"),
            false,
        );
    }
    if lower.contains("рус") || lower == "russian" || lower == "ru" {
        let combined = format!("{} {}", parsed.title, parsed.artist);
        if has_cyrillic(&combined) {
            return true;
        }
        if raw.map(ym_raw_is_russian_genre).unwrap_or(false)
            || crate::importer::is_likely_russian_track(&parsed.title, &parsed.artist)
        {
            return true;
        }
        return false;
    }
    true
}

fn fetch_fresh_current_year_releases(
    client: YmClient<'_>,
    genre: Option<&str>,
    language: Option<&str>,
) -> Vec<TrackItem> {
    let cur_year = current_utc_year();
    let hide_ai = crate::importer::get_hide_ai_tracks();
    let lang_low = language.unwrap_or("").trim().to_lowercase();
    let is_eng = lang_low.contains("англ")
        || lang_low.contains("иностр")
        || lang_low == "english"
        || lang_low == "en";
    let mut fresh = Vec::new();

    if !is_eng {
        let landing_url = format!("{}/landing3/new-releases", YM_API);
        if let Ok(resp) = client.get(&landing_url).send() {
            if resp.status().is_success() {
                if let Ok(json_val) = resp.json::<Value>() {
                    if let Some(album_ids) = json_val
                        .pointer("/result/newReleases")
                        .and_then(|v| v.as_array())
                    {
                        for aid in album_ids.iter().take(8) {
                            let raw_album_id = aid.to_string().trim_matches('"').to_string();
                            let Ok(album_id_str) = validate_ym_id(&raw_album_id) else {
                                continue;
                            };
                            let album_url = format!("{}/albums/{}/with-tracks", YM_API, album_id_str);
                            if let Ok(a_resp) = client.get(&album_url).send() {
                                if !a_resp.status().is_success() {
                                    continue;
                                }
                                if let Ok(a_json) = a_resp.json::<Value>() {
                                    let year = a_json
                                        .pointer("/result/year")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0);
                                    if year >= cur_year {
                                        if let Some(volumes) = a_json
                                            .pointer("/result/volumes")
                                            .and_then(|v| v.as_array())
                                        {
                                            for vol in volumes {
                                                if let Some(t_arr) = vol.as_array() {
                                                    if let Some(first_track) = t_arr.first() {
                                                        if hide_ai && crate::importer::is_ai_ym_track_json(first_track) {
                                                            continue;
                                                        }
                                                        if let Some(parsed) = parse_ym_track(first_track) {
                                                            if matches_yandex_wave_language(Some(first_track), &parsed, language, false) {
                                                                fresh.push(parsed);
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if fresh.len() >= 8 {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    if fresh.len() < 6 {
        let search_q = build_fresh_releases_search_query(genre, is_eng, cur_year);
        let search_url = format!("{}/search", YM_API);
        if let Ok(resp) = send_json(client.get(&search_url).query(&[
            ("text", search_q.as_str()),
            ("type", "track"),
            ("page", "0"),
            ("page-size", "50"),
            ("nocorrect", "false"),
        ])) {
            if let Some(arr) = resp
                .pointer("/result/tracks/results")
                .and_then(|v| v.as_array())
            {
                for raw in arr {
                    if hide_ai && crate::importer::is_ai_ym_track_json(raw) {
                        continue;
                    }
                    if extract_track_year(raw).unwrap_or(0) < cur_year {
                        continue;
                    }
                    let Some(parsed) = parse_ym_track(raw) else {
                        continue;
                    };
                    if !matches_yandex_wave_language(Some(raw), &parsed, language, false) {
                        continue;
                    }
                    if !fresh.iter().any(|x| x.id == parsed.id) {
                        fresh.push(parsed);
                    }
                }
            }
        }
    }

    fresh
}

fn has_cyrillic(text: &str) -> bool {
    text.chars()
        .any(|c| ('а'..='я').contains(&c) || ('А'..='Я').contains(&c) || c == 'ё' || c == 'Ё')
}

fn raw_track_has_lyrics(raw: &Value) -> bool {
    let sync = raw
        .pointer("/lyricsInfo/hasAvailableSyncLyrics")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let text = raw
        .pointer("/lyricsInfo/hasAvailableTextLyrics")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    sync || text
}

fn filter_wave_items<'a>(
    raw_items: Vec<&'a Value>,
    language: Option<&str>,
    prefer_russian_cyrillic: bool,
) -> Vec<TrackItem> {
    let lang = language.map(|l| l.trim()).unwrap_or("");
    let lang_low = lang.to_lowercase();
    let is_rus = lang_low.contains("рус") || lang_low == "russian" || lang_low == "ru";
    let has_explicit_lang = is_rus
        || lang_low.contains("англ")
        || lang_low.contains("иностр")
        || lang_low == "english"
        || lang_low == "en"
        || lang_low.contains("без слов")
        || lang_low.contains("инструм")
        || lang_low == "instrumental";

    let mut strict = Vec::new();
    let mut soft_rus_latin = Vec::new();

    let hide_ai = crate::importer::get_hide_ai_tracks();
    for raw in raw_items {
        if hide_ai && crate::importer::is_ai_ym_track_json(raw) {
            continue;
        }
        let Some(parsed) = parse_ym_track(raw) else {
            continue;
        };

        if !has_explicit_lang {
            strict.push(parsed);
            continue;
        }

        if is_rus {
            let combined = format!("{} {}", parsed.title, parsed.artist);
            if has_cyrillic(&combined) {
                strict.push(parsed);
            } else if ym_raw_is_russian_genre(raw)
                || crate::importer::is_likely_russian_track(&parsed.title, &parsed.artist)
            {
                // Не отбрасываем русских артистов с латинскими именами (PHARAOH, OBLADAET, OG Buda,
                // IC3PEAK, FEDUK, LSP и т.п.), когда совпадает CIS ISRC / русский лейбл / эвристика!
                if prefer_russian_cyrillic {
                    soft_rus_latin.push(parsed);
                } else {
                    strict.push(parsed);
                }
            }
        } else if matches_yandex_wave_language(Some(raw), &parsed, language, prefer_russian_cyrillic) {
            strict.push(parsed);
        }
    }

    if is_rus {
        strict.extend(soft_rus_latin);
    }
    strict
}

/// Перемешивает батч волны так, чтобы один и тот же основной артист не шёл подряд
fn diversify_wave_tracks(tracks: Vec<TrackItem>) -> Vec<TrackItem> {
    if tracks.len() <= 2 {
        return tracks;
    }
    let mut pool = VecDeque::from(tracks);
    let mut out = Vec::with_capacity(pool.len());
    let mut last_artist = String::new();

    while let Some(first) = pool.pop_front() {
        let first_artist = normalize_artist_key(extract_primary_artist(&first.artist));
        if !last_artist.is_empty() && first_artist == last_artist {
            if let Some(pos) = pool
                .iter()
                .position(|t| normalize_artist_key(extract_primary_artist(&t.artist)) != last_artist)
            {
                if let Some(alt) = pool.remove(pos) {
                    last_artist = normalize_artist_key(extract_primary_artist(&alt.artist));
                    out.push(alt);
                    pool.push_front(first);
                    continue;
                }
            }
        }
        last_artist = first_artist;
        out.push(first);
    }
    out
}

fn build_wave_seed_attempts(
    station_id: &str,
    mood: Option<&str>,
    activity: Option<&str>,
    character: Option<&str>,
    language: Option<&str>,
) -> Vec<Vec<String>> {
    let mut setting_seeds: Vec<String> = Vec::new();
    let lang_low = language.unwrap_or("").trim().to_lowercase();
    if lang_low.contains("рус") || lang_low == "russian" || lang_low == "ru" {
        setting_seeds.push("settingLanguage:russian".to_string());
    } else if lang_low.contains("англ")
        || lang_low.contains("иностр")
        || lang_low == "english"
        || lang_low == "en"
    {
        setting_seeds.push("settingLanguage:not-russian".to_string());
    } else if lang_low.contains("без слов")
        || lang_low.contains("инструм")
        || lang_low == "instrumental"
    {
        setting_seeds.push("settingLanguage:without-words".to_string());
    }

    match character.map(|c| c.trim()) {
        Some("Любимое") => setting_seeds.push("settingDiversity:favorite".to_string()),
        Some("Незнакомое") | Some("Новинки") => {
            setting_seeds.push("settingDiversity:discover".to_string())
        }
        Some("Популярное") => setting_seeds.push("settingDiversity:popular".to_string()),
        _ => {}
    }

    let mood_clean = mood.map(str::trim).filter(|s| !s.is_empty());
    let activity_clean = activity.map(str::trim).filter(|s| !s.is_empty());

    match mood_clean {
        Some("Бодрое") => setting_seeds.push("settingMoodEnergy:active".to_string()),
        Some("Весёлое") => setting_seeds.push("settingMoodEnergy:fun".to_string()),
        Some("Спокойное") | Some("Романтичное") => {
            setting_seeds.push("settingMoodEnergy:calm".to_string())
        }
        Some("Грустное") | Some("Мрачное") => {
            setting_seeds.push("settingMoodEnergy:sad".to_string())
        }
        _ => match activity_clean {
            Some("Тренировка") | Some("В дорогу") => {
                setting_seeds.push("settingMoodEnergy:active".to_string())
            }
            Some("Для фокуса") | Some("Для кода") | Some("Вечерний чилл") | Some("Ночью") => {
                setting_seeds.push("settingMoodEnergy:calm".to_string())
            }
            _ => {}
        },
    }

    let mut mood_act_seeds: Vec<&'static str> = Vec::new();
    match mood_clean {
        Some("Бодрое") => mood_act_seeds.push("mood:energetic"),
        Some("Весёлое") => mood_act_seeds.push("mood:happy"),
        Some("Спокойное") => mood_act_seeds.push("mood:calm"),
        Some("Романтичное") => mood_act_seeds.push("activity:beloved"),
        Some("Грустное") => mood_act_seeds.push("mood:sad"),
        Some("Мрачное") => mood_act_seeds.push("mood:dark"),
        _ => {}
    }

    match activity_clean {
        Some("Для фокуса") => mood_act_seeds.push("activity:study-background"),
        Some("Для кода") => mood_act_seeds.push("activity:work-background"),
        Some("В дорогу") => mood_act_seeds.push("activity:road-trip"),
        Some("Тренировка") => mood_act_seeds.push("activity:workout"),
        Some("Вечерний чилл") => mood_act_seeds.push("mood:relaxed"),
        Some("Ночью") => mood_act_seeds.push("activity:fall-asleep"),
        _ => {}
    }

    let mut full = vec![station_id.to_string()];
    full.extend(setting_seeds.iter().cloned());
    for extra_seed in mood_act_seeds {
        if extra_seed != station_id && !full.iter().any(|s| s == extra_seed) {
            full.push(extra_seed.to_string());
        }
    }

    let mut attempts: Vec<Vec<String>> = Vec::new();
    let mut push_attempt = |cand: Vec<String>| {
        if !attempts.iter().any(|a| a == &cand) {
            attempts.push(cand);
        }
    };

    push_attempt(full);
    if !setting_seeds.is_empty() {
        let mut core = vec![station_id.to_string()];
        core.extend(setting_seeds.iter().cloned());
        push_attempt(core);
    }
    push_attempt(vec![station_id.to_string()]);

    for fb_station in fallback_wave_stations(station_id, None, language) {
        if !setting_seeds.is_empty() {
            let mut fb_with_settings = vec![fb_station.to_string()];
            fb_with_settings.extend(setting_seeds.iter().cloned());
            push_attempt(fb_with_settings);
        }
        push_attempt(vec![fb_station.to_string()]);
    }

    if !setting_seeds.is_empty() {
        let mut wave_with_settings = vec!["user:onyourwave".to_string()];
        wave_with_settings.extend(setting_seeds.iter().cloned());
        push_attempt(wave_with_settings);
    }
    push_attempt(vec!["user:onyourwave".to_string()]);

    attempts
}

pub fn wave_yandex(
    token: &str,
    mood: Option<&str>,
    activity: Option<&str>,
    character: Option<&str>,
    genre: Option<&str>,
    language: Option<&str>,
    queue_track_id: Option<&str>,
) -> Result<Vec<TrackItem>, String> {
    let client = ym_client(token)?;
    let station_id = resolve_wave_primary_station(genre, mood, activity, language);
    let mut active_station_id = station_id.to_string();
    let is_new_only = character.map(|c| c.trim() == "Новинки").unwrap_or(false);
    let lang_trimmed = language.map(|l| l.trim()).unwrap_or("");
    let lang_low = lang_trimmed.to_lowercase();
    let is_rus = lang_low.contains("рус") || lang_low == "russian" || lang_low == "ru";

    // settings2.language принимает ["any", "russian", "not-russian", "without-words"]
    let lang_val = resolve_settings2_language(language);

    // Yandex settings2 moodEnergy принимает только ["active", "fun", "calm", "sad", "all"]
    let mood_val = match mood.map(|m| m.trim()) {
        Some("Бодрое") => "active",
        Some("Весёлое") => "fun",
        Some("Спокойное") | Some("Романтичное") => "calm",
        Some("Грустное") | Some("Мрачное") => "sad",
        _ => match activity.map(|a| a.trim()) {
            Some("Для фокуса") | Some("Для кода") | Some("Вечерний чилл") | Some("Ночью") => "calm",
            Some("Тренировка") | Some("В дорогу") => "active",
            _ => "all",
        },
    };

    // Yandex settings2 diversity принимает только ["favorite", "discover", "popular", "default"]
    let diversity_val = match character.map(|c| c.trim()) {
        Some("Любимое") => "favorite",
        Some("Незнакомое") | Some("Новинки") => "discover",
        Some("Популярное") => "popular",
        _ => "default",
    };

    let settings_signature = format!(
        "{}|{}|{}|{}|{}|{}|{}",
        token.trim(),
        station_id,
        mood.unwrap_or(""),
        activity.unwrap_or(""),
        character.unwrap_or(""),
        genre.unwrap_or(""),
        lang_trimmed
    );

    let (settings_changed, mut active_session_id, mut last_batch_id, saved_last_ym_id) = {
        let mut g = wave_session_slot().lock().map_err(|e| e.to_string())?;
        let changed = g.last_signature.as_deref() != Some(settings_signature.as_str());
        if changed || queue_track_id.is_none() {
            g.reset_stream();
            g.last_signature = Some(settings_signature.clone());
            g.station_id = station_id.to_string();
        } else if !g.station_id.is_empty() {
            active_station_id = g.station_id.clone();
        }
        (
            changed,
            g.radio_session_id.clone(),
            g.batch_id.clone(),
            g.last_ym_track_id.clone(),
        )
    };

    let mut collected_raw_batches: Vec<(Vec<Value>, bool)> = Vec::new();
    // Передаём queue_track_id в Яндекс ТОЛЬКО если это валидный числовой ID трека ЯМ (никогда sc-* / sp-*);
    // если пришёл sp-*/sc-* (в режиме «Все»), используем сохранённый last_ym_track_id, чтобы Rotor двигался дальше!
    let clean_qid_owned = queue_track_id
        .and_then(is_valid_yandex_track_id)
        .or(saved_last_ym_id);
    let clean_qid = clean_qid_owned.as_deref();

    if queue_track_id.is_none() || settings_changed {
        // 1) Применяем валидные settings2 на выбранную станцию И на user:onyourwave
        let mut settings = serde_json::Map::new();
        settings.insert("moodEnergy".to_string(), Value::String(mood_val.to_string()));
        settings.insert("diversity".to_string(), Value::String(diversity_val.to_string()));
        settings.insert("language".to_string(), Value::String(lang_val.to_string()));

        let settings_url = format!("{}/rotor/station/{}/settings2", YM_API, station_id);
        let _ = client.post(&settings_url).timeout(Duration::from_secs(3)).json(&settings).send();
        if station_id != "user:onyourwave" {
            let wave_settings_url = format!("{}/rotor/station/user:onyourwave/settings2", YM_API);
            let _ = client.post(&wave_settings_url).timeout(Duration::from_secs(3)).json(&settings).send();
        }

        // 2) Запускаем полноценную Rotor v2 сессию (/rotor/session/new) с settingLanguage/settingDiversity/settingMoodEnergy
        let session_new_url = format!("{}/rotor/session/new", YM_API);
        let seed_attempts = build_wave_seed_attempts(station_id, mood, activity, character, language);
        let mut session_started = false;

        for (attempt_idx, attempt_seeds) in seed_attempts.iter().enumerate() {
            let has_more_attempts = attempt_idx + 1 < seed_attempts.len();
            if let Ok(resp) = send_json(client.post(&session_new_url).json(&json!({
                "seeds": attempt_seeds,
                "includeTracksInResponse": true
            }))) {
                if let Some(sid) = resp
                    .pointer("/result/radioSessionId")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                {
                    let candidate_batch_id = resp
                        .pointer("/result/batchId")
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string());
                    let seq_tracks: Vec<Value> = resp
                        .pointer("/result/sequence")
                        .and_then(|v| v.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|item| item.get("track").cloned())
                                .collect()
                        })
                        .unwrap_or_default();
                    // НЕ прерываемся на пустой sequence, пока в списке есть запасные seed-попытки!
                    if seq_tracks.is_empty() && has_more_attempts {
                        continue;
                    }
                    active_session_id = Some(sid.clone());
                    last_batch_id = candidate_batch_id;
                    if let Some(used_station) = attempt_seeds.first() {
                        active_station_id = used_station.clone();
                    }
                    if !seq_tracks.is_empty() {
                        collected_raw_batches.push((seq_tracks, attempt_seeds.len() > 1));
                    }
                    if let Ok(mut g) = wave_session_slot().lock() {
                        if g.last_signature.as_deref() == Some(settings_signature.as_str()) {
                            g.radio_session_id = Some(sid);
                            g.batch_id = last_batch_id.clone();
                            g.station_id = active_station_id.clone();
                        }
                    }
                    session_started = true;
                    break;
                }
            }
        }

        if !session_started {
            let token_owned = token.to_string();
            let feedback_url = format!("{}/rotor/station/{}/feedback", YM_API, active_station_id);
            std::thread::spawn(move || {
                if let Ok(bg_client) = ym_client(&token_owned) {
                    let _ = bg_client
                        .post(&feedback_url)
                        .json(&json!({
                            "type": "radioStarted",
                            "timestamp": iso_timestamp_now()
                        }))
                        .send();
                }
            });
        }
    }

    // Вспомогательная загрузка следующего батча (сначала через активную rotor-сессию, затем через станцию)
    let mut fetch_one_batch = |qid: Option<&str>| -> Vec<Value> {
        if let Some(ref sid) = active_session_id {
            let sess_tracks_url = format!("{}/rotor/session/{}/tracks", YM_API, sid);
            let mut body = serde_json::Map::new();
            if let Some(ref bid) = last_batch_id {
                body.insert("batchId".to_string(), Value::String(bid.clone()));
            }
            if let Some(q) = qid {
                body.insert("queue".to_string(), json!([q]));
            }
            if let Ok(resp) = send_json(client.post(&sess_tracks_url).json(&Value::Object(body))) {
                if let Some(new_bid) = resp
                    .pointer("/result/batchId")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
                {
                    last_batch_id = Some(new_bid.clone());
                    if let Ok(mut g) = wave_session_slot().lock() {
                        if g.last_signature.as_deref() == Some(settings_signature.as_str()) {
                            g.batch_id = Some(new_bid);
                        }
                    }
                }
                let seq: Vec<Value> = resp
                    .pointer("/result/sequence")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|item| item.get("track").cloned())
                            .collect()
                    })
                    .unwrap_or_default();
                if !seq.is_empty() {
                    return seq;
                }
            }
            // Сессия протухла или вернула пустой батч — сбрасываем, чтобы перейти на станцию
            active_session_id = None;
            if let Ok(mut g) = wave_session_slot().lock() {
                if g.last_signature.as_deref() == Some(settings_signature.as_str()) {
                    g.radio_session_id = None;
                }
            }
        }

        let url = format!("{}/rotor/station/{}/tracks", YM_API, active_station_id);
        let mut req = client.get(&url).query(&[("settings2", "true")]);
        if let Some(q) = qid {
            req = req.query(&[("queue", q)]);
        }
        if let Ok(resp) = send_json(req) {
            if let Some(new_bid) = resp
                .pointer("/result/batchId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
            {
                last_batch_id = Some(new_bid.clone());
                if let Ok(mut g) = wave_session_slot().lock() {
                    if g.last_signature.as_deref() == Some(settings_signature.as_str()) {
                        g.batch_id = Some(new_bid);
                    }
                }
            }
            return resp
                .pointer("/result/sequence")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| item.get("track").cloned())
                        .collect()
                })
                .unwrap_or_default();
        }
        Vec::new()
    };

    let extract_last_raw_ym_id = |raw: &[Value]| -> Option<String> {
        raw.iter()
            .rev()
            .filter_map(|v| {
                let id_str = v.get("id").and_then(|x| x.as_str()).map(|s| s.to_string())
                    .or_else(|| v.get("id").and_then(|x| x.as_u64()).map(|n| n.to_string()))?;
                is_valid_yandex_track_id(&id_str)
            })
            .next()
    };

    let mut rolling_qid: Option<String> = clean_qid.map(|s| s.to_string());

    if collected_raw_batches.is_empty() {
        let batch = fetch_one_batch(rolling_qid.as_deref());
        if !batch.is_empty() {
            if let Some(last_id) = extract_last_raw_ym_id(&batch) {
                rolling_qid = Some(last_id);
            }
            collected_raw_batches.push((batch, false));
        }
    } else if let Some((first_raw, _)) = collected_raw_batches.last() {
        if let Some(last_id) = extract_last_raw_ym_id(first_raw) {
            rolling_qid = Some(last_id);
        }
    }

    let mut tracks: Vec<TrackItem> = Vec::new();
    let mut soft_fallback_pool: Vec<TrackItem> = Vec::new();
    let cur_year = current_utc_year();

    let consume_raw = |raw_list: &[Value], out: &mut Vec<TrackItem>, prefer_cyr: bool| {
        let hide_ai = crate::importer::get_hide_ai_tracks();
        if is_new_only {
            for t in raw_list {
                if hide_ai && crate::importer::is_ai_ym_track_json(t) {
                    continue;
                }
                if extract_track_year(t).unwrap_or(0) >= cur_year {
                    if let Some(parsed) = parse_ym_track(t) {
                        if !matches_yandex_wave_language(Some(t), &parsed, language, prefer_cyr) {
                            continue;
                        }
                        out.push(parsed);
                    }
                }
            }
            return;
        }
        let refs: Vec<&Value> = raw_list.iter().collect();
        for t in filter_wave_items(refs, language, prefer_cyr) {
            out.push(t);
        }
    };

    let foreign_station_with_rus =
        is_rus && !active_station_id.starts_with("genre:rus") && active_station_id != "user:onyourwave";
    for (raw_batch, _) in &collected_raw_batches {
        consume_raw(raw_batch, &mut tracks, foreign_station_with_rus);
    }

    // Удаляем дизлайкнутые и уже просмотренные; одновременно копим не-дизлайкнутые в soft_fallback_pool,
    // чтобы при исчерпании 2500-истории волна НИКОГДА не возвращала 0 или 1 трек и не останавливалась!
    let mut filter_unique_unseen = |candidates: Vec<TrackItem>| -> Vec<TrackItem> {
        let mut out = Vec::new();
        let mut batch_meta = HashSet::new();
        if let Ok(mut g) = wave_session_slot().lock() {
            for t in candidates {
                let norm_id = t.id.trim_start_matches("ym-").split(':').next().unwrap_or("").to_string();
                let meta_key = canonical_wave_meta_key(&t.artist, &t.title);
                if g.disliked_ids.contains(&t.id)
                    || g.disliked_ids.contains(&norm_id)
                    || (!meta_key.is_empty() && g.disliked_meta.contains(&meta_key))
                {
                    continue;
                }
                if !soft_fallback_pool.iter().any(|x| x.id == t.id) {
                    soft_fallback_pool.push(t.clone());
                }
                if g.seen_ids.contains(&t.id) || g.seen_ids.contains(&norm_id) {
                    continue;
                }
                if !meta_key.is_empty() && (g.seen_meta.contains(&meta_key) || !batch_meta.insert(meta_key.clone())) {
                    continue;
                }
                if !out.iter().any(|x: &TrackItem| x.id == t.id) {
                    g.record_seen(&t.id, &meta_key);
                    out.push(t);
                }
            }
        }
        out
    };

    tracks = filter_unique_unseen(tracks);

    // Если строгая фильтрация ("Русский", "Английский", "Без слов", "Новинки") дала мало треков — добираем ещё батчи
    if is_new_only && tracks.len() < 6 {
        let fresh = fetch_fresh_current_year_releases(client.clone(), genre, language);
        tracks.extend(filter_unique_unseen(fresh));
    }

    // Добираем дополнительные батчи, ПРОДВИГАЯ rolling_qid и проходя по fallback_wave_stations
    // независимо от того, задан ли language (никогда не повторяя пустую станцию и не перепрыгивая родительский жанр!)
    let fallback_chain = fallback_wave_stations(&active_station_id, genre, language);
    let mut fb_idx = 0usize;
    let mut primary_exhausted = collected_raw_batches.is_empty();
    let mut tried_stations: HashSet<String> = HashSet::new();
    tried_stations.insert(active_station_id.clone());
    let mut prev_batch_sig = String::new();

    for _attempt in 0..4 {
        if tracks.len() >= 5 {
            break;
        }
        let mut extra_raw: Vec<Value> = Vec::new();
        if !primary_exhausted {
            extra_raw = fetch_one_batch(rolling_qid.as_deref());
            if extra_raw.is_empty() {
                primary_exhausted = true;
            }
        }
        if let Some(last_id) = extract_last_raw_ym_id(&extra_raw) {
            rolling_qid = Some(last_id);
        }
        let sig: String = extra_raw
            .iter()
            .filter_map(|v| v.get("id").and_then(extract_json_id_str))
            .collect::<Vec<_>>()
            .join(",");
        if !sig.is_empty() && sig == prev_batch_sig {
            primary_exhausted = true;
            extra_raw.clear();
        } else if !sig.is_empty() {
            prev_batch_sig = sig;
        }

        if extra_raw.is_empty() || tracks.len() < 3 {
            while fb_idx < fallback_chain.len() {
                let fb_st = fallback_chain[fb_idx];
                fb_idx += 1;
                if !tried_stations.insert(fb_st.to_string()) {
                    continue;
                }
                let fb_url = format!("{}/rotor/station/{}/tracks", YM_API, fb_st);
                let mut fb_req = client.get(&fb_url).query(&[("settings2", "true")]);
                if let Some(q) = rolling_qid.as_deref() {
                    fb_req = fb_req.query(&[("queue", q)]);
                }
                if let Ok(fb_resp) = send_json(fb_req) {
                    if let Some(arr) = fb_resp.pointer("/result/sequence").and_then(|v| v.as_array()) {
                        let fb_list: Vec<Value> = arr
                            .iter()
                            .filter_map(|i| i.get("track").cloned())
                            .collect();
                        if !fb_list.is_empty() {
                            if let Some(last_id) = extract_last_raw_ym_id(&fb_list) {
                                rolling_qid = Some(last_id);
                            }
                            extra_raw.extend(fb_list);
                            break;
                        }
                    }
                }
            }
        }

        if extra_raw.is_empty() {
            break;
        }
        let mut extra_tracks = Vec::new();
        consume_raw(&extra_raw, &mut extra_tracks, false);
        let dedup_extra = filter_unique_unseen(extra_tracks);
        for t in dedup_extra {
            if !tracks.iter().any(|x| x.id == t.id) {
                tracks.push(t);
            }
        }
    }

    // МЯГКИЙ ФОЛЛБЭК С 60-ТРЕКОВЫМ КУЛДАУНОМ:
    // В обычном режиме треки не повторяются. Если свежих треков < 4, разрешаем повтор
    // ТОЛЬКО тех треков, с последнего показа которых прошло >= 60 треков (`WAVE_REPEAT_COOLDOWN`).
    if tracks.len() < 4 && !soft_fallback_pool.is_empty() {
        let mut used_meta: HashSet<String> = tracks
            .iter()
            .map(|t| canonical_wave_meta_key(&t.artist, &t.title))
            .filter(|k| !k.is_empty())
            .collect();
        if let Ok(mut g) = wave_session_slot().lock() {
            // Проход 1: строго соблюдаем 60-трековый кулдаун
            for cand in &soft_fallback_pool {
                if tracks.len() >= 8 {
                    break;
                }
                if tracks.iter().any(|x| x.id == cand.id) {
                    continue;
                }
                let cid = cand.id.trim_start_matches("ym-");
                if let Some(cq) = clean_qid {
                    if cid == cq {
                        continue;
                    }
                }
                let norm_id = cid.split(':').next().unwrap_or("");
                let mk = canonical_wave_meta_key(&cand.artist, &cand.title);
                if g.is_in_recent_cooldown(&cand.id, norm_id, &mk, WAVE_REPEAT_COOLDOWN) {
                    continue;
                }
                if !mk.is_empty() && !used_meta.insert(mk.clone()) {
                    continue;
                }
                g.record_seen(&cand.id, &mk);
                tracks.push(cand.clone());
            }
            // Проход 2 (аварийный): только если вообще 0 треков (например, крошечный узкий фильтр),
            // берём 1-2 не-дизлайкнутых, чтобы плеер не завис в конце трека.
            if tracks.is_empty() {
                for cand in &soft_fallback_pool {
                    if tracks.len() >= 2 {
                        break;
                    }
                    let cid = cand.id.trim_start_matches("ym-");
                    if let Some(cq) = clean_qid {
                        if cid == cq {
                            continue;
                        }
                    }
                    let mk = canonical_wave_meta_key(&cand.artist, &cand.title);
                    if !mk.is_empty() && !used_meta.insert(mk.clone()) {
                        continue;
                    }
                    g.record_seen(&cand.id, &mk);
                    tracks.push(cand.clone());
                }
            }
        }
    }

    if let Some(last_t) = tracks.last() {
        if let Some(valid_id) = is_valid_yandex_track_id(&last_t.id) {
            if let Ok(mut g) = wave_session_slot().lock() {
                g.last_ym_track_id = Some(valid_id);
            }
        }
    } else if let Some(rq) = rolling_qid {
        if let Ok(mut g) = wave_session_slot().lock() {
            g.last_ym_track_id = Some(rq);
        }
    }

    Ok(diversify_wave_tracks(tracks))
}

/// Загружает радио-волну по стилю конкретного артиста (`rotor/station/artist:<id>/tracks`),
/// а при нехватке или повторах добирает популярные треки похожих артистов (`similarArtists`)
/// и собственные популярные треки артиста, тщательно очищая дубликаты, AI-треки и дизлайки.
pub fn get_yandex_artist_wave(
    token: &str,
    artist_id: Option<&str>,
    artist_name: &str,
    queue_track_id: Option<&str>,
) -> Result<Vec<TrackItem>, String> {
    let client = ym_client(token)?;
    let hide_ai = crate::importer::get_hide_ai_tracks();

    // ALWAYS resolve Yandex artist ID by `artist_name` first when name is available!
    // Otherwise a Deezer/Spotify numeric artist ID collides with a completely unrelated
    // artist on Yandex Music Rotor. Guard matching with normalized/transliterated similarity
    // so `nocorrect=false` NEVER hijacks an unknown artist into a random unrelated artist!
    let mut resolved_id: Option<String> = None;
    let first_segment = artist_name
        .split(&[',', ';'][..])
        .next()
        .unwrap_or(artist_name)
        .trim();
    let primary_name = extract_primary_artist(first_segment).trim();
    let mut search_names: Vec<&str> = Vec::new();
    if !primary_name.is_empty() {
        search_names.push(primary_name);
    }
    if !first_segment.is_empty() && !names_match_ci(first_segment, primary_name) {
        search_names.push(first_segment);
    }

    for candidate_name in search_names {
        if let Ok(artists) = search_yandex_artists_only(token, candidate_name) {
            if let Some(found) = artists
                .iter()
                .find(|a| names_match_ci(&a.name, candidate_name))
                .or_else(|| {
                    artist_id.and_then(|aid| {
                        let a_trim = aid.trim();
                        artists
                            .iter()
                            .find(|a| a.id == a_trim && artist_names_similar(&a.name, candidate_name))
                    })
                })
                .or_else(|| {
                    artists
                        .iter()
                        .find(|a| artist_names_similar(&a.name, candidate_name))
                })
            {
                resolved_id = Some(found.id.clone());
                break;
            }
        }
    }
    if resolved_id.is_none() {
        resolved_id = artist_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()));
    }

    let artist_station_key = resolved_id
        .as_ref()
        .map(|aid| format!("artist:{}", aid))
        .unwrap_or_else(|| format!("artist-name:{}", artist_name.trim().to_lowercase()));

    let saved_last_artist_ym_id = {
        let mut g = wave_session_slot().lock().map_err(|e| e.to_string())?;
        let station_changed = g.artist_station_id.as_deref() != Some(artist_station_key.as_str());
        if queue_track_id.is_none() || station_changed {
            // НЕ сбрасываем seen_ids/seen_meta, чтобы треки не повторялись между запусками
            g.artist_station_id = Some(artist_station_key.clone());
            g.artist_batch_id = None;
            g.last_artist_ym_track_id = None;
            None
        } else {
            g.last_artist_ym_track_id.clone()
        }
    };

    // Валидируем queue_track_id через is_valid_yandex_track_id; при sp-*/sc-* используем last_artist_ym_track_id
    let clean_qid_owned = if queue_track_id.is_some() {
        queue_track_id
            .and_then(is_valid_yandex_track_id)
            .or(saved_last_artist_ym_id)
    } else {
        None
    };
    let clean_qid = clean_qid_owned.as_deref();

    let mut unique: Vec<TrackItem> = Vec::new();
    let mut soft_fallback_pool: Vec<TrackItem> = Vec::new();
    let mut batch_meta: HashSet<String> = HashSet::new();
    let mut last_rotor_ym_id: Option<String> = None;

    let mut filter_unique_unseen = |candidates: Vec<TrackItem>, out: &mut Vec<TrackItem>| {
        if let Ok(mut g) = wave_session_slot().lock() {
            for t in candidates {
                let norm_id = t
                    .id
                    .trim_start_matches("ym-")
                    .split(':')
                    .next()
                    .unwrap_or("")
                    .to_string();
                let meta_key = canonical_wave_meta_key(&t.artist, &t.title);
                if g.disliked_ids.contains(&t.id)
                    || g.disliked_ids.contains(&norm_id)
                    || (!meta_key.is_empty() && g.disliked_meta.contains(&meta_key))
                {
                    continue;
                }
                if !soft_fallback_pool.iter().any(|x| x.id == t.id) {
                    soft_fallback_pool.push(t.clone());
                }
                if g.seen_ids.contains(&t.id) || g.seen_ids.contains(&norm_id) {
                    continue;
                }
                if !meta_key.is_empty()
                    && (g.seen_meta.contains(&meta_key) || !batch_meta.insert(meta_key.clone()))
                {
                    continue;
                }
                if !out.iter().any(|x: &TrackItem| x.id == t.id) {
                    g.record_seen(&t.id, &meta_key);
                    out.push(t);
                }
            }
        } else {
            for t in candidates {
                if !out.iter().any(|x| x.id == t.id) {
                    out.push(t);
                }
            }
        }
    };

    if let Some(ref aid) = resolved_id {
        let station_id = format!("artist:{}", aid);
        if queue_track_id.is_none() {
            let token_owned = token.to_string();
            let feedback_url = format!("{}/rotor/station/{}/feedback", YM_API, station_id);
            std::thread::spawn(move || {
                if let Ok(bg_client) = ym_client(&token_owned) {
                    let _ = bg_client
                        .post(&feedback_url)
                        .json(&json!({
                            "type": "radioStarted",
                            "timestamp": iso_timestamp_now()
                        }))
                        .send();
                }
            });
        }

        let url = format!("{}/rotor/station/{}/tracks", YM_API, station_id);
        let mut req = client.get(&url).query(&[("settings2", "true")]);
        if let Some(cq) = clean_qid {
            req = req.query(&[("queue", cq)]);
        }
        if let Ok(resp) = send_json(req) {
            if let Some(bid) = resp
                .pointer("/result/batchId")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
            {
                if let Ok(mut g) = wave_session_slot().lock() {
                    g.artist_station_id = Some(station_id.clone());
                    g.artist_batch_id = Some(bid);
                }
            }
            if let Some(arr) = resp.pointer("/result/sequence").and_then(|v| v.as_array()) {
                let mut rotor_tracks = Vec::new();
                for item in arr {
                    let Some(raw) = item.get("track") else {
                        continue;
                    };
                    if let Some(id_str) = raw.get("id").and_then(extract_json_id_str) {
                        if let Some(valid) = is_valid_yandex_track_id(&id_str) {
                            last_rotor_ym_id = Some(valid);
                        }
                    }
                    if hide_ai && crate::importer::is_ai_ym_track_json(raw) {
                        continue;
                    }
                    if let Some(parsed) = parse_ym_track(raw) {
                        rotor_tracks.push(parsed);
                    }
                }
                filter_unique_unseen(rotor_tracks, &mut unique);
            }
        }

        // Фильтруем seen/disliked ДО проверки `unique.len() < 8`, чтобы при повторных заходах
        // действительно подгружались similarArtists и собственные popularTracks артиста!
        if unique.len() < 8 {
            let brief_url = format!("{}/artists/{}/brief-info", YM_API, aid);
            if let Ok(brief_resp) = send_json(client.get(&brief_url)) {
                let sim_ids: Vec<String> = brief_resp
                    .pointer("/result/similarArtists")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|a| {
                                a.get("id")
                                    .and_then(extract_json_id_str)
                            })
                            .take(7)
                            .collect()
                    })
                    .unwrap_or_default();

                let offset = clean_qid
                    .or(queue_track_id)
                    .map(|q| q.bytes().fold(0usize, |acc, b| acc.wrapping_add(b as usize)))
                    .unwrap_or(0);
                let sim_len = sim_ids.len();
                for i in 0..sim_len {
                    let Ok(sim_id) = validate_ym_id(&sim_ids[(i + offset) % sim_len]) else {
                        continue;
                    };
                    let sim_brief_url = format!("{}/artists/{}/brief-info", YM_API, sim_id);
                    let mut sim_tracks = Vec::new();
                    if let Ok(sb_resp) = send_json(client.get(&sim_brief_url)) {
                        if let Some(pop_arr) =
                            sb_resp.pointer("/result/popularTracks").and_then(|v| v.as_array())
                        {
                            for raw in pop_arr.iter().take(4) {
                                if hide_ai && crate::importer::is_ai_ym_track_json(raw) {
                                    continue;
                                }
                                if let Some(parsed) = parse_ym_track(raw) {
                                    sim_tracks.push(parsed);
                                }
                            }
                        }
                    }
                    if sim_tracks.is_empty() {
                        let sim_tracks_url = format!("{}/artists/{}/tracks", YM_API, sim_id);
                        if let Ok(st_resp) =
                            send_json(client.get(&sim_tracks_url).query(&[("page-size", "4")]))
                        {
                            if let Some(arr) =
                                st_resp.pointer("/result/tracks").and_then(|v| v.as_array())
                            {
                                for raw in arr {
                                    if hide_ai && crate::importer::is_ai_ym_track_json(raw) {
                                        continue;
                                    }
                                    if let Some(parsed) = parse_ym_track(raw) {
                                        sim_tracks.push(parsed);
                                    }
                                }
                            }
                        }
                    }
                    filter_unique_unseen(sim_tracks, &mut unique);
                    if unique.len() >= 12 {
                        break;
                    }
                }

                // Если Rotor + similarArtists всё ещё дали < 8 свежих треков — добираем собственные popularTracks артиста
                if unique.len() < 8 {
                    if let Some(own_pop) = brief_resp
                        .pointer("/result/popularTracks")
                        .and_then(|v| v.as_array())
                    {
                        let mut own_tracks = Vec::new();
                        for raw in own_pop.iter().take(15) {
                            if hide_ai && crate::importer::is_ai_ym_track_json(raw) {
                                continue;
                            }
                            if let Some(parsed) = parse_ym_track(raw) {
                                own_tracks.push(parsed);
                            }
                        }
                        filter_unique_unseen(own_tracks, &mut unique);
                    }
                }
            }
        }
    }

    // МЯГКИЙ ФОЛЛБЭК С 60-ТРЕКОВЫМ КУЛДАУНОМ (аналогично wave_yandex),
    // чтобы Artist Wave НИКОГДА не возвращал 0 треков на повторных визитах/догрузках!
    if unique.len() < 4 && !soft_fallback_pool.is_empty() {
        let mut used_meta: HashSet<String> = unique
            .iter()
            .map(|t| canonical_wave_meta_key(&t.artist, &t.title))
            .filter(|k| !k.is_empty())
            .collect();
        if let Ok(mut g) = wave_session_slot().lock() {
            // Проход 1: строго соблюдаем 60-трековый кулдаун
            for cand in &soft_fallback_pool {
                if unique.len() >= 8 {
                    break;
                }
                if unique.iter().any(|x| x.id == cand.id) {
                    continue;
                }
                let cid = cand.id.trim_start_matches("ym-");
                if let Some(cq) = clean_qid {
                    if cid == cq || cid.split(':').next() == cq.split(':').next() {
                        continue;
                    }
                }
                let norm_id = cid.split(':').next().unwrap_or("");
                let mk = canonical_wave_meta_key(&cand.artist, &cand.title);
                if g.is_in_recent_cooldown(&cand.id, norm_id, &mk, WAVE_REPEAT_COOLDOWN) {
                    continue;
                }
                if !mk.is_empty() && !used_meta.insert(mk.clone()) {
                    continue;
                }
                g.record_seen(&cand.id, &mk);
                unique.push(cand.clone());
            }
            // Проход 2 (аварийный): если вообще 0 треков — берём 1-2 не-дизлайкнутых
            if unique.is_empty() {
                for cand in &soft_fallback_pool {
                    if unique.len() >= 2 {
                        break;
                    }
                    let cid = cand.id.trim_start_matches("ym-");
                    if let Some(cq) = clean_qid {
                        if cid == cq || cid.split(':').next() == cq.split(':').next() {
                            continue;
                        }
                    }
                    let mk = canonical_wave_meta_key(&cand.artist, &cand.title);
                    if !mk.is_empty() && !used_meta.insert(mk.clone()) {
                        continue;
                    }
                    g.record_seen(&cand.id, &mk);
                    unique.push(cand.clone());
                }
            }
        }
    }

    if let Some(last_t) = unique.last() {
        if let Some(valid_id) = is_valid_yandex_track_id(&last_t.id) {
            if let Ok(mut g) = wave_session_slot().lock() {
                g.last_artist_ym_track_id = Some(valid_id);
            }
        }
    } else if let Some(rq) = last_rotor_ym_id {
        if let Ok(mut g) = wave_session_slot().lock() {
            g.last_artist_ym_track_id = Some(rq);
        }
    }

    Ok(diversify_wave_tracks(unique))
}

fn resolve_wave_feedback_target(
    g: &WaveSessionState,
    genre: Option<&str>,
    artist_id: Option<&str>,
) -> Option<(Option<String>, Option<String>, String)> {
    match artist_id.map(str::trim).filter(|s| !s.is_empty()) {
        None => {
            // Обычная Моя волна / Жанровая волна: ВСЕГДА маршрутизируем в radio_session_id / station_id
            let st = if !g.station_id.is_empty() {
                g.station_id.clone()
            } else {
                resolve_wave_station(genre, None).to_string()
            };
            Some((g.radio_session_id.clone(), g.batch_id.clone(), st))
        }
        Some(aid) => {
            // Artist Wave ("__artist_wave__" или конкретный artist_id):
            // предпочитаем сохранённую резолвнутую станцию ЯМ `g.artist_station_id` + `g.artist_batch_id`
            if let Some(ref st) = g.artist_station_id {
                if st.starts_with("artist:") {
                    return Some((None, g.artist_batch_id.clone(), st.clone()));
                }
            }
            if aid != "__artist_wave__" && aid.chars().all(|c| c.is_ascii_digit()) {
                return Some((None, None, format!("artist:{}", aid)));
            }
            None
        }
    }
}

pub fn send_yandex_wave_feedback(
    token: &str,
    genre: Option<&str>,
    event_type: &str,
    track_id: Option<&str>,
    total_played_seconds: Option<u64>,
    artist_id: Option<&str>,
) -> Result<(), String> {
    // Если передан track_id от Spotify/SoundCloud (sp-*/sc-*), не отправляем мусор в Яндекс Rotor
    let clean_tid_owned = match track_id {
        Some(raw) if !raw.trim().is_empty() => match is_valid_yandex_track_id(raw) {
            Some(valid) => Some(valid),
            None => return Ok(()),
        },
        _ => None,
    };
    let clean_tid = clean_tid_owned.as_deref();

    let client = ym_client(token)?;

    let target = {
        let g = wave_session_slot().lock().map_err(|e| e.to_string())?;
        resolve_wave_feedback_target(&g, genre, artist_id)
    };
    let Some((session_id_opt, station_batch_id, active_station)) = target else {
        return Ok(());
    };

    if let Some(sid) = session_id_opt {
        let sess_url = format!("{}/rotor/session/{}/feedback", YM_API, sid);
        let mut ev = serde_json::Map::new();
        ev.insert("type".to_string(), Value::String(event_type.to_string()));
        ev.insert("timestamp".to_string(), Value::String(iso_timestamp_now()));
        if let Some(tid) = clean_tid {
            ev.insert("trackId".to_string(), Value::String(tid.to_string()));
        }
        if let Some(sec) = total_played_seconds {
            ev.insert("totalPlayedSeconds".to_string(), json!(sec));
        }
        let mut body = serde_json::Map::new();
        body.insert("event".to_string(), Value::Object(ev));
        if event_type != "radioStarted" {
            if let Some(ref bid) = station_batch_id {
                body.insert("batchId".to_string(), Value::String(bid.clone()));
            }
        }
        if let Ok(resp) = client.post(&sess_url).json(&Value::Object(body)).send() {
            if resp.status().is_success() {
                return Ok(());
            }
        }
    }

    let url = format!("{}/rotor/station/{}/feedback", YM_API, active_station);
    let mut payload = serde_json::Map::new();
    payload.insert("type".to_string(), Value::String(event_type.to_string()));
    payload.insert("timestamp".to_string(), Value::String(iso_timestamp_now()));

    if let Some(tid) = clean_tid {
        payload.insert("trackId".to_string(), Value::String(tid.to_string()));
    }
    if let Some(sec) = total_played_seconds {
        payload.insert("totalPlayedSeconds".to_string(), json!(sec));
    }
    let mut req = client.post(&url);
    if event_type != "radioStarted" {
        if let Some(ref bid) = station_batch_id {
            req = req.query(&[("batch-id", bid.as_str())]);
        }
    }
    let _ = req.json(&Value::Object(payload)).send();
    Ok(())
}

static STREAM_URL_CACHE: OnceLock<std::sync::Mutex<std::collections::HashMap<String, (String, std::time::Instant)>>> =
    OnceLock::new();

pub fn invalidate_yandex_stream_url(source_path: &str) {
    let raw_id = source_path
        .trim()
        .trim_start_matches("ym://")
        .trim_start_matches("ym-");
    if raw_id.is_empty() {
        return;
    }
    if let Some(cache) = STREAM_URL_CACHE.get() {
        if let Ok(mut guard) = cache.lock() {
            guard.remove(raw_id);
        }
    }
}

pub fn resolve_yandex_stream_url(token: &str, raw_id_or_url: &str) -> Result<String, String> {
    let raw_id = raw_id_or_url
        .trim()
        .trim_start_matches("ym://")
        .trim_start_matches("ym-");
    let track_id = validate_ym_id(raw_id)?;

    let cache = STREAM_URL_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some((cached_url, cached_at)) = guard.get(&track_id) {
            if cached_at.elapsed() < Duration::from_secs(180) {
                return Ok(cached_url.clone());
            }
        }
    }

    let client = ym_client(token)?;

    let info_url = format!("{}/tracks/{}/download-info", YM_API, track_id);
    let info_resp = send_json(client.get(&info_url))?;

    let results = info_resp
        .get("result")
        .and_then(|v| v.as_array())
        .ok_or("Не удалось получить download-info от Яндекса")?;

    let best = results
        .iter()
        .filter(|item| item.get("codec").and_then(|c| c.as_str()) == Some("mp3"))
        .max_by_key(|item| item.get("bitrateInKbps").and_then(|b| b.as_u64()).unwrap_or(0))
        .or_else(|| results.first())
        .ok_or("Нет доступных потоков для трека")?;

    let download_info_url = best
        .get("downloadInfoUrl")
        .and_then(|v| v.as_str())
        .ok_or("Отсутствует downloadInfoUrl")?;

    if !download_info_url.starts_with("https://") {
        return Err("Небезопасный URL downloadInfoUrl".to_string());
    }

    // Запрашиваем XML без OAuth-заголовка, т.к. downloadInfoUrl ведёт на CDN/storage-хост
    let xml_text = shared_http_client()
        .get(download_info_url)
        .send()
        .map_err(|e| {
            if e.is_connect() || e.is_request() || e.is_timeout() {
                rebuild_shared_http_client();
            }
            e.to_string()
        })?
        .error_for_status()
        .map_err(|e| format!("Ошибка загрузки downloadInfoUrl: {}", e))?
        .text()
        .map_err(|e| e.to_string())?;

    let extract_tag = |tag: &str| -> Result<String, String> {
        let open = format!("<{}>", tag);
        let close = format!("</{}>", tag);
        let start = xml_text.find(&open).ok_or_else(|| format!("Нет тега {}", tag))? + open.len();
        let end = xml_text[start..].find(&close).ok_or_else(|| format!("Не закрыт тег {}", tag))? + start;
        let decoded = xml_text[start..end]
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'");
        Ok(decoded)
    };

    let host = extract_tag("host")?;
    let path = extract_tag("path")?;
    let ts = extract_tag("ts")?;
    let s = extract_tag("s")?;

    // Формируем MD5-подпись прямой ссылки на MP3 по спецификации download-info Яндекс Музыки
    let sign_payload = format!("XGRlBW9FXlekgbPrRHuSiA{}{}", path.trim_start_matches('/'), s);
    let sign = format!("{:x}", md5::compute(sign_payload.as_bytes()));

    let final_url = format!("https://{}/get-mp3/{}/{}{}", host, sign, ts, path);
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 100 {
            let now = std::time::Instant::now();
            guard.retain(|_, (_, ts)| now.duration_since(*ts).as_secs() < 180);
            if guard.len() >= 100 {
                guard.clear();
            }
        }
        guard.insert(track_id, (final_url.clone(), std::time::Instant::now()));
    }
    Ok(final_url)
}

const YM_LYRICS_SIGN_KEY: &[u8] = b"p93jhgh689SBReK6ghtw62";

fn sha256_digest(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, val) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&val.to_be_bytes());
    }
    out
}

fn hmac_sha256_base64(key: &[u8], msg: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let hk = sha256_digest(key);
        k_block[..32].copy_from_slice(&hk);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut i_pad = Vec::with_capacity(64 + msg.len());
    let mut o_pad = Vec::with_capacity(64 + 32);
    for b in k_block {
        i_pad.push(b ^ 0x36);
        o_pad.push(b ^ 0x5c);
    }
    i_pad.extend_from_slice(msg);
    let inner = sha256_digest(&i_pad);
    o_pad.extend_from_slice(&inner);
    let digest = sha256_digest(&o_pad);

    let mut b64 = String::with_capacity(44);
    for chunk in digest.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        b64.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        b64.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        b64.push(if chunk.len() > 1 {
            TABLE[((triple >> 6) & 0x3f) as usize] as char
        } else {
            '='
        });
        b64.push(if chunk.len() > 2 {
            TABLE[(triple & 0x3f) as usize] as char
        } else {
            '='
        });
    }
    b64
}

fn fetch_yandex_lyrics(
    client: &reqwest::blocking::Client,
    token: &str,
    ym_id: &str,
) -> Option<(Option<String>, Option<String>)> {
    if token.trim().is_empty() {
        return None;
    }
    let base_id = normalize_ym_track_id(ym_id).unwrap_or_else(|| ym_id.trim().to_string());
    let safe_ym_id = validate_ym_id(&base_id).ok()?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string();
    let msg = format!("{}{}", safe_ym_id, ts);
    let sign_full = hmac_sha256_base64(YM_LYRICS_SIGN_KEY, msg.as_bytes());
    let sign_trimmed = sign_full.trim_end_matches('=').to_string();

    let lrc_endpoint = format!("{}/tracks/{}/lyrics", YM_API, safe_ym_id);
    for (format_kind, use_sign) in [
        ("LRC", Some(sign_full.as_str())),
        ("LRC", Some(sign_trimmed.as_str())),
        ("LRC", None),
        ("TEXT", Some(sign_full.as_str())),
    ] {
        let mut req = client
            .get(&lrc_endpoint)
            .timeout(Duration::from_secs(6))
            .query(&[("format", format_kind)])
            .header("Authorization", format!("OAuth {}", token.trim()))
            .header("X-Yandex-Music-Client", YM_CLIENT_HEADER);
        if let Some(sign) = use_sign {
            req = req.query(&[("timeStamp", ts.as_str()), ("sign", sign)]);
        }
        if let Ok(resp) = req.send() {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>() {
                    if let Some(dl_url) = val.pointer("/result/downloadUrl").and_then(|v| v.as_str()) {
                        if dl_url.starts_with("https://") {
                            if let Ok(lrc_resp) = client.get(dl_url).timeout(Duration::from_secs(6)).send() {
                                if lrc_resp.status().is_success() {
                                    if let Ok(lrc_text) = lrc_resp.text() {
                                        let trimmed = lrc_text.trim().to_string();
                                        if !trimmed.is_empty() {
                                            if format_kind == "LRC" && count_synced_lrc_lines(&trimmed) >= 2 {
                                                return Some((Some(trimmed), None));
                                            }
                                            return Some((None, Some(trimmed)));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let url = format!("{}/tracks/{}/supplement", YM_API, safe_ym_id);
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(6))
        .header("Authorization", format!("OAuth {}", token.trim()))
        .header("X-Yandex-Music-Client", YM_CLIENT_HEADER)
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    let full_lyrics = val
        .get("result")?
        .get("lyrics")?
        .get("fullLyrics")?
        .as_str()?
        .trim();
    if full_lyrics.is_empty() {
        None
    } else {
        Some((None, Some(full_lyrics.to_string())))
    }
}

fn strip_html_tags(html: &str) -> String {
    let with_newlines = html
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("</div>", "\n");
    let mut out = String::with_capacity(with_newlines.len());
    let mut in_tag = false;
    for ch in with_newlines.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

/// Сворачивает смешанные кириллица/латиница омоглифы **пословно** (например `kаk феназепаm` → `как феназепам`),
/// только если внутри конкретного слова смешаны и кириллица, и латиница.
/// Чисто латинские слова (например `FACE` в `FACE - ЛАБИРИНТ` или `dabbackwood`) не трогает!
pub fn fold_mixed_script_homoglyphs(raw: &str) -> String {
    let low = raw.to_lowercase().replace('ё', "е");
    let mut out = String::with_capacity(low.len());
    let mut word = String::new();

    let flush_word = |w: &mut String, dst: &mut String| {
        if w.is_empty() {
            return;
        }
        let has_cyr = w.chars().any(|c| ('а'..='я').contains(&c));
        let has_lat = w.chars().any(|c| c.is_ascii_alphabetic());
        if has_cyr && has_lat {
            for ch in w.chars() {
                dst.push(match ch {
                    'a' => 'а',
                    'e' => 'е',
                    'o' => 'о',
                    'p' => 'р',
                    'c' => 'с',
                    'x' => 'х',
                    'y' => 'у',
                    'k' => 'к',
                    'm' => 'м',
                    't' => 'т',
                    'h' => 'н',
                    'b' => 'в',
                    other => other,
                });
            }
        } else {
            dst.push_str(w);
        }
        w.clear();
    };

    for ch in low.chars() {
        if ch.is_alphanumeric() {
            word.push(ch);
        } else {
            flush_word(&mut word, &mut out);
            out.push(ch);
        }
    }
    flush_word(&mut word, &mut out);
    out
}

fn normalize_lyrics_match_key(raw: &str) -> String {
    fold_mixed_script_homoglyphs(raw.trim())
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn find_case_insensitive_byte_pos(haystack: &str, needle_lower: &str) -> Option<usize> {
    if needle_lower.is_empty() {
        return None;
    }
    let needle_chars: Vec<char> = needle_lower.chars().collect();
    let indices: Vec<(usize, char)> = haystack.char_indices().collect();
    if indices.len() < needle_chars.len() {
        return None;
    }
    'outer: for start in 0..=indices.len() - needle_chars.len() {
        for (off, &nc) in needle_chars.iter().enumerate() {
            let hc = indices[start + off].1;
            if hc.to_lowercase().next() != Some(nc) || hc.to_lowercase().count() != 1 {
                continue 'outer;
            }
        }
        return Some(indices[start].0);
    }
    None
}

fn rfind_case_insensitive_byte_pos(haystack: &str, needle_lower: &str) -> Option<usize> {
    if needle_lower.is_empty() {
        return None;
    }
    let needle_chars: Vec<char> = needle_lower.chars().collect();
    let indices: Vec<(usize, char)> = haystack.char_indices().collect();
    if indices.len() < needle_chars.len() {
        return None;
    }
    'outer: for start in (0..=indices.len() - needle_chars.len()).rev() {
        for (off, &nc) in needle_chars.iter().enumerate() {
            let hc = indices[start + off].1;
            if hc.to_lowercase().next() != Some(nc) || hc.to_lowercase().count() != 1 {
                continue 'outer;
            }
        }
        return Some(indices[start].0);
    }
    None
}

fn extract_primary_artist(artist: &str) -> &str {
    let trimmed = artist.trim();
    let mut best_end = trimmed.len();
    for sep in [",", "&", " feat.", " ft.", " featuring ", " × ", " x ", " и ", " with "] {
        if let Some(pos) = find_case_insensitive_byte_pos(trimmed, sep) {
            if pos > 0 && pos < best_end {
                best_end = pos;
            }
        }
    }
    trimmed[..best_end].trim()
}

fn clean_title_for_search(title: &str) -> String {
    let mut result = title.to_string();
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut offset = 0;
        while offset < result.len() {
            let Some(rel_start) = result[offset..].find(open) else {
                break;
            };
            let start = offset + rel_start;
            let open_len = open.len_utf8();
            let close_len = close.len_utf8();
            if let Some(end_rel) = result[start + open_len..].find(close) {
                let close_start = start + open_len + end_rel;
                let inner = result[start + open_len..close_start].to_lowercase();
                if inner.contains("feat")
                    || inner.contains("ft.")
                    || inner.contains("prod")
                    || inner.contains("remix")
                    || inner.contains("explicit")
                    || inner.contains("remaster")
                    || inner.contains("deluxe")
                    || inner.contains("radio")
                    || inner.contains("acoustic")
                    || inner.contains("live")
                    || inner.contains("slowed")
                    || inner.contains("speed")
                    || inner.contains("version")
                    || inner.contains("edit")
                    || inner.contains("mix")
                    || inner.contains("bonus")
                {
                    result.replace_range(start..close_start + close_len, "");
                } else {
                    offset = close_start + close_len;
                }
            } else {
                break;
            }
        }
    }
    for marker in [" feat.", " ft.", " featuring "] {
        if let Some(pos) = find_case_insensitive_byte_pos(&result, marker) {
            if pos > 0 {
                result.truncate(pos);
                break;
            }
        }
    }
    if let Some(dash_pos) = rfind_case_insensitive_byte_pos(&result, " - ") {
        let suffix = result[dash_pos + 3..].to_lowercase();
        if suffix.contains("remaster")
            || suffix.contains("radio")
            || suffix.contains("single")
            || suffix.contains("acoustic")
            || suffix.contains("live")
            || suffix.contains("remix")
            || suffix.contains("slowed")
            || suffix.contains("speed")
            || suffix.contains("deluxe")
            || suffix.contains("explicit")
            || suffix.contains("edit")
            || suffix.contains("version")
        {
            result.truncate(dash_pos);
        }
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find_yandex_track_id_for_lyrics(
    token: &str,
    artist: &str,
    title: &str,
    duration_seconds: u64,
) -> Option<String> {
    if token.trim().is_empty() {
        return None;
    }
    let artist_norm = normalize_lyrics_match_key(artist);
    let title_norm = normalize_lyrics_match_key(title);
    if artist_norm.is_empty() || title_norm.is_empty() {
        return None;
    }
    let query = format!("{} {}", artist, title);
    let tracks = search_yandex(token, &query).ok()?;
    let mut best_id: Option<String> = None;
    for track in tracks.iter().take(15) {
        let t_norm = normalize_lyrics_match_key(&track.title);
        if t_norm.is_empty() {
            continue;
        }
        if !lyrics_artist_matches(&track.artist, artist) {
            continue;
        }
        if !lyrics_tokens_match(&t_norm, &title_norm) {
            continue;
        }
        if duration_seconds > 0 && track.duration_seconds > 0 {
            if track.duration_seconds.abs_diff(duration_seconds) > 22 {
                continue;
            }
        }
        if t_norm == title_norm {
            return normalize_ym_track_id(&track.id);
        }
        if best_id.is_none() {
            best_id = normalize_ym_track_id(&track.id);
        }
    }
    best_id
}

fn encode_uri_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b => {
                out.push('%');
                out.push_str(&format!("{:02X}", b));
            }
        }
    }
    out
}

fn fetch_lyrics_ovh(
    client: &reqwest::blocking::Client,
    artist: &str,
    title: &str,
) -> Option<String> {
    let artist_trim = artist.trim();
    let title_trim = title.trim();
    if artist_trim.is_empty() || title_trim.is_empty() {
        return None;
    }
    let url = format!(
        "https://api.lyrics.ovh/v1/{}/{}",
        encode_uri_segment(artist_trim),
        encode_uri_segment(title_trim)
    );
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(5))
        .header("Accept", "application/json")
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    let lyrics = val.get("lyrics").and_then(|v| v.as_str())?.trim().to_string();
    if lyrics.is_empty() {
        None
    } else {
        Some(lyrics)
    }
}

fn genius_hit_matches(hit: &Value, artist_raw: &str, title_norm: &str) -> bool {
    let Some(res) = hit.get("result") else {
        return false;
    };
    let hit_title = res
        .get("title")
        .and_then(|v| v.as_str())
        .map(normalize_lyrics_match_key)
        .unwrap_or_default();
    let primary_artist = res
        .pointer("/primary_artist/name")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    let all_artists = res
        .get("artist_names")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if hit_title.is_empty() || (primary_artist.trim().is_empty() && all_artists.trim().is_empty()) {
        return false;
    }
    let title_ok = lyrics_tokens_match(&hit_title, title_norm);
    let artist_ok = (!primary_artist.trim().is_empty()
        && lyrics_artist_matches(primary_artist, artist_raw))
        || (!all_artists.trim().is_empty() && lyrics_artist_matches(all_artists, artist_raw));
    title_ok && artist_ok
}

fn fetch_genius_lyrics(client: &reqwest::blocking::Client, artist: &str, title: &str) -> Option<String> {
    let clean_title = clean_title_for_search(title);
    let artist_norm = normalize_lyrics_match_key(artist);
    let title_norm = normalize_lyrics_match_key(&clean_title);
    if artist_norm.is_empty() || title_norm.is_empty() {
        return None;
    }
    let ua = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

    let find_url_in_multi = |q: &str| -> Option<String> {
        let resp = client
            .get("https://genius.com/api/search/multi")
            .timeout(Duration::from_secs(5))
            .query(&[("q", q)])
            .header("User-Agent", ua)
            .header("Accept", "application/json")
            .send()
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let val: Value = resp.json().ok()?;
        let sections = val.get("response")?.get("sections")?.as_array()?;
        sections
            .iter()
            .find(|s| s.get("type").and_then(|t| t.as_str()) == Some("song"))
            .and_then(|s| s.get("hits")?.as_array())
            .and_then(|hits| hits.iter().find(|h| genius_hit_matches(h, artist, &title_norm)))
            .and_then(|hit| hit.get("result")?.get("url")?.as_str())
            .or_else(|| {
                sections
                    .iter()
                    .find(|s| s.get("type").and_then(|t| t.as_str()) == Some("top_hit"))
                    .and_then(|s| s.get("hits")?.as_array())
                    .and_then(|hits| {
                        hits.iter().find(|h| {
                            h.get("type").and_then(|t| t.as_str()) == Some("song")
                                && genius_hit_matches(h, artist, &title_norm)
                        })
                    })
                    .and_then(|hit| hit.get("result")?.get("url")?.as_str())
            })
            .map(|s| s.to_string())
    };

    let q_raw = format!("{} {}", artist, clean_title);
    let mut song_url_opt = find_url_in_multi(&q_raw);

    // Резерв 1: если название содержало омоглифы (kаk феназепаm), пробуем свёрнутый вариант
    if song_url_opt.is_none() {
        let folded_title = fold_mixed_script_homoglyphs(&clean_title);
        if folded_title != clean_title.to_lowercase() {
            song_url_opt = find_url_in_multi(&format!("{} {}", artist, folded_title));
        }
    }

    // Резерв 2: ищем песни по имени артиста через /api/search/song и матчим по омоглиф-нормализованному названию
    if song_url_opt.is_none() {
        if let Ok(resp) = client
            .get("https://genius.com/api/search/song")
            .timeout(Duration::from_secs(5))
            .query(&[("q", artist), ("per_page", "20")])
            .header("User-Agent", ua)
            .header("Accept", "application/json")
            .send()
        {
            if resp.status().is_success() {
                if let Ok(val) = resp.json::<Value>() {
                    if let Some(sections) = val.pointer("/response/sections").and_then(|v| v.as_array()) {
                        for sec in sections {
                            if let Some(hits) = sec.get("hits").and_then(|v| v.as_array()) {
                                if let Some(u) = hits
                                    .iter()
                                    .find(|h| genius_hit_matches(h, artist, &title_norm))
                                    .and_then(|h| h.pointer("/result/url").and_then(|v| v.as_str()))
                                {
                                    song_url_opt = Some(u.to_string());
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let song_url = song_url_opt?;
    let parsed_song_url = reqwest::Url::parse(&song_url).ok()?;
    let song_host = parsed_song_url.host_str().unwrap_or("").to_ascii_lowercase();
    if parsed_song_url.scheme() != "https" || (song_host != "genius.com" && !song_host.ends_with(".genius.com")) {
        return None;
    }

    let page_resp = client
        .get(&song_url)
        .timeout(Duration::from_secs(6))
        .header("User-Agent", ua)
        .header("Accept", "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8")
        .header("Accept-Language", "ru-RU,ru;q=0.9,en-US;q=0.8,en;q=0.7")
        .header("Referer", "https://genius.com/")
        .send()
        .ok()?;
    if !page_resp.status().is_success() {
        return None;
    }
    let page_html = page_resp.text().ok()?;

    let mut collected = String::new();
    let mut rest = page_html.as_str();
    loop {
        let pos = rest
            .find("data-lyrics-container=\"true\"")
            .or_else(|| rest.find("data-lyrics-container='true'"));
        let Some(pos) = pos else { break };
        let after_marker = &rest[pos..];
        let Some(gt_pos) = after_marker.find('>') else { break };
        let content_start = &after_marker[gt_pos + 1..];

        let mut depth = 1_i32;
        let mut idx = 0_usize;
        let mut end_idx = content_start.len();

        while idx < content_start.len() && depth > 0 {
            let next_open = content_start[idx..].find("<div").map(|p| idx + p);
            let next_close = content_start[idx..].find("</div>").map(|p| idx + p);
            match (next_open, next_close) {
                (Some(o), Some(c)) if o < c => {
                    depth += 1;
                    idx = o + 4;
                }
                (_, Some(c)) => {
                    depth -= 1;
                    if depth == 0 {
                        end_idx = c;
                        break;
                    }
                    idx = c + 6;
                }
                _ => break,
            }
        }

        let mut chunk = content_start[..end_idx].to_string();
        // Вырезаем служебные блоки Genius (<div data-exclude-from-selection="true">...</div> и др. теги с этим атрибутом)
        while let Some(ex_pos) = chunk
            .find("data-exclude-from-selection=\"true\"")
            .or_else(|| chunk.find("data-exclude-from-selection='true'"))
        {
            let tag_open = chunk[..ex_pos].rfind('<').unwrap_or(ex_pos);
            let Some(gt) = chunk[ex_pos..].find('>') else { break };
            let tag_header = &chunk[tag_open..ex_pos + gt + 1];
            let tag_name = tag_header
                .trim_start_matches('<')
                .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase();
            let inner_start = ex_pos + gt + 1;
            if tag_header.ends_with("/>") || tag_name.is_empty() {
                chunk.replace_range(tag_open..inner_start, "");
                continue;
            }
            let open_pat = format!("<{}", tag_name);
            let close_pat = format!("</{}>", tag_name);
            let mut ex_depth = 1_i32;
            let mut ex_idx = inner_start;
            let mut ex_end = inner_start;
            while ex_idx < chunk.len() && ex_depth > 0 {
                let no = chunk[ex_idx..].find(&open_pat).map(|p| ex_idx + p);
                let nc = chunk[ex_idx..].find(&close_pat).map(|p| ex_idx + p);
                match (no, nc) {
                    (Some(o), Some(c)) if o < c => {
                        let next_ch = chunk.as_bytes().get(o + open_pat.len()).copied();
                        if matches!(next_ch, Some(b' ' | b'>' | b'/' | b'\t' | b'\n' | b'\r')) {
                            ex_depth += 1;
                        }
                        ex_idx = o + open_pat.len();
                    }
                    (_, Some(c)) => {
                        ex_depth -= 1;
                        if ex_depth == 0 {
                            ex_end = c + close_pat.len();
                            break;
                        }
                        ex_idx = c + close_pat.len();
                    }
                    _ => break,
                }
            }
            chunk.replace_range(tag_open..ex_end, "");
        }
        let clean = strip_html_tags(&chunk);
        if !clean.trim().is_empty() {
            if !collected.is_empty() {
                collected.push('\n');
            }
            collected.push_str(clean.trim());
        }
        rest = &content_start[end_idx..];
    }

    let trimmed = collected.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

fn lyrics_artist_matches(candidate_raw: &str, expected_raw: &str) -> bool {
    let split_parts = |s: &str| -> Vec<String> {
        let mut work = s.to_lowercase().replace('ё', "е");
        for sep in [" feat. ", " feat ", " ft. ", " ft ", " & ", " x ", " × ", ";", "/"] {
            work = work.replace(sep, ",");
        }
        work.split(',')
            .map(normalize_lyrics_match_key)
            .filter(|p| !p.is_empty())
            .collect()
    };
    let cand_parts = split_parts(candidate_raw);
    let exp_parts = split_parts(expected_raw);
    if cand_parts.is_empty() || exp_parts.is_empty() {
        return false;
    }
    for ep in &exp_parts {
        for cp in &cand_parts {
            if ep == cp {
                return true;
            }
        }
    }
    false
}

/// Строгое пословное сравнение названий треков (без ложных подстрок вроде "face" == "faceoff" или "лабиринт" == "лабиринт зеркал").
fn lyrics_tokens_match(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a == b {
        return true;
    }
    let words_a: Vec<&str> = a.split_whitespace().collect();
    let words_b: Vec<&str> = b.split_whitespace().collect();
    if words_a.is_empty() || words_b.is_empty() {
        return false;
    }
    // Если одно название состоит из 1 слова ("лабиринт"), а другое из 2+ ("лабиринт зеркал") — это РАЗНЫЕ песни!
    if words_a.len() == 1 || words_b.len() == 1 {
        return words_a == words_b;
    }
    let set_a: HashSet<&str> = words_a.into_iter().collect();
    let set_b: HashSet<&str> = words_b.into_iter().collect();
    let inter = set_a.intersection(&set_b).count();
    let max_len = set_a.len().max(set_b.len());
    inter * 4 >= max_len * 3
}

fn count_synced_lrc_lines(lrc: &str) -> usize {
    lrc.lines()
        .filter(|line| {
            let trimmed = line.trim();
            trimmed.starts_with('[')
                && trimmed.contains(']')
                && trimmed.chars().nth(1).map(|c| c.is_ascii_digit()).unwrap_or(false)
                && trimmed
                    .split(']')
                    .last()
                    .map(|t| !t.trim().is_empty())
                    .unwrap_or(false)
        })
        .count()
}

fn format_ms_to_lrc_ts(ms: u64) -> String {
    let mins = ms / 60000;
    let secs = (ms % 60000) / 1000;
    let centis = (ms % 1000) / 10;
    format!("{:02}:{:02}.{:02}", mins, secs, centis)
}

fn convert_netease_yrc_to_enhanced_lrc(raw_yrc: &str) -> Option<String> {
    let mut lines_out = Vec::new();
    for line in raw_yrc.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('[') {
            continue;
        }
        let Some(close_bracket) = trimmed.find(']') else {
            continue;
        };
        let header = &trimmed[1..close_bracket];
        let mut parts = header.split(',');
        let Ok(line_start_ms) = parts.next().unwrap_or("").trim().parse::<u64>() else {
            continue;
        };
        let rest = &trimmed[close_bracket + 1..];
        let mut cursor = 0usize;
        let mut built = format!("[{}]", format_ms_to_lrc_ts(line_start_ms));
        let mut has_words = false;

        while let Some(rel_open) = rest[cursor..].find('(') {
            let open = cursor + rel_open;
            let Some(rel_close) = rest[open..].find(')') else {
                break;
            };
            let close = open + rel_close;
            let meta = &rest[open + 1..close];
            let mut mparts = meta.split(',');
            let Ok(word_start_ms) = mparts.next().unwrap_or("").trim().parse::<u64>() else {
                cursor = close + 1;
                continue;
            };
            let after = &rest[close + 1..];
            let next_open = after.find('(').unwrap_or(after.len());
            let word_text = &after[..next_open];
            if !word_text.is_empty() {
                built.push('<');
                built.push_str(&format_ms_to_lrc_ts(word_start_ms));
                built.push('>');
                built.push_str(word_text);
                if !word_text.trim().is_empty() {
                    has_words = true;
                }
            }
            cursor = close + 1 + next_open;
        }

        if has_words {
            lines_out.push(built);
        }
    }

    if lines_out.len() >= 4 {
        Some(lines_out.join("\n"))
    } else {
        None
    }
}

fn fetch_netease_lyrics(
    client: &reqwest::blocking::Client,
    artist: &str,
    title: &str,
    duration_seconds: u64,
) -> Option<TrackLyrics> {
    let title_norm = normalize_lyrics_match_key(title);
    let artist_norm = normalize_lyrics_match_key(artist);
    if title_norm.is_empty() || artist_norm.is_empty() {
        return None;
    }
    let q = format!("{} {}", artist.trim(), title.trim());
    let resp = client
        .get("https://music.163.com/api/search/get/web")
        .timeout(Duration::from_secs(5))
        .query(&[("s", q.as_str()), ("type", "1"), ("limit", "6")])
        .header("Referer", "https://music.163.com/")
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    let songs = val.pointer("/result/songs")?.as_array()?;
    let matched_id = songs.iter().find_map(|song| {
        let s_name = song.get("name").and_then(|v| v.as_str()).map(normalize_lyrics_match_key).unwrap_or_default();
        if !lyrics_tokens_match(&s_name, &title_norm) {
            return None;
        }
        let dur_ms = song.get("duration").and_then(|v| v.as_u64()).unwrap_or(0);
        if duration_seconds > 0 && dur_ms > 0 {
            let dur_s = dur_ms / 1000;
            if (dur_s as i64 - duration_seconds as i64).abs() > 18 {
                return None;
            }
        }
        let artists_ok = song
            .get("artists")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter().any(|a| {
                    a.get("name")
                        .and_then(|v| v.as_str())
                        .map(|an| lyrics_artist_matches(an, artist))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        if artists_ok {
            song.get("id").and_then(|v| v.as_u64())
        } else {
            None
        }
    })?;

    let lrc_resp = client
        .get("https://music.163.com/api/song/lyric")
        .timeout(Duration::from_secs(5))
        .query(&[
            ("id", matched_id.to_string().as_str()),
            ("lv", "1"),
            ("kv", "1"),
            ("tv", "-1"),
            ("yv", "1"),
        ])
        .header("Referer", "https://music.163.com/")
        .send()
        .ok()?;
    if !lrc_resp.status().is_success() {
        return None;
    }
    let lrc_val: Value = lrc_resp.json().ok()?;
    if let Some(raw_yrc) = lrc_val
        .pointer("/yrc/lyric")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(enhanced) = convert_netease_yrc_to_enhanced_lrc(raw_yrc) {
            return Some(TrackLyrics {
                synced_lyrics: Some(enhanced),
                plain_lyrics: None,
                instrumental: false,
            });
        }
    }
    let raw_lrc = lrc_val
        .pointer("/lrc/lyric")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let line_count = count_synced_lrc_lines(raw_lrc);
    if line_count >= 4 {
        Some(TrackLyrics {
            synced_lyrics: Some(raw_lrc.to_string()),
            plain_lyrics: None,
            instrumental: false,
        })
    } else if raw_lrc.len() > 40 && !raw_lrc.contains('[') {
        Some(TrackLyrics {
            synced_lyrics: None,
            plain_lyrics: Some(raw_lrc.to_string()),
            instrumental: false,
        })
    } else {
        None
    }
}

pub fn fetch_lyrics(
    track_id: Option<&str>,
    yandex_token: &str,
    title: &str,
    artist: &str,
    album: &str,
    duration_seconds: u64,
) -> Result<TrackLyrics, String> {
    let client_arc = shared_http_client();
    let client = client_arc.as_ref();

    let raw_title = title.trim();
    let cleaned_title = clean_title_for_search(raw_title);
    let effective_title = if cleaned_title.is_empty() {
        raw_title
    } else {
        cleaned_title.as_str()
    };
    let primary_artist = extract_primary_artist(artist);
    let effective_artist = if primary_artist.is_empty() {
        artist.trim()
    } else {
        primary_artist
    };

    // 1. Приоритет №1: Яндекс Музыка (прямой ID или поиск по каталогу ЯМ при наличии токена)
    let mut yandex_plain_fallback: Option<String> = None;
    let direct_ym_id = track_id.and_then(|id| {
        let trimmed = id.trim();
        if trimmed.starts_with("ym-") || trimmed.starts_with("ym://") {
            normalize_ym_track_id(trimmed)
        } else {
            None
        }
    });
    if let Some(ref ym_id) = direct_ym_id {
        if let Some((synced, plain)) = fetch_yandex_lyrics(client, yandex_token, ym_id) {
            if synced.is_some() {
                return Ok(TrackLyrics {
                    synced_lyrics: synced,
                    plain_lyrics: plain,
                    instrumental: false,
                });
            }
            if plain.is_some() {
                yandex_plain_fallback = plain;
            }
        }
    }
    if !yandex_token.trim().is_empty() && yandex_plain_fallback.is_none() {
        let found_ym_id =
            find_yandex_track_id_for_lyrics(yandex_token, effective_artist, effective_title, duration_seconds)
                .or_else(|| {
                    if effective_title != raw_title || effective_artist != artist.trim() {
                        find_yandex_track_id_for_lyrics(yandex_token, artist.trim(), raw_title, duration_seconds)
                    } else {
                        None
                    }
                });
        if let Some(ym_id) = found_ym_id {
            if direct_ym_id.as_deref() != Some(ym_id.as_str()) {
                if let Some((synced, plain)) = fetch_yandex_lyrics(client, yandex_token, &ym_id) {
                    if synced.is_some() {
                        return Ok(TrackLyrics {
                            synced_lyrics: synced,
                            plain_lyrics: plain,
                            instrumental: false,
                        });
                    }
                    if plain.is_some() {
                        yandex_plain_fallback = plain;
                    }
                }
            }
        }
    }

    // 2. Затем лёгкий JSON API LRCLIB (~2 КБ, отдаёт синхронизированный LRC с таймкодами)
    let title_norm = normalize_lyrics_match_key(effective_title);
    let artist_norm = normalize_lyrics_match_key(effective_artist);

    let extract_lrclib_lyrics = |val: &Value| -> Option<TrackLyrics> {
        let synced = val
            .get("syncedLyrics")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && count_synced_lrc_lines(s) >= 2);
        let plain = val
            .get("plainLyrics")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        if synced.is_some() || plain.is_some() {
            return Some(TrackLyrics {
                synced_lyrics: synced,
                plain_lyrics: plain,
                instrumental: false,
            });
        }
        None
    };

    let score_lrclib_candidate = |val: &Value, check_duration: bool| -> Option<i64> {
        let tr = val
            .get("trackName")
            .and_then(|v| v.as_str())
            .map(normalize_lyrics_match_key)
            .unwrap_or_default();
        let ar_raw = val
            .get("artistName")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let ar = normalize_lyrics_match_key(ar_raw);

        // Требуем строгого совпадения И названия, И исполнителя (без подмен вроде FaceOFF вместо FACE)
        if !lyrics_tokens_match(&tr, &title_norm)
            || !lyrics_artist_matches(ar_raw, effective_artist)
        {
            return None;
        }

        let mut score: i64 = 0;
        if tr == title_norm {
            score += 50;
        }
        if ar == artist_norm {
            score += 50;
        }

        if duration_seconds > 0 {
            if let Some(d) = val.get("duration").and_then(|v| v.as_f64()) {
                let diff = (d - duration_seconds as f64).abs();
                if check_duration && diff > 12.0 {
                    return None;
                }
                if diff <= 2.5 {
                    score += 70;
                } else if diff <= 5.0 {
                    score += 35;
                } else if diff <= 12.0 {
                    score += 10;
                } else {
                    score -= 40;
                }
            }
        }

        let synced_lines = val
            .get("syncedLyrics")
            .and_then(|v| v.as_str())
            .map(count_synced_lrc_lines)
            .unwrap_or(0);
        let has_plain = val
            .get("plainLyrics")
            .and_then(|v| v.as_str())
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);

        let low = val
            .get("syncedLyrics")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_lowercase();
        if ["muzmo", "drivemusic", "zaycev", "mp3cut", "uzden"]
            .iter()
            .any(|w| low.contains(w))
        {
            score -= 120;
        }
        if low.matches('<').count() > 8 {
            score += 40;
        }
        if synced_lines >= 28 {
            score += 115;
        } else if synced_lines >= 16 {
            score += 85;
        } else if synced_lines >= 8 {
            score += 45;
        } else if synced_lines >= 2 {
            score += 10;
        } else if has_plain {
            score += 10;
        } else {
            return None;
        }

        Some(score)
    };

    let mut lrclib_instrumental = false;
    let get_url = format!("{}/get", LRCLIB_API);
    let mut req = client
        .get(&get_url)
        .timeout(Duration::from_secs(5))
        .query(&[
            ("track_name", effective_title),
            ("artist_name", effective_artist),
        ]);

    if !album.trim().is_empty() && album != "Яндекс Музыка" && album != "Локальная медиатека" {
        req = req.query(&[("album_name", album.trim())]);
    }
    if duration_seconds > 0 {
        req = req.query(&[("duration", duration_seconds.to_string().as_str())]);
    }

    let mut lrclib_plain_fallback: Option<String> = None;

    if let Ok(resp) = req.send() {
        if resp.status().is_success() {
            if let Ok(val) = resp.json::<Value>() {
                if score_lrclib_candidate(&val, true).is_some() {
                    if let Some(lyrics) = extract_lrclib_lyrics(&val) {
                        if lyrics.synced_lyrics.is_some() {
                            return Ok(TrackLyrics {
                                synced_lyrics: lyrics.synced_lyrics,
                                plain_lyrics: lyrics.plain_lyrics.or(yandex_plain_fallback),
                                instrumental: false,
                            });
                        }
                        if lrclib_plain_fallback.is_none() {
                            lrclib_plain_fallback = lyrics.plain_lyrics;
                        }
                    }
                }
                if val.get("instrumental").and_then(|v| v.as_bool()).unwrap_or(false) {
                    lrclib_instrumental = true;
                }
            }
        }
    }

    let search_url = format!("{}/search", LRCLIB_API);
    let mut search_queries: Vec<Vec<(&str, String)>> = vec![
        vec![
            ("track_name", effective_title.to_string()),
            ("artist_name", effective_artist.to_string()),
        ],
        vec![("q", format!("{} {}", effective_artist, effective_title))],
    ];
    if raw_title != effective_title {
        search_queries.push(vec![("q", format!("{} {}", effective_artist, raw_title))]);
    }

    let pick_lrclib_best = |arr: &[Value], check_duration: bool| -> Option<TrackLyrics> {
        arr.iter()
            .filter_map(|item| {
                let sc = score_lrclib_candidate(item, check_duration)?;
                let lyr = extract_lrclib_lyrics(item)?;
                Some((sc, lyr))
            })
            .max_by_key(|(sc, _)| *sc)
            .map(|(_, lyr)| lyr)
    };

    for params in search_queries {
        if let Ok(resp) = client
            .get(&search_url)
            .timeout(Duration::from_secs(5))
            .query(&params)
            .send()
        {
            if !resp.status().is_success() {
                continue;
            }
            if let Ok(Value::Array(arr)) = resp.json::<Value>() {
                if let Some(lyrics) = pick_lrclib_best(&arr, true) {
                    if lyrics.synced_lyrics.is_some() {
                        return Ok(TrackLyrics {
                            synced_lyrics: lyrics.synced_lyrics,
                            plain_lyrics: lyrics.plain_lyrics.or(yandex_plain_fallback),
                            instrumental: false,
                        });
                    }
                    if lrclib_plain_fallback.is_none() {
                        lrclib_plain_fallback = lyrics.plain_lyrics;
                    }
                } else if let Some(lyrics) = pick_lrclib_best(&arr, false) {
                    if lrclib_plain_fallback.is_none() {
                        lrclib_plain_fallback = lyrics.plain_lyrics;
                    }
                }
            }
        }
    }

    // 3. Fallback: NetEase (синхронизированные LRC и пословные YRC для мировых/электронных треков)
    if let Some(ne_lyrics) = fetch_netease_lyrics(client, effective_artist, effective_title, duration_seconds) {
        if ne_lyrics.synced_lyrics.is_some() {
            return Ok(TrackLyrics {
                synced_lyrics: ne_lyrics.synced_lyrics,
                plain_lyrics: ne_lyrics.plain_lyrics.or(yandex_plain_fallback).or(lrclib_plain_fallback),
                instrumental: false,
            });
        }
        if lrclib_plain_fallback.is_none() {
            lrclib_plain_fallback = ne_lyrics.plain_lyrics;
        }
    }

    // 4. Если синхронизированный текст нигде не найден — возвращаем обычный текст Яндекса / LRCLIB / NetEase
    if let Some(plain) = yandex_plain_fallback.or(lrclib_plain_fallback) {
        return Ok(TrackLyrics {
            synced_lyrics: None,
            plain_lyrics: Some(plain),
            instrumental: false,
        });
    }

    // 4. Fallback: Genius (текст без служебной шапки)
    if let Some(genius_lyrics) = fetch_genius_lyrics(client, effective_artist, effective_title).or_else(|| {
        if effective_artist != artist.trim() || effective_title != raw_title {
            fetch_genius_lyrics(client, artist.trim(), raw_title)
        } else {
            None
        }
    }) {
        return Ok(TrackLyrics {
            synced_lyrics: None,
            plain_lyrics: Some(genius_lyrics),
            instrumental: false,
        });
    }

    // 5. Fallback: lyrics.ovh
    if let Some(ovh_lyrics) = fetch_lyrics_ovh(client, effective_artist, effective_title).or_else(|| {
        if effective_artist != artist.trim() || effective_title != raw_title {
            fetch_lyrics_ovh(client, artist.trim(), raw_title)
        } else {
            None
        }
    }) {
        return Ok(TrackLyrics {
            synced_lyrics: None,
            plain_lyrics: Some(ovh_lyrics),
            instrumental: false,
        });
    }

    Ok(TrackLyrics {
        synced_lyrics: None,
        plain_lyrics: None,
        instrumental: lrclib_instrumental,
    })
}

fn normalize_ym_track_id(raw: &str) -> Option<String> {
    let clean = raw
        .trim()
        .trim_start_matches("ym-")
        .trim_start_matches("ym://");
    let base = clean.split(':').next().unwrap_or(clean).trim();
    if base.is_empty() {
        None
    } else {
        Some(base.to_string())
    }
}

fn json_id_to_string(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        return normalize_ym_track_id(s);
    } else if let Some(n) = v.as_i64() {
        return Some(n.to_string());
    } else if let Some(n) = v.as_u64() {
        return Some(n.to_string());
    }
    None
}

fn push_ym_liked_entries_from_array(
    arr: &[Value],
    entries: &mut Vec<(String, Option<i64>)>,
    seen: &mut std::collections::HashSet<String>,
) {
    for entry in arr {
        let id_opt = entry
            .pointer("/track/id")
            .and_then(json_id_to_string)
            .or_else(|| entry.get("id").and_then(json_id_to_string));
        if let Some(id) = id_opt {
            if seen.insert(id.clone()) {
                let ts_ms = entry
                    .get("timestamp")
                    .and_then(|v| v.as_str())
                    .and_then(parse_iso8601_to_unix_ms);
                entries.push((id, ts_ms));
            }
        }
    }
}

pub fn fetch_yandex_liked_tracks(token: &str) -> Result<Vec<(String, Option<i64>)>, String> {
    let uid = get_yandex_account_uid(token)?;
    let client = ym_client(token)?;

    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut last_err: Option<String> = None;
    let mut liked_playlist_uuid: Option<String> = None;

    // 1. Основной эндпоинт лайков библиотеки (/users/{uid}/likes/tracks)
    let likes_urls = [
        format!("{}/users/{}/likes/tracks", YM_API, uid),
        format!("{}/users/{}/likes/tracks?if-modified-since-revision=0", YM_API, uid),
    ];
    for likes_url in &likes_urls {
        match send_json(client.get(likes_url).timeout(Duration::from_secs(30))) {
            Ok(resp) => {
                if liked_playlist_uuid.is_none() {
                    liked_playlist_uuid = resp
                        .pointer("/result/library/playlistUuid")
                        .or_else(|| resp.pointer("/result/playlistUuid"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty());
                }
                if let Some(arr) = resp
                    .pointer("/result/library/tracks")
                    .or_else(|| resp.pointer("/result/tracks"))
                    .or_else(|| resp.get("result"))
                    .and_then(|v| v.as_array())
                {
                    push_ym_liked_entries_from_array(arr, &mut entries, &mut seen);
                }
                if !entries.is_empty() {
                    break;
                }
            }
            Err(e) => {
                last_err = Some(e);
            }
        }
    }

    // 2. Системный плейлист "Мне нравится" (kind = 3)
    if entries.is_empty() {
        let fav_pl_url = format!("{}/users/{}/playlists/3", YM_API, uid);
        match send_json(client.get(&fav_pl_url).timeout(Duration::from_secs(30))) {
            Ok(pl_resp) => {
                if let Some(arr) = pl_resp.pointer("/result/tracks").and_then(|v| v.as_array()) {
                    push_ym_liked_entries_from_array(arr, &mut entries, &mut seen);
                }
            }
            Err(e) => {
                if last_err.is_none() {
                    last_err = Some(e);
                }
            }
        }
    }

    // 3. Новый UUID-формат плейлиста "Мне нравится" (например, lk.<uuid>)
    if entries.is_empty() {
        if let Some(uuid) = liked_playlist_uuid {
            let uuid_url = format!("{}/playlist/{}", YM_API, uuid);
            if let Ok(pl_resp) = send_json(client.get(&uuid_url).timeout(Duration::from_secs(30))) {
                if let Some(arr) = pl_resp.pointer("/result/tracks").and_then(|v| v.as_array()) {
                    push_ym_liked_entries_from_array(arr, &mut entries, &mut seen);
                }
            }
        }
    }

    if entries.is_empty() {
        if let Some(err) = last_err {
            return Err(format!("Не удалось загрузить «Мне нравится»: {}", err));
        }
    }

    Ok(entries)
}

pub fn fetch_yandex_user_playlists(token: &str) -> Result<Vec<(String, Vec<String>)>, String> {
    let uid = get_yandex_account_uid(token)?;
    let client = ym_client(token)?;
    let list_url = format!("{}/users/{}/playlists/list", YM_API, uid);
    let list_resp = send_json(client.get(&list_url).timeout(Duration::from_secs(30)))?;

    let mut result = Vec::new();
    let Some(items) = list_resp.get("result").and_then(|v| v.as_array()) else {
        return Ok(result);
    };

    for pl in items {
        let Some(kind) = pl.get("kind").and_then(|v| v.as_i64()) else {
            continue;
        };
        let title = pl
            .get("title")
            .and_then(|v| v.as_str())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format!("Плейлист {}", kind));

        let detail_url = format!("{}/users/{}/playlists/{}", YM_API, uid, kind);
        let Ok(detail_resp) = send_json(client.get(&detail_url).timeout(Duration::from_secs(30))) else {
            continue;
        };

        let track_ids: Vec<String> = detail_resp
            .pointer("/result/tracks")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|entry| {
                        entry
                            .pointer("/track/id")
                            .and_then(json_id_to_string)
                            .or_else(|| entry.get("id").and_then(json_id_to_string))
                    })
                    .collect()
            })
            .unwrap_or_default();

        if !track_ids.is_empty() {
            result.push((title, track_ids));
        }
    }

    Ok(result)
}

pub fn resolve_yandex_tracks_batched(token: &str, track_ids: &[String]) -> Result<Vec<TrackItem>, String> {
    let mut resolved = Vec::new();
    for chunk in track_ids.chunks(50) {
        if let Ok(batch) = resolve_yandex_tracks(token, chunk) {
            resolved.extend(batch);
            continue;
        }
        // Если один из треков в пачке битый/удалённый — догружаем мелкими пачками по 10, затем по 1
        for small in chunk.chunks(10) {
            if let Ok(batch) = resolve_yandex_tracks(token, small) {
                resolved.extend(batch);
                continue;
            }
            for single in small {
                if let Ok(one) = resolve_yandex_tracks(token, std::slice::from_ref(single)) {
                    resolved.extend(one);
                }
            }
        }
    }
    Ok(resolved)
}

#[cfg(test)]
mod wave_mapping_tests {
    use super::*;
    use serde_json::json;

    fn make_track(id: &str, artist: &str, title: &str) -> TrackItem {
        TrackItem {
            id: id.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: "Test Album".to_string(),
            duration_seconds: 180,
            source_type: "yandex".to_string(),
            audio_url: format!("ym://{}", id.trim_start_matches("ym-")),
            cover_url: None,
            is_favorite: false,
            favorited_at: None,
            artist_id: None,
            origin_source: None,
            is_explicit: false,
        }
    }

    #[test]
    fn test_resolve_wave_station_all_genres_and_languages() {
        // Хип-хоп / рэп
        assert_eq!(resolve_wave_station(Some("Хип-хоп"), None), "genre:rap");
        assert_eq!(resolve_wave_station(Some("Хип-хоп"), Some("Любой")), "genre:rap");
        assert_eq!(resolve_wave_station(Some("рэп"), None), "genre:rap");
        assert_eq!(resolve_wave_station(Some("Хип-хоп"), Some("Русский")), "genre:rusrap");
        assert_eq!(resolve_wave_station(Some("рэп"), Some("ru")), "genre:rusrap");
        assert_eq!(resolve_wave_station(Some("Хип-хоп"), Some("Английский")), "genre:foreignrap");
        assert_eq!(resolve_wave_station(Some("рэп"), Some("en")), "genre:foreignrap");

        // Рок (Any/None MUST be genre:allrock, NOT foreign-only genre:rock!)
        assert_eq!(resolve_wave_station(Some("Рок"), None), "genre:allrock");
        assert_eq!(resolve_wave_station(Some("Рок"), Some("Любой")), "genre:allrock");
        assert_eq!(resolve_wave_station(Some("Рок"), Some("Русский")), "genre:rusrock");
        assert_eq!(resolve_wave_station(Some("Рок"), Some("Английский")), "genre:rock");

        // Электроника
        assert_eq!(resolve_wave_station(Some("Электроника"), None), "genre:electronics");
        assert_eq!(resolve_wave_station(Some("Электроника"), Some("Русский")), "genre:electronics");

        // Инди
        assert_eq!(resolve_wave_station(Some("Инди"), None), "genre:indie");
        assert_eq!(resolve_wave_station(Some("Инди"), Some("Английский")), "genre:indie");
        assert_eq!(resolve_wave_station(Some("Инди"), Some("Русский")), "genre:local-indie");

        // Лоу-фай & Акустика (NEVER genre:folk!)
        assert_eq!(resolve_wave_station(Some("Лоу-фай"), None), "micro-genre:lofi-hip-hop");
        assert_eq!(resolve_wave_station(Some("Акустика"), None), "micro-genre:acoustic");
        assert_ne!(resolve_wave_station(Some("Акустика"), None), "genre:folk");

        // Поп
        assert_eq!(resolve_wave_station(Some("Поп"), None), "genre:pop");
        assert_eq!(resolve_wave_station(Some("Поп"), Some("Английский")), "genre:pop");
        assert_eq!(resolve_wave_station(Some("Поп"), Some("Русский")), "genre:ruspop");

        // Subgenres & remaining genres
        assert_eq!(resolve_wave_station(Some("R'n'B"), None), "genre:rnb");
        assert_eq!(resolve_wave_station(Some("rnb"), None), "genre:rnb");
        assert_eq!(resolve_wave_station(Some("рнб"), None), "genre:rnb");
        assert_eq!(resolve_wave_station(Some("Джаз"), None), "genre:jazz");
        assert_eq!(resolve_wave_station(Some("jazz"), None), "genre:jazz");
        assert_eq!(resolve_wave_station(Some("Фонк"), None), "genre:phonkgenre");
        assert_eq!(resolve_wave_station(Some("phonk"), None), "genre:phonkgenre");
        assert_eq!(resolve_wave_station(Some("Бибоп"), None), "genre:bebopgenre");
        assert_eq!(resolve_wave_station(Some("bebop"), None), "genre:bebopgenre");
        assert_eq!(resolve_wave_station(Some("Биг-бит"), None), "micro-genre:big-beat");
        assert_eq!(resolve_wave_station(Some("big-beat"), None), "micro-genre:big-beat");
        assert_eq!(resolve_wave_station(Some("Битпоп"), None), "micro-genre:bitpop");
        assert_eq!(resolve_wave_station(Some("bitpop"), None), "micro-genre:bitpop");
        assert_eq!(resolve_wave_station(Some("Синтвейв"), None), "micro-genre:synthwave");
        assert_eq!(resolve_wave_station(Some("Ночной вайб"), None), "micro-genre:synthwave");
        assert_eq!(resolve_wave_station(Some("synthwave"), None), "micro-genre:synthwave");
        assert_eq!(resolve_wave_station(Some("Метал"), None), "genre:metal");
        assert_eq!(resolve_wave_station(Some("metal"), None), "genre:metal");
        assert_eq!(resolve_wave_station(Some("Классика"), None), "genre:classicalmusic");
        assert_eq!(resolve_wave_station(Some("classical"), None), "genre:classicalmusic");
        assert_eq!(resolve_wave_station(Some("Шансон"), None), "genre:shanson");
        assert_eq!(resolve_wave_station(Some("shanson"), None), "genre:shanson");
        assert_eq!(resolve_wave_station(None, None), "user:onyourwave");
    }

    #[test]
    fn test_resolve_wave_primary_station_moods_and_activities() {
        // Activities (when genre is None)
        assert_eq!(
            resolve_wave_primary_station(None, None, Some("Для фокуса"), None),
            "activity:study-background"
        );
        assert_eq!(
            resolve_wave_primary_station(None, None, Some("Для кода"), None),
            "activity:work-background"
        );
        assert_eq!(
            resolve_wave_primary_station(None, None, Some("В дорогу"), None),
            "activity:road-trip"
        );
        assert_eq!(
            resolve_wave_primary_station(None, None, Some("Тренировка"), None),
            "activity:workout"
        );
        assert_eq!(
            resolve_wave_primary_station(None, None, Some("Вечерний чилл"), None),
            "mood:relaxed"
        );
        assert_eq!(
            resolve_wave_primary_station(None, None, Some("Ночью"), None),
            "activity:fall-asleep"
        );

        // Moods (when genre and activity are None)
        assert_eq!(
            resolve_wave_primary_station(None, Some("Мрачное"), None, None),
            "mood:dark"
        );
        assert_eq!(
            resolve_wave_primary_station(None, Some("Романтичное"), None, None),
            "activity:beloved"
        );
        assert_eq!(
            resolve_wave_primary_station(None, Some("Бодрое"), None, None),
            "mood:energetic"
        );
        assert_eq!(
            resolve_wave_primary_station(None, Some("Весёлое"), None, None),
            "mood:happy"
        );
        assert_eq!(
            resolve_wave_primary_station(None, Some("Спокойное"), None, None),
            "mood:calm"
        );
        assert_eq!(
            resolve_wave_primary_station(None, Some("Грустное"), None, None),
            "mood:sad"
        );

        // Precedence: genre > activity > mood > user:onyourwave
        assert_eq!(
            resolve_wave_primary_station(Some("Фонк"), Some("Мрачное"), Some("Тренировка"), None),
            "genre:phonkgenre"
        );
        assert_eq!(
            resolve_wave_primary_station(None, Some("Спокойное"), Some("Для кода"), None),
            "activity:work-background"
        );
        assert_eq!(
            resolve_wave_primary_station(None, None, None, None),
            "user:onyourwave"
        );
    }

    #[test]
    fn test_fallback_wave_stations_chains() {
        assert_eq!(
            fallback_wave_stations("micro-genre:lofi-hip-hop", Some("Лоу-фай"), None),
            vec!["genre:lounge", "user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("micro-genre:acoustic", Some("Акустика"), None),
            vec!["genre:folkgenre", "user:onyourwave"]
        );
        assert!(
            !fallback_wave_stations("micro-genre:acoustic", Some("Акустика"), None)
                .contains(&"genre:folk"),
            "Acoustic fallback must NEVER use genre:folk (World Music)!"
        );
        assert_eq!(
            fallback_wave_stations("genre:phonkgenre", Some("Фонк"), None),
            vec!["genre:rap", "user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("genre:bebopgenre", Some("Бибоп"), None),
            vec!["genre:jazz", "user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("micro-genre:big-beat", Some("Биг-бит"), None),
            vec!["genre:electronics", "user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("micro-genre:bitpop", Some("Битпоп"), None),
            vec!["genre:electronics", "user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("micro-genre:synthwave", Some("Синтвейв"), None),
            vec!["genre:electronics", "user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("genre:local-indie", Some("Инди"), Some("Русский")),
            vec!["genre:indie", "user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("genre:ruspop", Some("Поп"), Some("Русский")),
            vec!["genre:pop", "user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("activity:road-trip", None, None),
            vec!["activity:driving", "user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("genre:metal", Some("Метал"), None),
            vec!["user:onyourwave"]
        );
        assert_eq!(
            fallback_wave_stations("user:onyourwave", None, None),
            Vec::<&str>::new()
        );
        // Never repeats primary in fallback chain
        for st in [
            "micro-genre:lofi-hip-hop",
            "micro-genre:acoustic",
            "genre:phonkgenre",
            "genre:bebopgenre",
            "micro-genre:big-beat",
            "micro-genre:bitpop",
            "micro-genre:synthwave",
            "genre:local-indie",
            "genre:ruspop",
            "activity:road-trip",
            "genre:allrock",
            "user:onyourwave",
        ] {
            assert!(!fallback_wave_stations(st, None, None).contains(&st));
        }
    }

    #[test]
    fn test_all_16_search_orbs_and_modal_options_valid_and_no_http400_seeds() {
        let modal_moods: &[Option<&str>] = &[
            None,
            Some("Спокойное"),
            Some("Бодрое"),
            Some("Грустное"),
            Some("Весёлое"),
            Some("Мрачное"),
            Some("Романтичное"),
        ];
        let modal_activities: &[Option<&str>] = &[
            None,
            Some("Для фокуса"),
            Some("В дорогу"),
            Some("Тренировка"),
            Some("Вечерний чилл"),
            Some("Ночью"),
            Some("Для кода"),
        ];
        let modal_characters: &[Option<&str>] = &[
            None,
            Some("Любимое"),
            Some("Незнакомое"),
            Some("Популярное"),
            Some("Новинки"),
        ];
        let modal_genres: &[Option<&str>] = &[
            None,
            Some("Рок"),
            Some("Инди"),
            Some("Электроника"),
            Some("Хип-хоп"),
            Some("Лоу-фай"),
            Some("Акустика"),
        ];
        let modal_languages: &[Option<&str>] = &[
            None,
            Some("Русский"),
            Some("Английский"),
            Some("Без слов"),
            Some("Любой"),
        ];

        // All 16 search orbs (both by direct orb title and by orb wave_genre/wave_mood)
        let search_orbs: &[(&str, Option<&str>, Option<&str>, &str)] = &[
            ("Хип-хоп", Some("Хип-хоп"), None, "genre:rap"),
            ("R'n'B", Some("R'n'B"), None, "genre:rnb"),
            ("Биг-бит", Some("Биг-бит"), Some("Бодрое"), "micro-genre:big-beat"),
            ("Бибоп", Some("Бибоп"), None, "genre:bebopgenre"),
            ("Битпоп", Some("Битпоп"), None, "micro-genre:bitpop"),
            ("Поп", Some("Поп"), None, "genre:pop"),
            ("Рок", Some("Рок"), None, "genre:allrock"),
            ("Электроника", Some("Электроника"), None, "genre:electronics"),
            ("Фонк", Some("Фонк"), Some("Мрачное"), "genre:phonkgenre"),
            ("Инди", Some("Инди"), None, "genre:indie"),
            ("Лоу-фай", Some("Лоу-фай"), Some("Спокойное"), "micro-genre:lofi-hip-hop"),
            ("Бодрое", None, Some("Бодрое"), "mood:energetic"),
            ("Спокойное", None, Some("Спокойное"), "mood:calm"),
            ("Мрачное", None, Some("Мрачное"), "mood:dark"),
            ("Акустика", Some("Акустика"), None, "micro-genre:acoustic"),
            ("Ночной вайб", Some("Ночной вайб"), Some("Спокойное"), "micro-genre:synthwave"),
        ];
        assert_eq!(search_orbs.len(), 16);
        for &(title, g, m, expected_station) in search_orbs {
            let st = resolve_wave_primary_station(g, m, None, None);
            assert_eq!(st, expected_station, "orb `{}` mapped wrong station", title);
            let attempts = build_wave_seed_attempts(st, m, None, None, None);
            assert!(!attempts.is_empty());
            for attempt in &attempts {
                for seed in attempt {
                    assert_ne!(seed, "mood:romantic");
                    assert_ne!(seed, "activity:work");
                    assert_ne!(seed, "genre:folk");
                }
            }
        }

        // Exhaustive check across all modal options: zero HTTP 400 stations/seeds & zero duplicates
        for &g in modal_genres {
            for &m in modal_moods {
                for &a in modal_activities {
                    for &l in modal_languages {
                        let st = resolve_wave_primary_station(g, m, a, l);
                        assert_ne!(st, "mood:romantic");
                        assert_ne!(st, "activity:work");
                        assert_ne!(st, "genre:folk");

                        for &c in modal_characters {
                            let attempts = build_wave_seed_attempts(st, m, a, c, l);
                            assert!(!attempts.is_empty());
                            for attempt in &attempts {
                                // No duplicate seeds inside any single attempt
                                let uniq: HashSet<&String> = attempt.iter().collect();
                                assert_eq!(
                                    uniq.len(),
                                    attempt.len(),
                                    "Duplicate seed in {:?} for g={:?} m={:?} a={:?} c={:?} l={:?}",
                                    attempt,
                                    g,
                                    m,
                                    a,
                                    c,
                                    l
                                );
                                for seed in attempt {
                                    assert_ne!(seed, "mood:romantic");
                                    assert_ne!(seed, "activity:work");
                                    assert_ne!(seed, "genre:folk");
                                }
                            }
                            // Final fallback always includes user:onyourwave
                            assert!(
                                attempts
                                    .iter()
                                    .any(|att| att.first().map(String::as_str) == Some("user:onyourwave")),
                                "Missing user:onyourwave fallback for st={}",
                                st
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_seed_attempts_activity_energy_and_parent_fallbacks() {
        // Activity-derived settingMoodEnergy when mood is None
        let focus = build_wave_seed_attempts("activity:study-background", None, Some("Для фокуса"), None, None);
        assert_eq!(focus[0], vec!["activity:study-background", "settingMoodEnergy:calm"]);
        assert!(focus.contains(&vec!["user:onyourwave".to_string(), "settingMoodEnergy:calm".to_string()]));

        let workout = build_wave_seed_attempts("activity:workout", None, Some("Тренировка"), None, None);
        assert_eq!(workout[0], vec!["activity:workout", "settingMoodEnergy:active"]);

        let road = build_wave_seed_attempts("activity:road-trip", None, Some("В дорогу"), None, None);
        assert_eq!(road[0], vec!["activity:road-trip", "settingMoodEnergy:active"]);
        assert!(road.contains(&vec!["activity:driving".to_string(), "settingMoodEnergy:active".to_string()]));

        // Micro-genre appends parent station + user:onyourwave with setting seeds
        let lofi = build_wave_seed_attempts(
            "micro-genre:lofi-hip-hop",
            Some("Спокойное"),
            None,
            None,
            Some("Без слов"),
        );
        assert!(lofi.contains(&vec![
            "genre:lounge".to_string(),
            "settingLanguage:without-words".to_string(),
            "settingMoodEnergy:calm".to_string()
        ]));
        assert!(lofi.contains(&vec![
            "user:onyourwave".to_string(),
            "settingLanguage:without-words".to_string(),
            "settingMoodEnergy:calm".to_string()
        ]));
    }

    #[test]
    fn test_settings2_language_without_words() {
        assert_eq!(resolve_settings2_language(Some("Без слов")), "without-words");
        assert_eq!(resolve_settings2_language(Some("Инструментальная")), "without-words");
        assert_eq!(resolve_settings2_language(Some("instrumental")), "without-words");
        assert_eq!(resolve_settings2_language(Some("Русский")), "russian");
        assert_eq!(resolve_settings2_language(Some("Английский")), "not-russian");
        assert_eq!(resolve_settings2_language(Some("Любой")), "any");
        assert_eq!(resolve_settings2_language(None), "any");
    }

    #[test]
    fn test_russian_filter_preserves_latin_russian_artists() {
        // PHARAOH / OBLADAET / OG Buda / IC3PEAK / FEDUK / LSP must NOT be dropped even when prefer_russian_cyrillic = true!
        let pharaoh_raw = json!({
            "id": "1001",
            "title": "Black Siemens",
            "artists": [{"id": "1", "name": "PHARAOH"}],
            "albums": [{"title": "Phosphor", "genre": "electronics", "labels": [{"name": "Dead Dynasty"}]}],
            "isrc": "RUA1B1600001"
        });
        let obladaet_raw = json!({
            "id": "1002",
            "title": "PLAYERS CLUB",
            "artists": [{"id": "2", "name": "OBLADAET"}],
            "albums": [{"title": "PLAYERS CLUB", "genre": "rap", "labels": [{"name": "Rhymes Music"}]}]
        });
        let og_buda_raw = json!({
            "id": "1003",
            "title": "FREE RIO",
            "artists": [{"id": "3", "name": "OG Buda"}],
            "albums": [{"title": "FREE RIO", "genre": "rap", "labels": [{"name": "Melon Music"}]}]
        });
        let ic3peak_raw = json!({
            "id": "1004",
            "title": "TRRST",
            "artists": [{"id": "4", "name": "IC3PEAK"}],
            "albums": [{"title": "До свидания", "genre": "electronics"}]
        });
        let foreign_raw = json!({
            "id": "1005",
            "title": "Blinding Lights",
            "artists": [{"id": "5", "name": "The Weeknd"}],
            "albums": [{"title": "After Hours", "genre": "pop", "labels": [{"name": "Republic Records"}]}],
            "isrc": "USUG11904206"
        });

        let filtered = filter_wave_items(
            vec![&pharaoh_raw, &obladaet_raw, &og_buda_raw, &ic3peak_raw, &foreign_raw],
            Some("Русский"),
            true,
        );
        let kept_artists: Vec<&str> = filtered.iter().map(|t| t.artist.as_str()).collect();
        assert!(kept_artists.contains(&"PHARAOH"));
        assert!(kept_artists.contains(&"OBLADAET"));
        assert!(kept_artists.contains(&"OG Buda"));
        assert!(kept_artists.contains(&"IC3PEAK"));
        assert!(!kept_artists.contains(&"The Weeknd"));

        let feduk_t = make_track("ym-1006", "FEDUK", "Moryak");
        assert!(matches_yandex_wave_language(None, &feduk_t, Some("Русский"), true));
        let lsp_t = make_track("ym-1007", "LSP", "Monetka");
        assert!(matches_yandex_wave_language(None, &lsp_t, Some("Русский"), true));
    }

    #[test]
    fn test_instrumental_filter_beat_word_boundary() {
        let with_lyrics = json!({
            "lyricsInfo": {
                "hasAvailableSyncLyrics": true,
                "hasAvailableTextLyrics": true
            }
        });
        let heartbeat = make_track("ym-2001", "Childish Gambino", "Heartbeat");
        let beat_it = make_track("ym-2002", "Michael Jackson", "Beat It");
        let heartbeats = make_track("ym-2003", "The Knife", "Heartbeats");
        assert!(!matches_yandex_wave_language(
            Some(&with_lyrics),
            &heartbeat,
            Some("Без слов"),
            false
        ));
        assert!(!matches_yandex_wave_language(
            Some(&with_lyrics),
            &beat_it,
            Some("Без слов"),
            false
        ));
        assert!(!matches_yandex_wave_language(
            Some(&with_lyrics),
            &heartbeats,
            Some("Без слов"),
            false
        ));

        let type_beat = make_track("ym-2004", "Prod", "Chill Lo-Fi Type Beat");
        let paren_beat = make_track("ym-2005", "Prod", "Midnight (Beat)");
        let bracket_beat = make_track("ym-2006", "Prod", "Dark Trap [Beat]");
        let lofi_beats = make_track("ym-2007", "Prod", "Study Beats");
        assert!(matches_yandex_wave_language(
            Some(&with_lyrics),
            &type_beat,
            Some("Без слов"),
            false
        ));
        assert!(matches_yandex_wave_language(
            Some(&with_lyrics),
            &paren_beat,
            Some("Без слов"),
            false
        ));
        assert!(matches_yandex_wave_language(
            Some(&with_lyrics),
            &bracket_beat,
            Some("Без слов"),
            false
        ));
        assert!(matches_yandex_wave_language(
            Some(&with_lyrics),
            &lofi_beats,
            Some("Без слов"),
            false
        ));
    }

    #[test]
    fn test_fresh_releases_english_genre_query_translation() {
        assert_eq!(
            build_fresh_releases_search_query(Some("Хип-хоп"), true, 2026),
            "hip hop new music 2026"
        );
        assert_eq!(
            build_fresh_releases_search_query(Some("Рок"), true, 2026),
            "rock new music 2026"
        );
        assert_eq!(
            build_fresh_releases_search_query(Some("Поп"), true, 2026),
            "pop new music 2026"
        );
        assert_eq!(
            build_fresh_releases_search_query(Some("R'n'B"), true, 2026),
            "rnb new music 2026"
        );
        assert_eq!(
            build_fresh_releases_search_query(Some("Джаз"), true, 2026),
            "jazz new music 2026"
        );
        assert_eq!(
            build_fresh_releases_search_query(Some("Фонк"), true, 2026),
            "phonk new music 2026"
        );
        assert_eq!(
            build_fresh_releases_search_query(Some("Ночной вайб"), true, 2026),
            "synthwave new music 2026"
        );
    }

    #[test]
    fn test_artist_names_similar_blocks_autocorrect_hijack() {
        assert!(artist_names_similar("Каста", "Kasta"));
        assert!(artist_names_similar("Big Baby Tape", "big baby tape"));
        assert!(artist_names_similar("Скриптонит", "Scriptonite"));
        assert!(artist_names_similar("The Weeknd", "Weeknd"));
        assert!(!artist_names_similar("ZzzUnknownIndie999", "Zivert"));
        assert!(!artist_names_similar("TotallyFakeBand", "Макс Корж"));
        assert_eq!(
            extract_primary_artist("Big Baby Tape feat. kizaru"),
            "Big Baby Tape"
        );
    }

    #[test]
    fn test_wave_feedback_routing() {
        let mut g = WaveSessionState::default();
        g.radio_session_id = Some("sess-123".to_string());
        g.station_id = "genre:allrock".to_string();
        g.batch_id = Some("batch-wave".to_string());
        g.artist_station_id = Some("artist:41052".to_string());
        g.artist_batch_id = Some("batch-artist".to_string());

        // Normal wave (artist_id = None) ALWAYS routes to radio_session_id / station_id
        assert_eq!(
            resolve_wave_feedback_target(&g, Some("Рок"), None),
            Some((
                Some("sess-123".to_string()),
                Some("batch-wave".to_string()),
                "genre:allrock".to_string()
            ))
        );

        // Artist wave sentinel routes to artist_station_id + artist_batch_id
        assert_eq!(
            resolve_wave_feedback_target(&g, None, Some("__artist_wave__")),
            Some((
                None,
                Some("batch-artist".to_string()),
                "artist:41052".to_string()
            ))
        );

        // Artist wave with external/numeric artist_id prefers active resolved artist_station_id
        assert_eq!(
            resolve_wave_feedback_target(&g, None, Some("999999")),
            Some((
                None,
                Some("batch-artist".to_string()),
                "artist:41052".to_string()
            ))
        );

        // Falls back to artist:<aid> when artist_station_id is unset and aid is numeric
        g.artist_station_id = None;
        g.artist_batch_id = None;
        assert_eq!(
            resolve_wave_feedback_target(&g, None, Some("41052")),
            Some((None, None, "artist:41052".to_string()))
        );
        // Does NOT pollute normal wave if sentinel has no active artist station
        assert_eq!(
            resolve_wave_feedback_target(&g, None, Some("__artist_wave__")),
            None
        );
    }
}
