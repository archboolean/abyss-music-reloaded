use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use serde::Serialize;
use serde_json::Value;
use crate::models::TrackItem;
use crate::providers;
use crate::scanner;

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const SC_CLIENT_ID_TTL: Duration = Duration::from_secs(6 * 60 * 60);
const SC_CLIENT_ID_NEG_TTL: Duration = Duration::from_secs(10);
const MAX_IMPORT_TRACKS: usize = 100;

enum CachedScClientId {
    Ok(String, Instant),
    Err(String, Instant),
}

static SC_CLIENT_ID_CACHE: OnceLock<Mutex<Option<CachedScClientId>>> = OnceLock::new();

fn is_gen_cancelled(cancel: Option<(&Arc<AtomicU64>, u64)>) -> bool {
    cancel
        .map(|(play_gen, expected)| play_gen.load(Ordering::Acquire) != expected)
        .unwrap_or(false)
}

fn deezer_json_ok(val: Value) -> Option<Value> {
    if val.get("error").is_some() {
        None
    } else {
        Some(val)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalImportResult {
    pub source: String,
    pub playlist_name: String,
    pub tracks: Vec<TrackItem>,
    pub total_found: usize,
    pub matched_yandex: usize,
    pub matched_soundcloud: usize,
    pub unmatched: Vec<String>,
}

#[derive(Debug, Clone)]
struct ParsedExternalTrack {
    title: String,
    artist: String,
    album: String,
    duration_seconds: u64,
    cover_url: Option<String>,
    sc_id: Option<String>,
    sc_permalink_url: Option<String>,
    sc_playable: bool,
    is_explicit: bool,
}

fn clean_text(raw: &str) -> String {
    raw.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

fn normalize_match_str(raw: &str) -> String {
    providers::fold_mixed_script_homoglyphs(raw)
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_brackets(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0i32;
    for ch in raw.chars() {
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            _ => {
                if depth == 0 {
                    out.push(ch);
                }
            }
        }
    }
    out.trim().to_string()
}

fn word_tokens(raw: &str) -> Vec<String> {
    normalize_match_str(raw)
        .split_whitespace()
        .map(|s| s.to_string())
        .collect()
}

/// Строгое пословное сравнение (без ложных подстрок вроде "face" == "faceoff").
fn token_match_score(a: &str, b: &str) -> f32 {
    let na = normalize_match_str(a);
    let nb = normalize_match_str(b);
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    if na == nb {
        return 1.0;
    }
    let set_a: HashSet<&str> = na.split_whitespace().collect();
    let set_b: HashSet<&str> = nb.split_whitespace().collect();
    let inter = set_a.intersection(&set_b).count() as f32;
    if inter == 0.0 {
        return 0.0;
    }
    let max_len = set_a.len().max(set_b.len()).max(1) as f32;
    inter / max_len
}

fn split_artist_parts(raw: &str) -> Vec<String> {
    let mut normalized = raw.to_lowercase().replace('ё', "е");
    for sep in [
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " & ",
        " x ",
        " × ",
        ";",
        "/",
    ] {
        normalized = normalized.replace(sep, ",");
    }
    normalized
        .split(',')
        .map(normalize_match_str)
        .filter(|s| !s.is_empty())
        .collect()
}

fn translit_cyrillic_to_latin(s: &str) -> String {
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

const RU_ARTIST_ALIAS_PAIRS: &[(&str, &str)] = &[
    ("face", "фейс"),
    ("basta", "баста"),
    ("dora", "дора"),
    ("lsp", "лсп"),
    ("platina", "платина"),
    ("scriptonite", "скриптонит"),
    ("skriptonit", "скриптонит"),
    ("pharaoh", "фараон"),
    ("morgenshtern", "моргенштерн"),
    ("eldzhey", "элджей"),
    ("oxxxymiron", "оксимирон"),
    ("korzh", "корж"),
    ("maks korzh", "макс корж"),
    ("max korzh", "макс корж"),
    ("miyagi", "мияги"),
    ("kizaru", "кизару"),
    ("lizer", "лизер"),
    ("rocket", "рокет"),
    ("flesh", "флеш"),
    ("jeembo", "джимбо"),
    ("mayot", "майот"),
    ("feduk", "федук"),
    ("markul", "маркул"),
    ("obladaet", "обладает"),
    ("yanix", "яникс"),
    ("saluki", "салуки"),
    ("pyrokinesis", "пирокинезис"),
    ("zemfira", "земфира"),
    ("kino", "кино"),
    ("lube", "любэ"),
    ("lyube", "любэ"),
];

fn artist_search_aliases(name: &str) -> Vec<String> {
    let norm = normalize_match_str(name);
    if norm.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(norm.clone());

    let mut push_alias = |cand: &str| {
        let nc = normalize_match_str(cand);
        if !nc.is_empty() && seen.insert(nc) {
            out.push(cand.to_string());
        }
    };

    for &(lat, cyr) in RU_ARTIST_ALIAS_PAIRS {
        if norm == lat {
            push_alias(cyr);
        } else if norm == cyr {
            push_alias(lat);
        }
    }

    if text_has_cyrillic(&norm) {
        let tr = translit_cyrillic_to_latin(&norm);
        if !tr.is_empty() && tr != norm {
            push_alias(&tr);
        }
    }

    out
}

fn canonical_artist_dedup_key(name: &str) -> String {
    let norm = normalize_match_str(name);
    if norm.is_empty() {
        return String::new();
    }
    for &(lat, cyr) in RU_ARTIST_ALIAS_PAIRS {
        if norm == lat || norm == cyr {
            return cyr.to_string();
        }
    }
    let tr = translit_cyrillic_to_latin(&norm);
    if !tr.is_empty() {
        tr
    } else {
        norm
    }
}

/// Строгое сопоставление сольного имени артиста без разбиения `candidate` на `&`/`/`/`x`/`,`,
/// чтобы «Dora» никогда не совпала с «Dora & Findan», а «Flesh» — с «Flesh & Bones».
pub(crate) fn exact_solo_artist_match(query: &str, candidate: &str) -> bool {
    let nq = normalize_match_str(query);
    let nc = normalize_match_str(candidate);
    if nq.is_empty() || nc.is_empty() {
        return false;
    }
    if nq == nc {
        return true;
    }
    let tq = translit_cyrillic_to_latin(&nq);
    let tc = translit_cyrillic_to_latin(&nc);
    if !tq.is_empty() && tq == tc {
        return true;
    }
    for alias in artist_search_aliases(query) {
        let na = normalize_match_str(&alias);
        if na.is_empty() {
            continue;
        }
        if na == nc {
            return true;
        }
        let ta = translit_cyrillic_to_latin(&na);
        if !ta.is_empty() && ta == tc {
            return true;
        }
    }
    false
}

fn extract_primary_artist_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lower = trimmed.to_lowercase();
    const PRESERVED_STAGE_NAMES: &[&str] = &[
        "tyler, the creator",
        "earth, wind & fire",
        "crosby, stills & nash",
        "crosby, stills, nash & young",
        "emerson, lake & palmer",
        "blood, sweat & tears",
        "peter, paul and mary",
        "kool & the gang",
        "simon & garfunkel",
        "hall & oates",
        "miyagi & andy panda",
        "miyagi & эндшпиль",
    ];
    for &p in PRESERVED_STAGE_NAMES {
        if lower == p {
            return trimmed.to_string();
        }
        if lower.starts_with(p) {
            let rest = trimmed[p.len()..].trim_start();
            if rest.is_empty()
                || rest.starts_with(',')
                || rest.starts_with(';')
                || rest.to_lowercase().starts_with("feat")
                || rest.to_lowercase().starts_with("(feat")
                || rest.to_lowercase().starts_with("ft.")
                || rest.to_lowercase().starts_with("(ft.")
            {
                return trimmed[..p.len()].trim().to_string();
            }
        }
    }

    const DELIMS: &[&str] = &[
        " (feat.",
        " (ft.",
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " & ",
        " × ",
        " x ",
        ";",
        "/",
    ];
    let mut cut_at = trimmed.len();
    for (idx, ch) in trimmed.char_indices() {
        if ch == ',' {
            let after = trimmed[idx + 1..].trim_start().to_lowercase();
            // Сохраняем сценические имена вида «Tyler, The Creator»
            if after.starts_with("the ") {
                continue;
            }
            cut_at = cut_at.min(idx);
            break;
        }
        let rest = &trimmed[idx..];
        for &d in DELIMS {
            if let Some(prefix) = rest.get(..d.len()) {
                if prefix.eq_ignore_ascii_case(d) {
                    cut_at = cut_at.min(idx);
                    break;
                }
            }
        }
        if cut_at < trimmed.len() {
            break;
        }
    }
    let primary = trimmed[..cut_at].trim();
    if primary.is_empty() {
        trimmed.to_string()
    } else {
        primary.to_string()
    }
}

fn clean_deezer_cover_url(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty() && !s.contains("/images/artist//"))
        .map(|s| s.to_string())
}

/// Сравнивает артистов строго по полным именам/токенам (с поддержкой транслита Kasta ↔ Каста),
/// чтобы "FACE" никогда не сматчился с "FaceOFF" или "Пропаганда".
fn artist_match_score(expected: &str, candidate: &str) -> f32 {
    let exp_parts = split_artist_parts(expected);
    let cand_parts = split_artist_parts(candidate);
    if exp_parts.is_empty() || cand_parts.is_empty() {
        return 0.0;
    }
    let mut best = 0.0f32;
    for ep in &exp_parts {
        let ep_lat = translit_cyrillic_to_latin(ep);
        for cp in &cand_parts {
            if ep == cp {
                return 1.0;
            }
            let cp_lat = translit_cyrillic_to_latin(cp);
            if !ep_lat.is_empty() && ep_lat == cp_lat {
                return 0.96;
            }
            let tok = token_match_score(ep, cp).max(token_match_score(&ep_lat, &cp_lat) * 0.96);
            if tok > best {
                best = tok;
            }
        }
    }
    best
}

/// Проверяет, содержит ли строка точные слова-токены ожидаемого артиста (полезно для SoundCloud заголовков «FACE - ЛАБИРИНТ»).
fn text_contains_artist_whole_words(expected_artist: &str, haystack: &str) -> f32 {
    let exp_parts = split_artist_parts(expected_artist);
    let hay_tokens: HashSet<String> = word_tokens(haystack).into_iter().collect();
    if exp_parts.is_empty() || hay_tokens.is_empty() {
        return 0.0;
    }
    let mut best = 0.0f32;
    for ep in &exp_parts {
        let ep_tokens: Vec<&str> = ep.split_whitespace().collect();
        if ep_tokens.is_empty() {
            continue;
        }
        let matched = ep_tokens
            .iter()
            .filter(|t| hay_tokens.contains(**t))
            .count() as f32;
        let ratio = matched / (ep_tokens.len() as f32);
        if ratio > best {
            best = ratio;
        }
    }
    best
}

fn has_unwanted_variant(expected_title: &str, candidate_title: &str) -> bool {
    const TAGS: &[&str] = &[
        "slowed",
        "reverb",
        "sped up",
        "speed up",
        "nightcore",
        "remix",
        "rmx",
        "ремикс",
        "cover",
        "кавер",
        "karaoke",
        "караоке",
        "instrumental",
        "минус",
        "bass boosted",
        "8d",
        "live",
        "acoustic",
        "акустика",
        "mashup",
        "мэшап",
        "hardstyle",
        "phonk edit",
        "edit",
    ];
    let exp = normalize_match_str(expected_title);
    let cand = normalize_match_str(candidate_title);
    for tag in TAGS {
        let padded_cand = format!(" {} ", cand);
        let padded_exp = format!(" {} ", exp);
        let padded_tag = format!(" {} ", tag);
        if padded_cand.contains(&padded_tag) && !padded_exp.contains(&padded_tag) {
            return true;
        }
    }
    false
}

fn extract_variant_segments(title: &str) -> Vec<String> {
    let mut segments: Vec<String> = Vec::new();
    let mut depth_paren = 0usize;
    let mut depth_brack = 0usize;
    let mut buf = String::new();
    for ch in title.chars() {
        match ch {
            '(' => {
                if depth_paren == 0 && depth_brack == 0 {
                    buf.clear();
                } else {
                    buf.push(' ');
                }
                depth_paren += 1;
            }
            ')' => {
                if depth_paren > 0 {
                    depth_paren -= 1;
                    if depth_paren == 0 && depth_brack == 0 && !buf.trim().is_empty() {
                        segments.push(std::mem::take(&mut buf));
                    }
                }
            }
            '[' => {
                if depth_paren == 0 && depth_brack == 0 {
                    buf.clear();
                } else {
                    buf.push(' ');
                }
                depth_brack += 1;
            }
            ']' => {
                if depth_brack > 0 {
                    depth_brack -= 1;
                    if depth_paren == 0 && depth_brack == 0 && !buf.trim().is_empty() {
                        segments.push(std::mem::take(&mut buf));
                    }
                }
            }
            _ => {
                if depth_paren > 0 || depth_brack > 0 {
                    buf.push(ch);
                }
            }
        }
    }
    let normalized_dashes = title.replace(" — ", " - ").replace(" – ", " - ");
    for part in normalized_dashes.split(" - ").skip(1) {
        let trimmed = part.trim();
        if !trimmed.is_empty() {
            segments.push(trimmed.to_string());
        }
    }
    segments
}

fn has_unwanted_wave_variant(candidate_title: &str, allow_instrumental: bool, allow_acoustic: bool) -> bool {
    const ALWAYS_UNWANTED: &[&str] = &[
        "slowed",
        "reverb",
        "sped up",
        "speed up",
        "nightcore",
        "remix",
        "rmx",
        "ремикс",
        "кавер",
        "karaoke",
        "караоке",
        "bass boosted",
        "8d",
        "mashup",
        "мэшап",
        "hardstyle",
        "phonk edit",
    ];
    let cand = normalize_match_str(candidate_title);
    let padded_cand = format!(" {} ", cand);
    for tag in ALWAYS_UNWANTED {
        if padded_cand.contains(&format!(" {} ", tag)) {
            return true;
        }
    }
    // Контекстно-зависимые теги ("live", "cover", "edit") проверяем только внутри (...)/[...] или после " - ",
    // разрешая "radio edit" и не отсекая "Live Forever" / "Under Cover of Darkness".
    for seg in extract_variant_segments(candidate_title) {
        let seg_norm = normalize_match_str(&seg);
        let padded_seg = format!(" {} ", seg_norm);
        if padded_seg.contains(" live ") || padded_seg.contains(" cover ") {
            return true;
        }
        let without_radio_edit = padded_seg.replace(" radio edit ", " ");
        if without_radio_edit.contains(" edit ") {
            return true;
        }
    }
    if !allow_instrumental {
        for tag in &["instrumental", "минус"] {
            if padded_cand.contains(&format!(" {} ", tag)) {
                return true;
            }
        }
    }
    if !allow_acoustic {
        for tag in &["acoustic", "акустика"] {
            if padded_cand.contains(&format!(" {} ", tag)) {
                return true;
            }
        }
    }
    false
}

fn is_unknown_artist(artist: &str) -> bool {
    let n = normalize_match_str(artist);
    n.is_empty() || n == "неизвестный исполнитель" || n == "unknown artist" || n == "spotify" || n == "soundcloud"
}

fn fetch_html_with_timeout(url: &str, timeout_secs: u64) -> Result<(String, String), String> {
    let resp = providers::shared_http_client()
        .get(url)
        .header("User-Agent", BROWSER_UA)
        .header("Accept-Language", "ru-RU,ru;q=0.9,en-US;q=0.8,en;q=0.7")
        .timeout(Duration::from_secs(timeout_secs))
        .send()
        .map_err(|e| {
            if e.is_timeout() || e.is_connect() || e.is_request() {
                providers::rebuild_shared_http_client();
            }
            format!("Не удалось открыть ссылку: {}", e)
        })?;

    let final_url = resp.url().to_string();
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("Сервис вернул ошибку HTTP {}", status.as_u16()));
    }
    let body = resp
        .text()
        .map_err(|e| format!("Ошибка чтения ответа: {}", e))?;
    Ok((final_url, body))
}

fn fetch_html_with_final_url(url: &str) -> Result<(String, String), String> {
    fetch_html_with_timeout(url, 20)
}

fn extract_json_script_by_id(html: &str, script_id: &str) -> Option<Value> {
    let needle = format!("id=\"{}\"", script_id);
    let idx = html.find(&needle)?;
    let after_id = &html[idx..];
    let gt = after_id.find('>')?;
    let json_start = &after_id[gt + 1..];
    let end = json_start.find("</script>")?;
    let raw = json_start[..end].trim();
    serde_json::from_str::<Value>(raw).ok()
}

fn pick_best_spotify_cover(entity: &Value) -> Option<String> {
    if let Some(arr) = entity
        .pointer("/visualIdentity/image")
        .and_then(|v| v.as_array())
    {
        if let Some(best) = arr
            .iter()
            .filter_map(|img| {
                let url = img.get("url")?.as_str()?;
                let w = img.get("maxWidth").and_then(|v| v.as_u64()).unwrap_or(0);
                Some((w, url))
            })
            .max_by_key(|(w, _)| *w)
        {
            return Some(best.1.to_string());
        }
    }
    entity
        .pointer("/coverArt/sources/0/url")
        .or_else(|| entity.pointer("/visualIdentity/image/0/url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

fn parse_spotify_kind_and_id(input: &str) -> Option<(String, String)> {
    let trimmed = input.trim();
    if let Some(rest) = trimmed.strip_prefix("spotify:") {
        let mut parts = rest.split(':');
        let kind = parts.next()?.to_lowercase();
        let id = parts.next()?.trim().to_string();
        if matches!(kind.as_str(), "playlist" | "album" | "track")
            && id.len() >= 10
            && id.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Some((kind, id));
        }
    }

    let lower = trimmed.to_lowercase();
    if !lower.contains("spotify.com") {
        return None;
    }

    for kind in ["playlist", "album", "track"] {
        let marker = format!("/{}/", kind);
        if let Some(pos) = lower.find(&marker) {
            let start = pos + marker.len();
            let tail = &lower[start..];
            let id: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if id.len() >= 10 {
                // Recover exact case from original string when byte lengths match
                let exact_id = if trimmed.len() == lower.len() && trimmed.is_char_boundary(start) {
                    trimmed[start..]
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric())
                        .collect()
                } else {
                    id
                };
                return Some((kind.to_string(), exact_id));
            }
        }
    }
    None
}

fn parse_spotify_input(input: &str) -> Result<(String, Vec<ParsedExternalTrack>), String> {
    let (kind, id) = parse_spotify_kind_and_id(input)
        .ok_or_else(|| "Не удалось распознать ссылку Spotify (нужен плейлист, альбом или трек)".to_string())?;

    let embed_url = format!("https://open.spotify.com/embed/{}/{}", kind, id);
    let (_, html) = fetch_html_with_final_url(&embed_url)?;

    let mut playlist_name = match kind.as_str() {
        "playlist" => "Плейлист из Spotify".to_string(),
        "album" => "Альбом из Spotify".to_string(),
        _ => "Трек из Spotify".to_string(),
    };
    let mut entries = Vec::new();

    if let Some(next_data) = extract_json_script_by_id(&html, "__NEXT_DATA__") {
        let entity = next_data
            .pointer("/props/pageProps/state/data/entity")
            .unwrap_or(&Value::Null);

        if let Some(name) = entity
            .get("name")
            .or_else(|| entity.get("title"))
            .and_then(|v| v.as_str())
            .map(clean_text)
            .filter(|s| !s.is_empty())
        {
            playlist_name = name;
        }

        let entity_cover = pick_best_spotify_cover(entity);

        if let Some(track_list) = entity.get("trackList").and_then(|v| v.as_array()) {
            for item in track_list.iter().take(MAX_IMPORT_TRACKS) {
                let title = item
                    .get("title")
                    .or_else(|| item.get("name"))
                    .and_then(|v| v.as_str())
                    .map(clean_text)
                    .unwrap_or_default();
                if title.is_empty() {
                    continue;
                }
                let artist = item
                    .get("subtitle")
                    .and_then(|v| v.as_str())
                    .map(clean_text)
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        item.get("artists")
                            .and_then(|a| a.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .filter(|s| !s.is_empty())
                    })
                    .unwrap_or_else(|| "Неизвестный исполнитель".to_string());
                let duration_ms = item.get("duration").and_then(|v| v.as_u64()).unwrap_or(0);
                entries.push(ParsedExternalTrack {
                    title,
                    artist,
                    album: playlist_name.clone(),
                    duration_seconds: duration_ms / 1000,
                    cover_url: entity_cover.clone(),
                    sc_id: None,
                    sc_permalink_url: None,
                    sc_playable: false,
                    is_explicit: false,
                });
            }
        } else if kind == "track" {
            let title = entity
                .get("name")
                .or_else(|| entity.get("title"))
                .and_then(|v| v.as_str())
                .map(clean_text)
                .unwrap_or_default();
            let artist = entity
                .get("artists")
                .and_then(|a| a.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    entity
                        .get("subtitle")
                        .and_then(|v| v.as_str())
                        .map(clean_text)
                })
                .unwrap_or_else(|| "Неизвестный исполнитель".to_string());
            let duration_ms = entity.get("duration").and_then(|v| v.as_u64()).unwrap_or(0);
            if !title.is_empty() {
                entries.push(ParsedExternalTrack {
                    title,
                    artist,
                    album: "Spotify".to_string(),
                    duration_seconds: duration_ms / 1000,
                    cover_url: entity_cover,
                    sc_id: None,
                    sc_permalink_url: None,
                    sc_playable: false,
                    is_explicit: false,
                });
            }
        }
    }

    if entries.is_empty() {
        let oembed_url = format!(
            "https://open.spotify.com/oembed?url=https://open.spotify.com/{}/{}",
            kind, id
        );
        if let Ok(resp) = providers::shared_http_client()
            .get(&oembed_url)
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(12))
            .send()
        {
            if let Ok(val) = resp.json::<Value>() {
                if let Some(t) = val.get("title").and_then(|v| v.as_str()).map(clean_text) {
                    if !t.is_empty() {
                        playlist_name = t.clone();
                        let cover = val
                            .get("thumbnail_url")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        if kind == "track" {
                            entries.push(ParsedExternalTrack {
                                title: t,
                                artist: val
                                    .get("author_name")
                                    .and_then(|v| v.as_str())
                                    .map(clean_text)
                                    .unwrap_or_else(|| "Неизвестный исполнитель".to_string()),
                                album: "Spotify".to_string(),
                                duration_seconds: 0,
                                cover_url: cover,
                                sc_id: None,
                                sc_permalink_url: None,
                                sc_playable: false,
                    is_explicit: false,
                            });
                        }
                    }
                }
            }
        }
    }

    if entries.is_empty() {
        return Err(
            "Не удалось получить треки из Spotify. Убедитесь, что плейлист публичный (не приватный), либо вставьте список треков построчно."
                .to_string(),
        );
    }

    Ok((playlist_name, entries))
}

fn extract_script_urls_from_html(html: &str) -> Vec<String> {
    let mut urls = Vec::new();
    let mut rest = html;
    while let Some(idx) = rest.find("https://a-v2.sndcdn.com/assets/") {
        let sub = &rest[idx..];
        let end = sub
            .find(|c: char| c == '"' || c == '\'' || c.is_whitespace())
            .unwrap_or(sub.len());
        let candidate = &sub[..end];
        if candidate.ends_with(".js") && !urls.iter().any(|u| u == candidate) {
            urls.push(candidate.to_string());
        }
        rest = &sub[end..];
    }
    urls
}

fn find_client_id_in_js(js: &str) -> Option<String> {
    for marker in ["client_id:\"", "client_id:'", "client_id="] {
        let mut rest = js;
        while let Some(pos) = rest.find(marker) {
            let start = pos + marker.len();
            let tail = &rest[start..];
            let candidate: String = tail
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            if candidate.len() >= 24 && candidate.len() <= 40 {
                return Some(candidate);
            }
            rest = &rest[start..];
        }
    }
    None
}

fn invalidate_soundcloud_client_id() {
    if let Some(cache) = SC_CLIENT_ID_CACHE.get() {
        if let Ok(mut guard) = cache.lock() {
            *guard = None;
        }
    }
}

fn sc_api_get_json(url: &str, params: &[(&str, &str)], timeout_secs: u64) -> Option<Value> {
    sc_api_get_json_cancellable(url, params, timeout_secs, None)
}

fn sc_api_get_json_cancellable(
    url: &str,
    params: &[(&str, &str)],
    timeout_secs: u64,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Option<Value> {
    for attempt in 0..2 {
        if is_gen_cancelled(cancel) {
            return None;
        }
        let cid = get_soundcloud_client_id_cancellable(None, cancel).ok()?;
        if is_gen_cancelled(cancel) {
            return None;
        }
        let mut query: Vec<(&str, &str)> = params.to_vec();
        query.push(("client_id", cid.as_str()));
        let client = providers::shared_http_client();
        let resp = match client
            .get(url)
            .query(&query)
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(timeout_secs))
            .send()
        {
            Ok(r) => r,
            Err(e) => {
                if e.is_timeout() || e.is_connect() || e.is_request() {
                    providers::rebuild_shared_http_client();
                }
                return None;
            }
        };
        if (resp.status().as_u16() == 401 || resp.status().as_u16() == 403) && attempt == 0 {
            invalidate_soundcloud_client_id();
            continue;
        }
        if !resp.status().is_success() {
            return None;
        }
        return resp.json::<Value>().ok();
    }
    None
}

static SC_CLIENT_ID_REFRESH_LOCK: std::sync::OnceLock<Mutex<()>> = std::sync::OnceLock::new();

fn get_soundcloud_client_id(page_html_hint: Option<&str>) -> Result<String, String> {
    get_soundcloud_client_id_cancellable(page_html_hint, None)
}

fn get_soundcloud_client_id_cancellable(
    page_html_hint: Option<&str>,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<String, String> {
    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }
    let cache = SC_CLIENT_ID_CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(guard) = cache.lock() {
        match *guard {
            Some(CachedScClientId::Ok(ref cid, cached_at)) if cached_at.elapsed() < SC_CLIENT_ID_TTL => {
                return Ok(cid.clone());
            }
            Some(CachedScClientId::Err(ref msg, failed_at)) if failed_at.elapsed() < SC_CLIENT_ID_NEG_TTL => {
                return Err(msg.clone());
            }
            _ => {}
        }
    }

    // Single-flight lock: не запускаем десятки параллельных скрейпов SoundCloud при холодном старте
    let _refresh_guard = SC_CLIENT_ID_REFRESH_LOCK
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }
    if let Ok(guard) = cache.lock() {
        match *guard {
            Some(CachedScClientId::Ok(ref cid, cached_at)) if cached_at.elapsed() < SC_CLIENT_ID_TTL => {
                return Ok(cid.clone());
            }
            Some(CachedScClientId::Err(ref msg, failed_at)) if failed_at.elapsed() < SC_CLIENT_ID_NEG_TTL => {
                return Err(msg.clone());
            }
            _ => {}
        }
    }

    let cache_err = |msg: String| -> Result<String, String> {
        if let Ok(mut guard) = cache.lock() {
            *guard = Some(CachedScClientId::Err(msg.clone(), Instant::now()));
        }
        Err(msg)
    };

    let html_owned: String;
    let html = if let Some(h) = page_html_hint {
        h
    } else {
        match fetch_html_with_timeout("https://soundcloud.com", 8) {
            Ok((_, body)) => {
                html_owned = body;
                &html_owned
            }
            Err(e) => {
                if is_gen_cancelled(cancel) {
                    return Err("cancelled".to_string());
                }
                return cache_err(e);
            }
        }
    };

    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }

    let mut script_urls = extract_script_urls_from_html(html);
    if script_urls.is_empty() && page_html_hint.is_some() {
        if let Ok((_, root_html)) = fetch_html_with_timeout("https://soundcloud.com", 8) {
            script_urls = extract_script_urls_from_html(&root_html);
        }
    }

    for url in script_urls.into_iter().rev().take(10) {
        if is_gen_cancelled(cancel) {
            return Err("cancelled".to_string());
        }
        match providers::shared_http_client()
            .get(&url)
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(6))
            .send()
        {
            Ok(resp) => {
                if let Ok(js) = resp.text() {
                    if let Some(cid) = find_client_id_in_js(&js) {
                        if let Ok(mut guard) = cache.lock() {
                            *guard = Some(CachedScClientId::Ok(cid.clone(), Instant::now()));
                        }
                        return Ok(cid);
                    }
                }
            }
            Err(e) => {
                if e.is_timeout() || e.is_connect() || e.is_request() {
                    providers::rebuild_shared_http_client();
                }
            }
        }
    }

    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }

    cache_err("Не удалось получить клиентский ключ SoundCloud".to_string())
}

fn extract_sc_hydration(html: &str) -> Option<Vec<Value>> {
    let marker = "window.__sc_hydration = ";
    let start = html.find(marker)? + marker.len();
    let tail = &html[start..];
    let end = tail.find(";</script>").or_else(|| tail.find("\n</script>"))?;
    let json_slice = tail[..end].trim().trim_end_matches(';');
    serde_json::from_str::<Vec<Value>>(json_slice).ok()
}

#[derive(Debug, Clone)]
struct ScBestTranscoding {
    url: String,
    is_hls: bool,
}

fn pick_best_sc_transcoding(sound: &Value) -> Option<ScBestTranscoding> {
    let arr = sound.pointer("/media/transcodings")?.as_array()?;
    let mut best: Option<(i32, ScBestTranscoding)> = None;

    for tr in arr {
        if tr.get("snipped").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        let protocol = tr
            .pointer("/format/protocol")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if protocol.contains("encrypted") {
            continue;
        }
        let mime = tr
            .pointer("/format/mime_type")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let preset = tr.get("preset").and_then(|v| v.as_str()).unwrap_or("");
        let Some(url) = tr.get("url").and_then(|v| v.as_str()) else {
            continue;
        };

        let (priority, is_hls) = if protocol == "progressive" && mime.contains("mpeg") {
            (100, false)
        } else if protocol == "hls" && mime.contains("mp4") && preset.contains("160") {
            (95, true)
        } else if protocol == "hls" && mime.contains("mpeg") && !mime.contains("mpegurl") {
            (90, true)
        } else if protocol == "hls" && mime.contains("mp4") {
            (80, true)
        } else if protocol == "progressive" {
            (75, false)
        } else {
            continue;
        };

        if best.as_ref().map(|(p, _)| priority > *p).unwrap_or(true) {
            best = Some((
                priority,
                ScBestTranscoding {
                    url: url.to_string(),
                    is_hls,
                },
            ));
        }
    }

    best.map(|(_, tc)| tc)
}

fn parse_sc_sound_value(sound: &Value, album_fallback: &str) -> Option<(ParsedExternalTrack, String, String)> {
    let raw_title = sound.get("title").and_then(|v| v.as_str()).map(clean_text)?;
    if raw_title.is_empty() {
        return None;
    }

    let uploader = sound
        .pointer("/user/username")
        .and_then(|v| v.as_str())
        .map(clean_text)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "SoundCloud".to_string());

    let (artist, title) = if let Some((left, right)) = raw_title
        .split_once(" - ")
        .or_else(|| raw_title.split_once(" — "))
        .or_else(|| raw_title.split_once(" – "))
    {
        let a = left.trim();
        let t = right.trim();
        if !a.is_empty() && !t.is_empty() && a.len() <= 60 {
            (a.to_string(), t.to_string())
        } else {
            (uploader.clone(), raw_title.clone())
        }
    } else {
        (uploader.clone(), raw_title.clone())
    };

    let duration_ms = sound
        .get("duration")
        .or_else(|| sound.get("full_duration"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);

    let cover_url = sound
        .get("artwork_url")
        .and_then(|v| v.as_str())
        .or_else(|| sound.pointer("/user/avatar_url").and_then(|v| v.as_str()))
        .map(|u| u.replace("-large.", "-t500x500."));

    let sc_id = sound
        .get("id")
        .and_then(|v| v.as_u64())
        .map(|n| n.to_string());

    let sc_permalink_url = sound
        .get("permalink_url")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let streamable_ok = sound.get("streamable").and_then(|v| v.as_bool()) != Some(false);
    let policy_ok = sound.get("policy").and_then(|v| v.as_str()) != Some("BLOCK");
    let state_ok = sound.get("state").and_then(|v| v.as_str()) != Some("failed");
    let sc_playable = streamable_ok && policy_ok && state_ok && pick_best_sc_transcoding(sound).is_some();
    let is_explicit = sound
        .pointer("/publisher_metadata/explicit")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    Some((
        ParsedExternalTrack {
            title,
            artist,
            album: album_fallback.to_string(),
            duration_seconds: duration_ms / 1000,
            cover_url,
            sc_id,
            sc_permalink_url,
            sc_playable,
            is_explicit,
        },
        raw_title,
        uploader,
    ))
}

fn parse_soundcloud_input(input: &str) -> Result<(String, Vec<ParsedExternalTrack>), String> {
    let url = input.trim();
    let (_, html) = fetch_html_with_final_url(url)?;
    let hydration = extract_sc_hydration(&html)
        .ok_or_else(|| "Не удалось разобрать страницу SoundCloud. Убедитесь, что ссылка публичная.".to_string())?;

    let mut playlist_name = "Импорт из SoundCloud".to_string();
    let mut entries = Vec::new();
    let mut missing_ids: Vec<String> = Vec::new();

    for item in &hydration {
        let kind = item.get("hydratable").and_then(|v| v.as_str()).unwrap_or("");
        let data = item.get("data").unwrap_or(&Value::Null);

        if kind == "playlist" {
            if let Some(t) = data.get("title").and_then(|v| v.as_str()).map(clean_text) {
                if !t.is_empty() {
                    playlist_name = t;
                }
            }
            if let Some(tracks) = data.get("tracks").and_then(|v| v.as_array()) {
                for tr in tracks.iter().take(MAX_IMPORT_TRACKS) {
                    if let Some((parsed, _, _)) = parse_sc_sound_value(tr, &playlist_name) {
                        entries.push(parsed);
                    } else if let Some(id) = tr.get("id").and_then(|v| v.as_u64()) {
                        missing_ids.push(id.to_string());
                    }
                }
            }
            break;
        } else if kind == "sound" {
            if let Some((parsed, _, _)) = parse_sc_sound_value(data, "SoundCloud") {
                playlist_name = parsed.title.clone();
                entries.push(parsed);
            }
        }
    }

    if !missing_ids.is_empty() {
        if let Ok(cid) = get_soundcloud_client_id(Some(&html)) {
            for chunk in missing_ids.chunks(40) {
                if entries.len() >= MAX_IMPORT_TRACKS {
                    break;
                }
                let ids_joined = chunk.join(",");
                let api_url = format!(
                    "https://api-v2.soundcloud.com/tracks?ids={}&client_id={}",
                    ids_joined, cid
                );
                if let Ok(resp) = providers::shared_http_client()
                    .get(&api_url)
                    .header("User-Agent", BROWSER_UA)
                    .timeout(Duration::from_secs(15))
                    .send()
                {
                    if let Ok(arr) = resp.json::<Vec<Value>>() {
                        for tr in arr {
                            if entries.len() >= MAX_IMPORT_TRACKS {
                                break;
                            }
                            if let Some((parsed, _, _)) = parse_sc_sound_value(&tr, &playlist_name) {
                                entries.push(parsed);
                            }
                        }
                    }
                }
            }
        }
    }

    if entries.is_empty() {
        return Err("В ссылке SoundCloud не найдено доступных треков.".to_string());
    }

    Ok((playlist_name, entries))
}

fn parse_text_track_list(input: &str) -> Result<(String, Vec<ParsedExternalTrack>), String> {
    let mut entries = Vec::new();
    for raw_line in input.lines() {
        if entries.len() >= MAX_IMPORT_TRACKS {
            break;
        }
        let mut line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        line = line.trim_start_matches(['•', '*', ' ']);
        let digits_len = line.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digits_len > 0 {
            let after_digits = &line[digits_len..];
            if let Some(rest) = after_digits
                .strip_prefix('.')
                .or_else(|| after_digits.strip_prefix(')'))
            {
                if rest.starts_with(' ') || rest.starts_with('\t') {
                    line = rest.trim_start();
                }
            }
        }
        if line.is_empty() {
            continue;
        }
        let (artist, title) = if let Some((a, t)) = line
            .split_once(" — ")
            .or_else(|| line.split_once(" – "))
            .or_else(|| line.split_once(" - "))
        {
            (a.trim().to_string(), t.trim().to_string())
        } else {
            (String::new(), line.to_string())
        };
        if title.is_empty() {
            continue;
        }
        entries.push(ParsedExternalTrack {
            title,
            artist,
            album: "Импортированный список".to_string(),
            duration_seconds: 0,
            cover_url: None,
            sc_id: None,
            sc_permalink_url: None,
            sc_playable: false,
                    is_explicit: false,
        });
    }

    if entries.is_empty() {
        return Err("Вставьте ссылку Spotify / SoundCloud или список треков вида «Исполнитель - Название»".to_string());
    }

    Ok(("Импортированный плейлист".to_string(), entries))
}

fn build_sc_track_item(
    sc_id: Option<&str>,
    permalink: Option<&str>,
    meta_source: &ParsedExternalTrack,
    duration_fallback: u64,
    cover_fallback: Option<String>,
    origin_source: &str,
) -> Option<TrackItem> {
    let id_part = sc_id.unwrap_or("");
    let perm_part = permalink.unwrap_or("");
    if id_part.is_empty() && perm_part.is_empty() {
        return None;
    }
    let id = if !id_part.is_empty() {
        format!("sc-{}", id_part)
    } else {
        let hash = format!(
            "{:x}",
            md5::compute(format!("{}:{}", meta_source.artist, meta_source.title).as_bytes())
        );
        format!("sc-{}", &hash[..12])
    };
    let audio_url = format!("sc://{}|{}", id_part, perm_part);
    let artist_label = if meta_source.artist.is_empty() {
        "SoundCloud".to_string()
    } else {
        meta_source.artist.clone()
    };
    let primary_artist = artist_label
        .split(',')
        .next()
        .unwrap_or(&artist_label)
        .trim();
    let sc_artist_id = if !is_unknown_artist(primary_artist) {
        Some(format!("sc-artist-name:{}", primary_artist))
    } else {
        None
    };

    Some(TrackItem {
        id,
        title: meta_source.title.clone(),
        artist: artist_label,
        album: meta_source.album.clone(),
        duration_seconds: if meta_source.duration_seconds > 0 {
            meta_source.duration_seconds
        } else {
            duration_fallback
        },
        source_type: "soundcloud".to_string(),
        audio_url,
        cover_url: meta_source.cover_url.clone().or(cover_fallback),
        is_favorite: false,
        favorited_at: None,
        artist_id: sc_artist_id,
        origin_source: Some(origin_source.to_string()),
        is_explicit: meta_source.is_explicit,
    })
}

fn search_soundcloud_fallback(
    entry: &ParsedExternalTrack,
    origin_source: &str,
) -> Option<TrackItem> {
    search_soundcloud_fallback_cancellable(entry, origin_source, None)
}

fn search_soundcloud_fallback_cancellable(
    entry: &ParsedExternalTrack,
    origin_source: &str,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Option<TrackItem> {
    if is_gen_cancelled(cancel) {
        return None;
    }
    let clean_title = strip_brackets(&entry.title);
    let has_artist = !is_unknown_artist(&entry.artist);
    let query = if !has_artist {
        clean_title.clone()
    } else {
        format!("{} {}", entry.artist, clean_title)
    };

    let json = sc_api_get_json_cancellable(
        "https://api-v2.soundcloud.com/search/tracks",
        &[("q", query.as_str()), ("limit", "15")],
        10,
        cancel,
    )?;
    let collection = json.get("collection").and_then(|v| v.as_array())?;

    let mut best: Option<(f32, TrackItem)> = None;
    for item in collection {
        let Some((parsed, raw_title, uploader)) = parse_sc_sound_value(item, &entry.album) else {
            continue;
        };
        if !parsed.sc_playable {
            continue;
        }
        // Отбрасываем короткие сниппеты < 35 сек (если оригинал длиннее)
        if entry.duration_seconds >= 60 && parsed.duration_seconds > 0 && parsed.duration_seconds < 35 {
            continue;
        }
        if entry.duration_seconds > 0 && parsed.duration_seconds > 0 {
            if entry.duration_seconds.abs_diff(parsed.duration_seconds) > 40 {
                continue;
            }
        }

        let title_score = token_match_score(&entry.title, &parsed.title)
            .max(token_match_score(&clean_title, &strip_brackets(&parsed.title)))
            .max(token_match_score(&clean_title, &strip_brackets(&raw_title)));

        let artist_score = if !has_artist {
            0.75
        } else {
            let direct = artist_match_score(&entry.artist, &parsed.artist)
                .max(artist_match_score(&entry.artist, &uploader));
            let in_combined = text_contains_artist_whole_words(
                &entry.artist,
                &format!("{} {}", raw_title, uploader),
            );
            direct.max(in_combined)
        };

        // Жёсткий фильтр по артисту и названию
        if has_artist && artist_score < 0.70 {
            continue;
        }
        if title_score < 0.60 {
            continue;
        }

        let mut score = title_score * 0.55 + artist_score * 0.45;

        if has_unwanted_variant(&entry.title, &raw_title) {
            score -= 0.45;
        }

        if entry.duration_seconds > 0 && parsed.duration_seconds > 0 {
            let diff = entry.duration_seconds.abs_diff(parsed.duration_seconds);
            if diff <= 5 {
                score += 0.25;
            } else if diff <= 15 {
                score += 0.12;
            } else if diff > 25 {
                score -= 0.15;
            }
        }

        // Небольшой бонус официальному каналу артиста
        if has_artist && artist_match_score(&entry.artist, &uploader) >= 0.95 {
            score += 0.10;
        }

        if score >= 0.60 {
            if let Some(tr) = build_sc_track_item(
                parsed.sc_id.as_deref(),
                parsed.sc_permalink_url.as_deref(),
                entry,
                parsed.duration_seconds,
                parsed.cover_url,
                origin_source,
            ) {
                if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                    best = Some((score, tr));
                }
            }
        }
    }

    best.map(|(_, tr)| tr)
}

fn match_entry_on_yandex(
    token: &str,
    entry: &ParsedExternalTrack,
    origin_source: &str,
) -> Option<TrackItem> {
    if token.trim().is_empty() {
        return None;
    }
    let clean_title = strip_brackets(&entry.title);
    let has_artist = !is_unknown_artist(&entry.artist);
    let query = if !has_artist {
        clean_title.clone()
    } else {
        format!("{} {}", entry.artist, clean_title)
    };

    let candidates = providers::search_yandex(token, &query).ok()?;
    let mut best: Option<(f32, TrackItem)> = None;

    for cand in candidates.into_iter().take(10) {
        let title_score = token_match_score(&entry.title, &cand.title)
            .max(token_match_score(&clean_title, &strip_brackets(&cand.title)));
        let artist_score = if !has_artist {
            0.75
        } else {
            artist_match_score(&entry.artist, &cand.artist)
        };

        // ЖЁСТКИЙ барьер: если артист известен, он ОБЯЗАН совпасть (никаких Пропаганд/FaceOFF вместо FACE!)
        if has_artist && artist_score < 0.70 {
            continue;
        }
        if title_score < 0.65 {
            continue;
        }

        if entry.duration_seconds > 0 && cand.duration_seconds > 0 {
            let diff = entry.duration_seconds.abs_diff(cand.duration_seconds);
            if diff > 30 && !(title_score >= 0.95 && artist_score >= 0.95 && diff <= 45) {
                continue;
            }
        }

        let mut score = title_score * 0.55 + artist_score * 0.45;
        if has_unwanted_variant(&entry.title, &cand.title) {
            score -= 0.40;
        }
        if entry.duration_seconds > 0 && cand.duration_seconds > 0 {
            let diff = entry.duration_seconds.abs_diff(cand.duration_seconds);
            if diff <= 5 {
                score += 0.15;
            } else if diff <= 15 {
                score += 0.05;
            }
        }

        if score >= 0.68 {
            if best.as_ref().map(|(s, _)| score > *s).unwrap_or(true) {
                let mut stamped = cand;
                stamped.origin_source = Some(origin_source.to_string());
                if stamped.cover_url.is_none() {
                    stamped.cover_url = entry.cover_url.clone();
                }
                best = Some((score, stamped));
            }
        }
    }

    best.map(|(_, tr)| tr)
}

fn fetch_sc_track_json_fresh(id_part: &str, perm_part: &str, cid: &str) -> Result<Value, String> {
    let mut auth_err: Option<String> = None;
    if !id_part.is_empty() && id_part.chars().all(|c| c.is_ascii_digit()) {
        let url = format!(
            "https://api-v2.soundcloud.com/tracks/{}?client_id={}",
            id_part, cid
        );
        match providers::shared_http_client()
            .get(&url)
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(12))
            .send()
        {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    if let Ok(val) = resp.json::<Value>() {
                        return Ok(val);
                    }
                } else if status.as_u16() == 401 || status.as_u16() == 403 {
                    auth_err = Some(format!("SoundCloud API HTTP {}", status.as_u16()));
                }
            }
            Err(e) => {
                if e.is_timeout() || e.is_connect() || e.is_request() {
                    providers::rebuild_shared_http_client();
                }
            }
        }
    }

    if perm_part.starts_with("http://") || perm_part.starts_with("https://") {
        let resp = providers::shared_http_client()
            .get("https://api-v2.soundcloud.com/resolve")
            .query(&[("url", perm_part), ("client_id", cid)])
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(12))
            .send()
            .map_err(|e| {
                if e.is_timeout() || e.is_connect() || e.is_request() {
                    providers::rebuild_shared_http_client();
                }
                format!("Ошибка резолва SoundCloud: {}", e)
            })?
            .error_for_status()
            .map_err(|e| format!("SoundCloud resolve error: {}", e))?;
        return resp.json::<Value>().map_err(|e| e.to_string());
    }

    if let Some(err) = auth_err {
        return Err(err);
    }

    Err("Не указан идентификатор трека SoundCloud".to_string())
}

fn parse_mp4_boxes(data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut boxes = Vec::new();
    let mut offset = 0usize;
    while offset + 8 <= data.len() {
        let size32 = u32::from_be_bytes([
            data[offset],
            data[offset + 1],
            data[offset + 2],
            data[offset + 3],
        ]) as usize;
        let kind = [
            data[offset + 4],
            data[offset + 5],
            data[offset + 6],
            data[offset + 7],
        ];
        let (box_size, header_len) = if size32 == 1 {
            if offset + 16 > data.len() {
                break;
            }
            let size64 = u64::from_be_bytes([
                data[offset + 8],
                data[offset + 9],
                data[offset + 10],
                data[offset + 11],
                data[offset + 12],
                data[offset + 13],
                data[offset + 14],
                data[offset + 15],
            ]);
            let Ok(size_usize) = usize::try_from(size64) else {
                break;
            };
            (size_usize, 16usize)
        } else if size32 == 0 {
            (data.len() - offset, 8usize)
        } else {
            (size32, 8usize)
        };
        if box_size < header_len || box_size > data.len().saturating_sub(offset) {
            break;
        }
        boxes.push((kind, &data[offset + header_len..offset + box_size]));
        offset += box_size;
    }
    boxes
}

fn find_box<'a>(data: &'a [u8], target: &[u8; 4]) -> Option<&'a [u8]> {
    parse_mp4_boxes(data)
        .into_iter()
        .find(|(k, _)| k == target)
        .map(|(_, body)| body)
}

/// Извлекает (audio_object_type, sampling_freq_index, channel_config) из `init.mp4` (`esds` AudioSpecificConfig).
fn parse_aac_config_from_init(init_mp4: &[u8]) -> (u8, u8, u8) {
    let fallback = (2u8, 4u8, 2u8); // AAC-LC, 44100 Hz, Stereo
    let Some(moov) = find_box(init_mp4, b"moov") else {
        return fallback;
    };
    let Some(trak) = find_box(moov, b"trak") else {
        return fallback;
    };
    let Some(mdia) = find_box(trak, b"mdia") else {
        return fallback;
    };
    let Some(minf) = find_box(mdia, b"minf") else {
        return fallback;
    };
    let Some(stbl) = find_box(minf, b"stbl") else {
        return fallback;
    };
    let Some(stsd) = find_box(stbl, b"stsd") else {
        return fallback;
    };
    // stsd: 4 bytes version/flags + 4 bytes entry_count
    if stsd.len() <= 8 {
        return fallback;
    }
    let Some(mp4a) = find_box(&stsd[8..], b"mp4a") else {
        return fallback;
    };
    // mp4a AudioSampleEntry header is 28 bytes before child boxes (esds)
    if mp4a.len() <= 28 {
        return fallback;
    }
    let Some(esds) = find_box(&mp4a[28..], b"esds") else {
        return fallback;
    };
    // Ищем DecoderSpecificInfo tag (0x05) внутри esds (после 4-байтного version/flags)
    let body = if esds.len() > 4 { &esds[4..] } else { esds };
    for i in 0..body.len().saturating_sub(3) {
        if body[i] == 0x05 {
            // Пропускаем variable-length size (0x80 continuation bytes)
            let mut pos = i + 1;
            let mut size = 0usize;
            for _ in 0..4 {
                if pos >= body.len() {
                    break;
                }
                let b = body[pos];
                pos += 1;
                size = (size << 7) | ((b & 0x7F) as usize);
                if (b & 0x80) == 0 {
                    break;
                }
            }
            if size >= 2 && pos + 2 <= body.len() {
                let b0 = body[pos];
                let b1 = body[pos + 1];
                let obj_type = (b0 >> 3) & 0x1F;
                let freq_idx = ((b0 & 0x07) << 1) | ((b1 >> 7) & 0x01);
                let channels = (b1 >> 3) & 0x0F;
                if (1..=4).contains(&obj_type) && freq_idx <= 12 && (1..=7).contains(&channels) {
                    return (obj_type, freq_idx, channels);
                }
            }
        }
    }
    fallback
}

fn extract_trun_sample_sizes(moof: &[u8]) -> Vec<usize> {
    let mut sizes = Vec::new();
    for (k, traf) in parse_mp4_boxes(moof) {
        if &k != b"traf" {
            continue;
        }
        let mut default_sample_size = 0usize;
        if let Some(tfhd) = find_box(traf, b"tfhd") {
            if tfhd.len() >= 8 {
                let flags = u32::from_be_bytes([0, tfhd[1], tfhd[2], tfhd[3]]);
                let mut p = 8usize;
                if (flags & 0x000001) != 0 {
                    p += 8; // base_data_offset
                }
                if (flags & 0x000002) != 0 {
                    p += 4; // sample_description_index
                }
                if (flags & 0x000008) != 0 {
                    p += 4; // default_sample_duration
                }
                if (flags & 0x000010) != 0 && p + 4 <= tfhd.len() {
                    default_sample_size =
                        u32::from_be_bytes([tfhd[p], tfhd[p + 1], tfhd[p + 2], tfhd[p + 3]])
                            as usize;
                }
            }
        }
        for (tk, trun) in parse_mp4_boxes(traf) {
            if &tk != b"trun" || trun.len() < 8 {
                continue;
            }
            let flags = u32::from_be_bytes([0, trun[1], trun[2], trun[3]]);
            let sample_count =
                u32::from_be_bytes([trun[4], trun[5], trun[6], trun[7]]) as usize;
            let mut p = 8usize;
            if (flags & 0x000001) != 0 {
                p += 4; // data_offset
            }
            if (flags & 0x000004) != 0 {
                p += 4; // first_sample_flags
            }
            let has_dur = (flags & 0x000100) != 0;
            let has_size = (flags & 0x000200) != 0;
            let has_flags = (flags & 0x000400) != 0;
            let has_cto = (flags & 0x000800) != 0;
            let max_samples = sample_count.min(200_000);
            for _ in 0..max_samples {
                if has_dur {
                    if p + 4 > trun.len() {
                        break;
                    }
                    p += 4;
                }
                let sample_size = if has_size {
                    if p + 4 > trun.len() {
                        break;
                    }
                    let s = u32::from_be_bytes([trun[p], trun[p + 1], trun[p + 2], trun[p + 3]])
                        as usize;
                    p += 4;
                    s
                } else {
                    default_sample_size
                };
                if has_flags {
                    if p + 4 > trun.len() {
                        break;
                    }
                    p += 4;
                }
                if has_cto {
                    if p + 4 > trun.len() {
                        break;
                    }
                    p += 4;
                }
                if sample_size > 0 {
                    sizes.push(sample_size);
                }
            }
        }
    }
    sizes
}

fn write_adts_frame(out: &mut Vec<u8>, obj_type: u8, freq_idx: u8, channels: u8, frame: &[u8]) {
    let frame_len = frame.len() + 7;
    if frame_len > 0x1FFF {
        return;
    }
    let profile = obj_type.saturating_sub(1) & 0x03;
    let hdr = [
        0xFF,
        0xF1, // MPEG-4, Layer 0, no CRC
        ((profile & 0x03) << 6) | ((freq_idx & 0x0F) << 2) | ((channels >> 2) & 0x01),
        ((channels & 0x03) << 6) | (((frame_len >> 11) & 0x03) as u8),
        ((frame_len >> 3) & 0xFF) as u8,
        ((((frame_len & 0x07) as u8) << 5) | 0x1F),
        0xFC,
    ];
    out.extend_from_slice(&hdr);
    out.extend_from_slice(frame);
}

/// Конвертирует fMP4 HLS сегменты (init.mp4 + dataXXX.m4s) в чистый ADTS AAC поток для rodio/symphonia.
fn convert_fmp4_segments_to_adts(segments: &[Vec<u8>]) -> Option<Vec<u8>> {
    let first = segments.first()?;
    if first.len() < 8 || &first[4..8] != b"ftyp" {
        return None;
    }
    let (obj_type, freq_idx, channels) = parse_aac_config_from_init(first);
    let mut out = Vec::with_capacity(segments.iter().map(|s| s.len()).sum());

    for seg in segments {
        let boxes = parse_mp4_boxes(seg);
        let mut pending_sizes: Vec<usize> = Vec::new();
        for (kind, body) in boxes {
            if &kind == b"moof" {
                pending_sizes = extract_trun_sample_sizes(body);
            } else if &kind == b"mdat" && !pending_sizes.is_empty() {
                let mut pos = 0usize;
                for sz in pending_sizes.drain(..) {
                    if sz > body.len().saturating_sub(pos) {
                        break;
                    }
                    write_adts_frame(&mut out, obj_type, freq_idx, channels, &body[pos..pos + sz]);
                    pos += sz;
                }
            }
        }
    }

    if out.len() > 1024 {
        Some(out)
    } else {
        None
    }
}

fn download_hls_segments(
    m3u8_url: &str,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<Vec<u8>, String> {
    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }
    let resp = providers::shared_http_client()
        .get(m3u8_url)
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(20))
        .send()
        .map_err(|e| {
            if e.is_timeout() || e.is_connect() || e.is_request() {
                providers::rebuild_shared_http_client();
            }
            format!("Ошибка загрузки HLS манифеста: {}", e)
        })?
        .error_for_status()
        .map_err(|e| format!("SoundCloud HLS ошибка: {}", e))?;
    let m3u8_text = resp.text().map_err(|e| e.to_string())?;
    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }

    let mut urls: Vec<String> = Vec::new();
    let base_url = reqwest::Url::parse(m3u8_url).ok();
    for raw_line in m3u8_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri_idx) = rest.find("URI=\"") {
                let after = &rest[uri_idx + 5..];
                if let Some(end_q) = after.find('"') {
                    let init_uri = &after[..end_q];
                    if init_uri.starts_with("https://") {
                        urls.push(init_uri.to_string());
                    } else if let Some(resolved) = base_url.as_ref().and_then(|b| b.join(init_uri).ok()) {
                        if resolved.scheme() == "https" {
                            urls.push(resolved.to_string());
                        }
                    }
                }
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with("https://") {
            urls.push(line.to_string());
        } else if let Some(resolved) = base_url.as_ref().and_then(|b| b.join(line).ok()) {
            if resolved.scheme() == "https" {
                urls.push(resolved.to_string());
            }
        }
    }

    if urls.is_empty() {
        return Err("В HLS плейлисте SoundCloud не найдены аудио-сегменты".to_string());
    }

    // Скачиваем сегменты параллельно в 4 потока с лимитом сегментов и общего объёма (150 МБ)
    const MAX_HLS_SEGMENTS: usize = 1200;
    const MAX_HLS_TOTAL_BYTES: usize = 150 * 1024 * 1024;
    if urls.len() > MAX_HLS_SEGMENTS {
        return Err("Слишком длинный HLS-поток SoundCloud".to_string());
    }
    let total = urls.len();
    let results: Mutex<Vec<Option<Vec<u8>>>> = Mutex::new(vec![None; total]);
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let total_downloaded = std::sync::atomic::AtomicUsize::new(0);
    let overflowed = std::sync::atomic::AtomicBool::new(false);
    let worker_count = total.min(4);

    std::thread::scope(|s| {
        for _ in 0..worker_count {
            let urls_ref = &urls;
            let res_ref = &results;
            let idx_ref = &next_idx;
            let bytes_ref = &total_downloaded;
            let ovf_ref = &overflowed;
            s.spawn(move || loop {
                if ovf_ref.load(std::sync::atomic::Ordering::Relaxed) || is_gen_cancelled(cancel) {
                    break;
                }
                let i = idx_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= urls_ref.len() {
                    break;
                }
                let seg_url = &urls_ref[i];
                for _attempt in 0..2 {
                    if is_gen_cancelled(cancel) {
                        break;
                    }
                    match providers::shared_http_client()
                        .get(seg_url)
                        .header("User-Agent", BROWSER_UA)
                        .timeout(Duration::from_secs(15))
                        .send()
                    {
                        Ok(r) => {
                            if let Ok(ok_r) = r.error_for_status() {
                                if let Ok(b) = ok_r.bytes() {
                                    if !b.is_empty() {
                                        let prev = bytes_ref
                                            .fetch_add(b.len(), std::sync::atomic::Ordering::Relaxed);
                                        if prev.saturating_add(b.len()) > MAX_HLS_TOTAL_BYTES {
                                            ovf_ref.store(true, std::sync::atomic::Ordering::Relaxed);
                                            break;
                                        }
                                        if let Ok(mut guard) = res_ref.lock() {
                                            guard[i] = Some(b.to_vec());
                                        }
                                        break;
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            if e.is_timeout() || e.is_connect() || e.is_request() {
                                providers::rebuild_shared_http_client();
                            }
                        }
                    }
                }
            });
        }
    });

    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }
    if overflowed.load(std::sync::atomic::Ordering::Relaxed) {
        return Err("Аудиопоток SoundCloud превысил лимит 150 МБ".to_string());
    }

    let raw_chunks = results.into_inner().map_err(|e| e.to_string())?;
    let mut segments: Vec<Vec<u8>> = Vec::with_capacity(raw_chunks.len());
    for (idx, seg_opt) in raw_chunks.into_iter().enumerate() {
        let Some(bytes) = seg_opt else {
            return Err(format!("Не удалось загрузить сегмент SoundCloud #{}", idx));
        };
        segments.push(bytes);
    }

    // Если это fMP4/AAC HLS (init.mp4 + .m4s) — перепаковываем в чистый ADTS AAC (без потери качества)
    if let Some(adts_aac) = convert_fmp4_segments_to_adts(&segments) {
        return Ok(adts_aac);
    }

    // Иначе (например MP3 HLS) — склеиваем напрямую
    let mut combined = Vec::with_capacity(segments.iter().map(|s| s.len()).sum());
    for seg in segments {
        combined.extend_from_slice(&seg);
    }
    Ok(combined)
}

pub enum ResolvedAudioSource {
    ProgressiveUrl(String),
    Bytes(Vec<u8>),
}

/// Разрешает аудиопоток SoundCloud: для progressive-MP3 возвращает прямой URL (для потокового воспроизведения), для HLS — скачивает сегменты.
pub fn resolve_soundcloud_audio_source(sc_audio_url: &str) -> Result<ResolvedAudioSource, String> {
    resolve_soundcloud_audio_source_cancellable(sc_audio_url, None)
}

pub fn resolve_soundcloud_audio_source_cancellable(
    sc_audio_url: &str,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<ResolvedAudioSource, String> {
    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }
    let payload = sc_audio_url
        .strip_prefix("sc://")
        .ok_or_else(|| "Неверный формат ссылки SoundCloud".to_string())?;
    let (first_part, second_part) = payload.split_once('|').unwrap_or((payload, ""));

    let mut resolved_stream: Option<(bool, String)> = None;
    let mut last_err = String::new();
    for attempt in 0..2 {
        if is_gen_cancelled(cancel) {
            return Err("cancelled".to_string());
        }
        let cid = get_soundcloud_client_id_cancellable(None, cancel)?;
        if is_gen_cancelled(cancel) {
            return Err("cancelled".to_string());
        }
        let sound = match fetch_sc_track_json_fresh(first_part, second_part, &cid) {
            Ok(s) => s,
            Err(e) => {
                if attempt == 0 && (e.contains("401") || e.contains("403")) {
                    invalidate_soundcloud_client_id();
                    continue;
                }
                return Err(e);
            }
        };
        let tc = pick_best_sc_transcoding(&sound)
            .ok_or_else(|| "У этого трека SoundCloud нет доступного незашифрованного потока".to_string())?;

        let mut media_url = format!(
            "{}{}client_id={}",
            tc.url,
            if tc.url.contains('?') { '&' } else { '?' },
            cid
        );
        if let Some(auth) = sound
            .get("track_authorization")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            media_url.push_str("&track_authorization=");
            media_url.push_str(auth);
        }

        let resp = providers::shared_http_client()
            .get(&media_url)
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(12))
            .send()
            .map_err(|e| {
                if e.is_timeout() || e.is_connect() || e.is_request() {
                    providers::rebuild_shared_http_client();
                }
                format!("Ошибка запроса потока SoundCloud: {}", e)
            })?;
        if (resp.status().as_u16() == 401 || resp.status().as_u16() == 403) && attempt == 0 {
            invalidate_soundcloud_client_id();
            continue;
        }
        let ok_resp = match resp.error_for_status() {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("SoundCloud вернул ошибку: {}", e);
                break;
            }
        };
        let stream_json = ok_resp.json::<Value>().map_err(|e| e.to_string())?;
        if let Some(u) = stream_json.get("url").and_then(|v| v.as_str()) {
            resolved_stream = Some((tc.is_hls || u.contains(".m3u8"), u.to_string()));
            break;
        }
    }

    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }

    let (is_hls, resolved_url) = resolved_stream.ok_or_else(|| {
        if last_err.is_empty() {
            "SoundCloud не вернул ссылку на аудиопоток".to_string()
        } else {
            last_err
        }
    })?;

    if is_hls {
        Ok(ResolvedAudioSource::Bytes(download_hls_segments(
            &resolved_url,
            cancel,
        )?))
    } else {
        Ok(ResolvedAudioSource::ProgressiveUrl(resolved_url))
    }
}

/// Загружает полные декодируемые байты аудио (MP3 или fMP4/AAC 160k) для трека `sc://...`.
pub fn download_soundcloud_audio_bytes(sc_audio_url: &str) -> Result<Vec<u8>, String> {
    download_soundcloud_audio_bytes_cancellable(sc_audio_url, None)
}

pub fn download_soundcloud_audio_bytes_cancellable(
    sc_audio_url: &str,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<Vec<u8>, String> {
    match resolve_soundcloud_audio_source_cancellable(sc_audio_url, cancel)? {
        ResolvedAudioSource::Bytes(buf) => Ok(buf),
        ResolvedAudioSource::ProgressiveUrl(resolved_url) => {
            use std::io::Read;
            const MAX_SC_BYTES: u64 = 150 * 1024 * 1024;
            let audio_resp = providers::shared_http_client()
                .get(&resolved_url)
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(45))
                .send()
                .map_err(|e| format!("Ошибка загрузки аудио SoundCloud: {}", e))?
                .error_for_status()
                .map_err(|e| format!("Ошибка сервера SoundCloud: {}", e))?;
            if let Some(len) = audio_resp.content_length() {
                if len > MAX_SC_BYTES {
                    return Err("Аудиопоток SoundCloud превысил лимит 150 МБ".to_string());
                }
            }
            let mut buf = Vec::new();
            audio_resp
                .take(MAX_SC_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| e.to_string())?;
            if (buf.len() as u64) > MAX_SC_BYTES {
                return Err("Аудиопоток SoundCloud превысил лимит 150 МБ".to_string());
            }
            if buf.is_empty() {
                return Err("Получен пустой аудиопоток SoundCloud".to_string());
            }
            Ok(buf)
        }
    }
}

pub fn import_external_tracks(
    raw_input: &str,
    yandex_token: &str,
) -> Result<ExternalImportResult, String> {
    let trimmed = raw_input.trim();
    if trimmed.is_empty() {
        return Err("Вставьте ссылку на плейлист/трек Spotify или SoundCloud".to_string());
    }

    if trimmed.trim_start_matches('\u{feff}').starts_with("#EXTM3U")
        || trimmed.lines().any(|l| l.trim_start().starts_with("#EXTINF:"))
    {
        let (pl_name, entries) = parse_m3u_content(trimmed);
        return resolve_m3u_entries(
            entries,
            pl_name.unwrap_or_else(|| "Импорт .m3u8".to_string()),
            None,
            None,
            HashMap::new(),
            yandex_token,
        );
    }

    // Поддерживаем как одну ссылку, так и несколько ссылок построчно
    let lines: Vec<&str> = trimmed
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let is_allowed_host = |host: &str, domain: &str| -> bool {
        host == domain || host.ends_with(&format!(".{}", domain))
    };
    let is_external_link = |s: &str| -> bool {
        let low = s.to_lowercase();
        if low.starts_with("spotify:") {
            return true;
        }
        let Ok(parsed) = reqwest::Url::parse(s) else {
            return false;
        };
        if parsed.scheme() != "https" {
            return false;
        }
        let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
            return false;
        };
        is_allowed_host(&host, "spotify.com")
            || is_allowed_host(&host, "spotify.link")
            || is_allowed_host(&host, "spoti.fi")
            || is_allowed_host(&host, "soundcloud.com")
            || is_allowed_host(&host, "sndcdn.com")
    };
    let resolve_short_link = |raw: &str| -> String {
        let Ok(parsed) = reqwest::Url::parse(raw) else {
            return raw.to_string();
        };
        if parsed.scheme() != "https" {
            return raw.to_string();
        }
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        if host == "spotify.link"
            || host == "spoti.fi"
            || host == "on.soundcloud.com"
        {
            if let Ok((final_url, _)) = fetch_html_with_final_url(raw) {
                if is_external_link(&final_url) {
                    return final_url;
                }
            }
        }
        raw.to_string()
    };

    let all_are_links = !lines.is_empty() && lines.iter().all(|l| is_external_link(l));

    let source: String;
    let playlist_name: String;
    let mut parsed_entries: Vec<ParsedExternalTrack> = Vec::new();

    if all_are_links && lines.len() > 1 {
        let mut has_sc = false;
        let mut has_sp = false;
        for line in lines {
            if parsed_entries.len() >= MAX_IMPORT_TRACKS {
                break;
            }
            let resolved_line = resolve_short_link(line);
            let low = resolved_line.to_lowercase();
            if low.contains("spotify.com") || low.starts_with("spotify:") {
                has_sp = true;
                if let Ok((_, items)) = parse_spotify_input(&resolved_line) {
                    parsed_entries.extend(items);
                }
            } else if low.contains("soundcloud.com") || low.contains("sndcdn.com") {
                has_sc = true;
                if let Ok((_, items)) = parse_soundcloud_input(&resolved_line) {
                    parsed_entries.extend(items);
                }
            }
        }
        if parsed_entries.is_empty() {
            return Err("Не удалось разобрать ни одну из вставленных ссылок".to_string());
        }
        source = if has_sc && !has_sp {
            "soundcloud".to_string()
        } else {
            "spotify".to_string()
        };
        playlist_name = if source == "soundcloud" {
            "Импорт из SoundCloud".to_string()
        } else {
            "Импорт из Spotify".to_string()
        };
    } else {
        let resolved_single = if is_external_link(trimmed) && lines.len() == 1 {
            resolve_short_link(trimmed)
        } else {
            trimmed.to_string()
        };
        let lower = resolved_single.to_lowercase();
        let (src, name, items) = if lower.contains("spotify.com") || lower.starts_with("spotify:") {
            let (name, items) = parse_spotify_input(&resolved_single)?;
            ("spotify".to_string(), name, items)
        } else if lower.contains("soundcloud.com") || lower.contains("sndcdn.com") {
            let (name, items) = parse_soundcloud_input(&resolved_single)?;
            ("soundcloud".to_string(), name, items)
        } else {
            let (name, items) = parse_text_track_list(trimmed)?;
            ("spotify".to_string(), name, items)
        };
        source = src;
        playlist_name = name;
        parsed_entries = items;
    }

    parsed_entries.truncate(MAX_IMPORT_TRACKS);
    let mut total_found = parsed_entries.len();
    let mut tracks = Vec::with_capacity(total_found);
    let mut matched_yandex = 0usize;
    let mut matched_soundcloud = 0usize;
    let mut unmatched = Vec::new();
    let mut seen_ids = HashSet::new();

    for entry in parsed_entries {
        if let Some(ym_track) = match_entry_on_yandex(yandex_token, &entry, &source) {
            if seen_ids.insert(ym_track.id.clone()) {
                tracks.push(ym_track);
                matched_yandex += 1;
            } else {
                total_found = total_found.saturating_sub(1);
            }
            continue;
        }

        if entry.sc_playable {
            if let Some(sc_direct) = build_sc_track_item(
                entry.sc_id.as_deref(),
                entry.sc_permalink_url.as_deref(),
                &entry,
                entry.duration_seconds,
                entry.cover_url.clone(),
                &source,
            ) {
                if seen_ids.insert(sc_direct.id.clone()) {
                    tracks.push(sc_direct);
                    matched_soundcloud += 1;
                } else {
                    total_found = total_found.saturating_sub(1);
                }
                continue;
            }
        }

        if let Some(sc_fallback) = search_soundcloud_fallback(&entry, &source) {
            if seen_ids.insert(sc_fallback.id.clone()) {
                tracks.push(sc_fallback);
                matched_soundcloud += 1;
            } else {
                total_found = total_found.saturating_sub(1);
            }
            continue;
        }

        let label = if entry.artist.is_empty() {
            entry.title.clone()
        } else {
            format!("{} — {}", entry.artist, entry.title)
        };
        unmatched.push(label);
    }

    Ok(ExternalImportResult {
        source,
        playlist_name,
        tracks,
        total_found,
        matched_yandex,
        matched_soundcloud,
        unmatched,
    })
}

#[derive(Debug, Clone)]
pub struct M3uEntry {
    pub location: String,
    pub duration_seconds: u64,
    pub artist: String,
    pub title: String,
}

fn split_extinf_display(display: &str) -> (String, String) {
    let trimmed = display.trim();
    if let Some((a, t)) = trimmed.split_once(" - ") {
        return (a.trim().to_string(), t.trim().to_string());
    }
    if let Some((a, t)) = trimmed.split_once(" — ") {
        return (a.trim().to_string(), t.trim().to_string());
    }
    (String::new(), trimmed.to_string())
}

pub fn parse_m3u_content(content: &str) -> (Option<String>, Vec<M3uEntry>) {
    let clean = content.trim_start_matches('\u{feff}');
    let mut playlist_name: Option<String> = None;
    let mut pending_extinf: Option<(u64, String, String)> = None;
    let mut entries = Vec::new();

    for raw_line in clean.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#PLAYLIST:") {
            let name = rest.trim();
            if !name.is_empty() {
                playlist_name = Some(name.to_string());
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (dur_str, display) = rest.split_once(',').unwrap_or((rest, ""));
            let dur = dur_str
                .trim()
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|d| *d > 0.0)
                .map(|d| d.round() as u64)
                .unwrap_or(0);
            let (artist, title) = split_extinf_display(display);
            pending_extinf = Some((dur, artist, title));
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let (duration_seconds, artist, title) = pending_extinf.take().unwrap_or((0, String::new(), String::new()));
        entries.push(M3uEntry {
            location: line.to_string(),
            duration_seconds,
            artist,
            title,
        });
        if entries.len() >= 5000 {
            break;
        }
    }

    (playlist_name, entries)
}

fn decode_file_uri_path(raw: &str) -> Option<PathBuf> {
    if let Ok(url) = reqwest::Url::parse(raw) {
        if url.scheme() == "file" {
            if let Ok(p) = url.to_file_path() {
                return Some(p);
            }
        }
    }
    let stripped = raw
        .strip_prefix("file:///")
        .or_else(|| raw.strip_prefix("file://"))?;
    let mut bytes = Vec::with_capacity(stripped.len());
    let raw_bytes = stripped.as_bytes();
    let mut i = 0;
    while i < raw_bytes.len() {
        if raw_bytes[i] == b'%' && i + 2 < raw_bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&raw_bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    bytes.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        bytes.push(raw_bytes[i]);
        i += 1;
    }
    Some(PathBuf::from(String::from_utf8_lossy(&bytes).into_owned()))
}

pub fn resolve_m3u_entries(
    entries: Vec<M3uEntry>,
    playlist_name: String,
    base_dir: Option<&Path>,
    covers_dir: Option<&Path>,
    db_cached: HashMap<String, TrackItem>,
    yandex_token: &str,
) -> Result<ExternalImportResult, String> {
    if entries.is_empty() {
        return Err("В файле .m3u8 не найдено ни одного трека".to_string());
    }

    let total_found = entries.len();
    let mut missing_ym_ids: Vec<String> = Vec::new();
    let mut seen_ym_ids: HashSet<String> = HashSet::new();
    for entry in &entries {
        if let Some(ym_id) = entry.location.strip_prefix("ym://").map(str::trim) {
            if !ym_id.is_empty()
                && !db_cached.contains_key(&entry.location)
                && seen_ym_ids.insert(ym_id.to_string())
            {
                missing_ym_ids.push(ym_id.to_string());
            }
        }
    }

    let mut resolved_ym_map: HashMap<String, TrackItem> = HashMap::new();
    if !missing_ym_ids.is_empty() {
        if let Ok(fetched) = providers::resolve_yandex_tracks_batched(yandex_token, &missing_ym_ids) {
            for tr in fetched {
                let raw_id = tr
                    .audio_url
                    .strip_prefix("ym://")
                    .unwrap_or_else(|| tr.id.strip_prefix("ym-").unwrap_or(&tr.id))
                    .to_string();
                if !raw_id.is_empty() {
                    resolved_ym_map.insert(raw_id, tr);
                }
            }
        }
    }

    let mut tracks: Vec<TrackItem> = Vec::with_capacity(entries.len());
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut matched_yandex = 0usize;
    let mut matched_soundcloud = 0usize;
    let mut unmatched: Vec<String> = Vec::new();
    let mut dedup_count = total_found;

    for entry in entries {
        let loc = entry.location.trim();
        let mut resolved: Option<TrackItem> = db_cached.get(loc).cloned();

        if resolved.is_none() {
            if let Some(ym_id) = loc.strip_prefix("ym://").map(str::trim) {
                resolved = resolved_ym_map.get(ym_id).cloned();
            } else if let Some(sc_rest) = loc.strip_prefix("sc://") {
                let (sc_id, permalink) = sc_rest.split_once('|').unwrap_or((sc_rest, ""));
                let parsed = ParsedExternalTrack {
                    title: if entry.title.is_empty() {
                        format!("SoundCloud {}", sc_id)
                    } else {
                        entry.title.clone()
                    },
                    artist: entry.artist.clone(),
                    album: "SoundCloud".to_string(),
                    duration_seconds: entry.duration_seconds,
                    cover_url: None,
                    sc_id: (!sc_id.trim().is_empty()).then(|| sc_id.trim().to_string()),
                    sc_permalink_url: (!permalink.trim().is_empty()).then(|| permalink.trim().to_string()),
                    sc_playable: true,
                    is_explicit: false,
                };
                resolved = build_sc_track_item(
                    parsed.sc_id.as_deref(),
                    parsed.sc_permalink_url.as_deref(),
                    &parsed,
                    entry.duration_seconds,
                    None,
                    "m3u8",
                );
            } else if loc.starts_with("http://") || loc.starts_with("https://") {
                let lower = loc.to_lowercase();
                if lower.contains("spotify.com") || lower.contains("soundcloud.com") {
                    if let Ok(sub) = import_external_tracks(loc, yandex_token) {
                        resolved = sub.tracks.into_iter().next();
                    }
                }
            } else {
                let candidate_path = if loc.to_lowercase().starts_with("file://") {
                    decode_file_uri_path(loc)
                } else {
                    let p = Path::new(loc);
                    if p.is_absolute() {
                        Some(p.to_path_buf())
                    } else {
                        base_dir.map(|d| d.join(p))
                    }
                };
                if let Some(ref p) = candidate_path {
                    if let Some(mut local_tr) = scanner::scan_single_file(p, covers_dir) {
                        if local_tr.artist == "Локальный исполнитель" && !entry.artist.is_empty() {
                            local_tr.artist = entry.artist.clone();
                        }
                        if local_tr.title == "Без названия" && !entry.title.is_empty() {
                            local_tr.title = entry.title.clone();
                        }
                        resolved = Some(local_tr);
                    }
                }
            }
        }

        // Если локальный файл не найден или ссылка не распознана, пробуем найти по #EXTINF
        if resolved.is_none() && !entry.title.is_empty() {
            let fallback_entry = ParsedExternalTrack {
                title: entry.title.clone(),
                artist: entry.artist.clone(),
                album: String::new(),
                duration_seconds: entry.duration_seconds,
                cover_url: None,
                sc_id: None,
                sc_permalink_url: None,
                sc_playable: false,
                is_explicit: false,
            };
            resolved = match_entry_on_yandex(yandex_token, &fallback_entry, "m3u8")
                .or_else(|| search_soundcloud_fallback(&fallback_entry, "m3u8"));
        }

        if let Some(tr) = resolved {
            if seen_ids.insert(tr.id.clone()) {
                if tr.source_type == "yandex" {
                    matched_yandex += 1;
                } else if tr.source_type == "soundcloud" {
                    matched_soundcloud += 1;
                }
                tracks.push(tr);
            } else {
                dedup_count = dedup_count.saturating_sub(1);
            }
        } else {
            let label = if !entry.artist.is_empty() && !entry.title.is_empty() {
                format!("{} — {}", entry.artist, entry.title)
            } else if !entry.title.is_empty() {
                entry.title.clone()
            } else {
                loc.to_string()
            };
            unmatched.push(label);
        }
    }

    Ok(ExternalImportResult {
        source: "m3u8".to_string(),
        playlist_name,
        tracks,
        total_found: dedup_count,
        matched_yandex,
        matched_soundcloud,
        unmatched,
    })
}

/// Автоматический фоллбэк на SoundCloud для удалённого/недоступного трека Яндекс Музыки.
pub fn find_sc_fallback_for_track(
    artist: &str,
    title: &str,
    duration_seconds: u64,
) -> Option<String> {
    find_sc_fallback_for_track_cancellable(artist, title, duration_seconds, None)
}

pub fn find_sc_fallback_for_track_cancellable(
    artist: &str,
    title: &str,
    duration_seconds: u64,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Option<String> {
    if is_gen_cancelled(cancel) {
        return None;
    }
    let entry = ParsedExternalTrack {
        title: title.to_string(),
        artist: artist.to_string(),
        album: String::new(),
        duration_seconds,
        cover_url: None,
        sc_id: None,
        sc_permalink_url: None,
        sc_playable: false,
        is_explicit: false,
    };
    search_soundcloud_fallback_cancellable(&entry, "soundcloud", cancel).map(|tr| tr.audio_url)
}

pub fn resolve_soundcloud_fallback_for_meta_cancellable(
    artist: &str,
    title: &str,
    duration_seconds: u64,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<ResolvedAudioSource, String> {
    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }
    let clean_title = strip_brackets(title);
    let sc_url = find_sc_fallback_for_track_cancellable(artist, title, duration_seconds, cancel)
        .or_else(|| {
            if !is_gen_cancelled(cancel) && !clean_title.is_empty() && clean_title != title {
                find_sc_fallback_for_track_cancellable(artist, &clean_title, duration_seconds, cancel)
            } else {
                None
            }
        })
        .ok_or_else(|| format!("Не удалось найти аудиопоток для «{} — {}»", artist, title))?;
    resolve_soundcloud_audio_source_cancellable(&sc_url, cancel)
}

/// Поиск артистов и треков в каталоге SoundCloud (для артистов/треков, которых нет на Яндекс Музыке).
pub fn search_soundcloud_catalog(
    query: &str,
    limit: usize,
) -> (Vec<providers::SearchArtistItem>, Vec<TrackItem>) {
    let q = query.trim();
    if q.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let lim_str = limit.clamp(6, 25).to_string();

    let (users_val, tracks_val) = std::thread::scope(|s| {
        let h_users = s.spawn(|| {
            sc_api_get_json(
                "https://api-v2.soundcloud.com/search/users",
                &[("q", q), ("limit", "12")],
                6,
            )
        });
        let h_tracks = s.spawn(|| {
            sc_api_get_json(
                "https://api-v2.soundcloud.com/search/tracks",
                &[("q", q), ("limit", lim_str.as_str())],
                6,
            )
        });
        (h_users.join().ok().flatten(), h_tracks.join().ok().flatten())
    });

    let q_norm = normalize_match_str(q);
    let mut artists = Vec::new();
    let mut seen_artists = HashSet::new();
    if let Some(u_json) = users_val {
        if let Some(col) = u_json.get("collection").and_then(|v| v.as_array()) {
            for u in col {
                let Some(name) = u.get("username").and_then(|v| v.as_str()).map(clean_text) else {
                    continue;
                };
                if name.is_empty() {
                    continue;
                }
                let tracks_count = u.get("track_count").and_then(|v| v.as_u64()).unwrap_or(0);
                let followers = u.get("followers_count").and_then(|v| v.as_u64()).unwrap_or(0);
                let name_norm = normalize_match_str(&name);
                let prefix_or_contains = !q_norm.is_empty()
                    && q_norm.chars().count() >= 3
                    && (name_norm.starts_with(&q_norm) || name_norm.contains(&q_norm));
                let name_score = artist_match_score(q, &name);
                if name_score < 0.65 && !prefix_or_contains && (tracks_count == 0 || followers < 50) {
                    continue;
                }
                let key = name_norm;
                if !seen_artists.insert(key) {
                    continue;
                }
                let cover_url = u
                    .get("avatar_url")
                    .and_then(|v| v.as_str())
                    .map(|s| s.replace("-large.", "-t500x500."));
                let uid = u
                    .get("id")
                    .and_then(|v| v.as_u64())
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| name.clone());
                artists.push(providers::SearchArtistItem {
                    id: format!("sc-artist:{}", uid),
                    name,
                    cover_url,
                    tracks_count: tracks_count.max(1),
                });
            }
        }
    }

    let hide_ai = get_hide_ai_tracks();
    let mut tracks = Vec::new();
    let mut seen_keys = HashSet::new();
    if let Some(t_json) = tracks_val {
        if let Some(col) = t_json.get("collection").and_then(|v| v.as_array()) {
            for item in col {
                if hide_ai && is_ai_sc_track_json(item) {
                    continue;
                }
                let Some((parsed, _raw_title, _uploader)) = parse_sc_sound_value(item, "SoundCloud") else {
                    continue;
                };
                if !parsed.sc_playable || parsed.duration_seconds < 20 {
                    continue;
                }
                let dedup_key = format!(
                    "{}::{}",
                    normalize_match_str(&parsed.artist),
                    normalize_match_str(&strip_brackets(&parsed.title))
                );
                if !seen_keys.insert(dedup_key) {
                    continue;
                }
                if let Some(mut tr) = build_sc_track_item(
                    parsed.sc_id.as_deref(),
                    parsed.sc_permalink_url.as_deref(),
                    &parsed,
                    parsed.duration_seconds,
                    parsed.cover_url.clone(),
                    "soundcloud",
                ) {
                    if let Some(art) = artists
                        .iter()
                        .find(|a| artist_match_score(&a.name, &tr.artist) >= 0.85)
                    {
                        tr.artist_id = Some(art.id.clone());
                    } else {
                        tr.artist_id = Some(format!("sc-artist-name:{}", tr.artist));
                    }
                    tracks.push(tr);
                }
            }
        }
    }

    // Если среди юзеров не нашёлся артист, но треки нашлись с подходящим именем артиста — синтезируем карточку артиста
    if artists.is_empty() && !tracks.is_empty() {
        if let Some(first) = tracks.iter().find(|t| {
            let an = normalize_match_str(&t.artist);
            artist_match_score(q, &t.artist) >= 0.75
                || (q_norm.chars().count() >= 3 && (an.contains(&q_norm) || q_norm.contains(&an)))
        }) {
            artists.push(providers::SearchArtistItem {
                id: format!("sc-artist-name:{}", first.artist),
                name: first.artist.clone(),
                cover_url: first.cover_url.clone(),
                tracks_count: tracks.len() as u64,
            });
        }
    }

    (artists, tracks)
}

/// Загружает профиль и популярные треки артиста из SoundCloud (для артистов, удалённых/отсутствующих в ЯМ).
pub fn fetch_soundcloud_artist_profile(
    artist_name: &str,
    artist_id: Option<&str>,
) -> Result<providers::ArtistProfile, String> {
    let clean_name = artist_name.trim();
    if clean_name.is_empty() {
        return Err("Имя артиста не указано".to_string());
    }

    let mut cover_url: Option<String> = None;
    let mut likes_count: u64 = 0;
    let mut resolved_name = clean_name.to_string();
    let mut resolved_id = artist_id
        .map(|s| s.to_string())
        .unwrap_or_else(|| format!("sc-artist-name:{}", clean_name));

    // Если передан точный ID вида sc-artist:<uid>, сначала запрашиваем профиль напрямую
    let mut matched_sc_uid: Option<u64> = artist_id
        .and_then(|s| s.strip_prefix("sc-artist:"))
        .and_then(|num| num.parse::<u64>().ok());

    if let Some(direct_uid) = matched_sc_uid {
        let user_url = format!("https://api-v2.soundcloud.com/users/{}", direct_uid);
        if let Some(user_val) = sc_api_get_json(&user_url, &[], 10) {
            if let Some(u_name) = user_val.get("username").and_then(|v| v.as_str()) {
                resolved_name = clean_text(u_name);
            }
            resolved_id = format!("sc-artist:{}", direct_uid);
            cover_url = user_val
                .get("avatar_url")
                .and_then(|v| v.as_str())
                .map(|s| s.replace("-large.", "-t500x500."));
            likes_count = user_val
                .get("followers_count")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
        } else {
            matched_sc_uid = None;
        }
    }

    // Иначе ищем профиль артиста через users/search (выбираем самого популярного точного совпадения)
    if matched_sc_uid.is_none() {
        if let Some(val) = sc_api_get_json(
            "https://api-v2.soundcloud.com/search/users",
            &[("q", clean_name), ("limit", "15")],
            10,
        ) {
            if let Some(col) = val.get("collection").and_then(|v| v.as_array()) {
                let mut matching_users: Vec<&Value> = col
                    .iter()
                    .filter(|u| {
                        u.get("username")
                            .and_then(|v| v.as_str())
                            .map(|n| artist_match_score(clean_name, n) >= 0.9)
                            .unwrap_or(false)
                    })
                    .collect();
                matching_users.sort_by(|a, b| {
                    let fa = a.get("followers_count").and_then(|v| v.as_u64()).unwrap_or(0);
                    let fb = b.get("followers_count").and_then(|v| v.as_u64()).unwrap_or(0);
                    let ta = a.get("track_count").and_then(|v| v.as_u64()).unwrap_or(0);
                    let tb = b.get("track_count").and_then(|v| v.as_u64()).unwrap_or(0);
                    fb.cmp(&fa).then_with(|| tb.cmp(&ta))
                });
                if let Some(best_user) = matching_users.first().copied() {
                    if let Some(u_name) = best_user.get("username").and_then(|v| v.as_str()) {
                        resolved_name = clean_text(u_name);
                    }
                    if let Some(uid) = best_user.get("id").and_then(|v| v.as_u64()) {
                        matched_sc_uid = Some(uid);
                        resolved_id = format!("sc-artist:{}", uid);
                    }
                    cover_url = best_user
                        .get("avatar_url")
                        .and_then(|v| v.as_str())
                        .map(|s| s.replace("-large.", "-t500x500."));
                    likes_count = best_user
                        .get("followers_count")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(0);
                }
            }
        }
    }

    // Ищем треки этого артиста и сортируем по популярности (playback_count)
    let mut ranked_tracks: Vec<(u64, TrackItem)> = Vec::new();
    let mut seen_titles = HashSet::new();
    let mut raw_items: Vec<Value> = Vec::new();

    // 1. Загружаем официальные треки аккаунта с пагинацией (`next_href` до 4 страниц ≈ 120 треков) + toptracks + поиск параллельно!
    let (user_items, top_items, search_items) = std::thread::scope(|s| {
        let h_user = s.spawn(|| {
            let mut acc: Vec<Value> = Vec::new();
            if let Some(uid) = matched_sc_uid {
                let mut next_url = format!("https://api-v2.soundcloud.com/users/{}/tracks", uid);
                for page in 0..4 {
                    let val_opt = if page == 0 {
                        sc_api_get_json(&next_url, &[("limit", "40")], 7)
                    } else {
                        sc_api_get_json(&next_url, &[], 6)
                    };
                    let Some(val) = val_opt else {
                        break;
                    };
                    if let Some(col) = val.get("collection").and_then(|v| v.as_array()) {
                        acc.extend(col.iter().cloned());
                    }
                    match val.get("next_href").and_then(|v| v.as_str()).map(str::trim) {
                        Some(nh) if !nh.is_empty() => next_url = nh.to_string(),
                        _ => break,
                    }
                }
            }
            acc
        });
        let h_top = s.spawn(|| {
            let mut acc: Vec<Value> = Vec::new();
            if let Some(uid) = matched_sc_uid {
                let top_url = format!("https://api-v2.soundcloud.com/users/{}/toptracks", uid);
                if let Some(val) = sc_api_get_json(&top_url, &[("limit", "30")], 6) {
                    if let Some(col) = val.get("collection").and_then(|v| v.as_array()) {
                        acc.extend(col.iter().cloned());
                    }
                }
            }
            acc
        });
        let h_search = s.spawn(|| {
            let mut acc: Vec<Value> = Vec::new();
            if let Some(val) = sc_api_get_json(
                "https://api-v2.soundcloud.com/search/tracks",
                &[("q", clean_name), ("limit", "50")],
                7,
            ) {
                if let Some(col) = val.get("collection").and_then(|v| v.as_array()) {
                    acc.extend(col.iter().cloned());
                }
            }
            acc
        });
        (
            h_user.join().unwrap_or_default(),
            h_top.join().unwrap_or_default(),
            h_search.join().unwrap_or_default(),
        )
    });
    raw_items.extend(top_items);
    raw_items.extend(user_items);
    raw_items.extend(search_items);

    let hide_ai = get_hide_ai_tracks();
    for item in &raw_items {
        if hide_ai && is_ai_sc_track_json(item) {
            continue;
        }
        let Some((mut parsed, raw_title, uploader)) =
            parse_sc_sound_value(item, "SoundCloud")
        else {
            continue;
        };
        let item_uid = item.pointer("/user/id").and_then(|v| v.as_u64());
        let same_uid = matched_sc_uid.is_some() && item_uid == matched_sc_uid;
        let min_dur = if same_uid { 25 } else { 40 };
        if !parsed.sc_playable || parsed.duration_seconds < min_dur {
            continue;
        }
        // На собственных треках официального аккаунта НЕ режем edit/remix/acoustic/live!
        if !same_uid && has_unwanted_variant("", &raw_title) {
            continue;
        }
        let title_prefix_artist_match = raw_title
            .split_once(" - ")
            .or_else(|| raw_title.split_once(" — "))
            .or_else(|| raw_title.split_once(" – "))
            .or_else(|| raw_title.split_once('-'))
            .map(|(prefix_art, _)| artist_match_score(clean_name, prefix_art.trim()))
            .unwrap_or(0.0);
        let art_score = if same_uid {
            1.0
        } else {
            artist_match_score(clean_name, &parsed.artist)
                .max(artist_match_score(clean_name, &uploader))
                .max(title_prefix_artist_match)
        };
        if art_score < 0.85 {
            continue;
        }
        // Нормализуем имя артиста, чтобы на странице артиста треки выглядели опрятно
        if artist_match_score(clean_name, &parsed.artist) >= 0.85 || same_uid {
            parsed.artist = resolved_name.clone();
        }
        let title_key = normalize_match_str(&strip_brackets(&parsed.title));
        if title_key.is_empty() || !seen_titles.insert(title_key) {
            continue;
        }
        let plays = item
            .get("playback_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if let Some(mut tr) = build_sc_track_item(
            parsed.sc_id.as_deref(),
            parsed.sc_permalink_url.as_deref(),
            &parsed,
            parsed.duration_seconds,
            parsed.cover_url.clone().or_else(|| cover_url.clone()),
            "soundcloud",
        ) {
            tr.artist_id = Some(resolved_id.clone());
            ranked_tracks.push((plays, tr));
        }
    }

    ranked_tracks.sort_by(|a, b| b.0.cmp(&a.0));
    let all_tracks: Vec<TrackItem> = ranked_tracks.into_iter().map(|(_, tr)| tr).collect();
    if cover_url.is_none() {
        cover_url = all_tracks.first().and_then(|t| t.cover_url.clone());
    }
    let popular_tracks: Vec<TrackItem> = all_tracks.iter().take(10).cloned().collect();

    Ok(providers::ArtistProfile {
        id: resolved_id,
        name: resolved_name,
        cover_url,
        genres: vec!["SoundCloud".to_string()],
        tracks_count: all_tracks.len() as u64,
        albums_count: 0,
        likes_count,
        monthly_listeners: likes_count,
        popular_tracks,
        all_tracks,
        albums: Vec::new(),
        similar_artists: Vec::new(),
        listening_sec: 0,
        platform_catalogs: providers::ArtistPlatformCatalogs::default(),
    })
}

// ─── Глобальный каталог (Spotify-режим) + Моя волна для SoundCloud и Spotify ───

fn pct_encode_param(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            _ => {
                out.push('%');
                out.push_str(&format!("{:02X}", b));
            }
        }
    }
    out
}

fn pct_decode_param(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn build_sp_audio_url(track_id: u64, artist: &str, title: &str, duration_seconds: u64) -> String {
    format!(
        "sp://track/{}?a={}&t={}&d={}",
        track_id,
        pct_encode_param(artist),
        pct_encode_param(title),
        duration_seconds
    )
}

pub fn parse_sp_audio_url(url: &str) -> Option<(String, String, u64)> {
    let query = url.split_once('?')?.1;
    let mut artist = String::new();
    let mut title = String::new();
    let mut dur: u64 = 0;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "a" => artist = pct_decode_param(v),
                "t" => title = pct_decode_param(v),
                "d" => dur = v.parse::<u64>().unwrap_or(0),
                _ => {}
            }
        }
    }
    if title.trim().is_empty() {
        return None;
    }
    Some((artist, title, dur))
}

pub struct DetailedSpotifyAudioSource {
    pub source: ResolvedAudioSource,
    pub yandex_audio_url: Option<String>,
}

/// Разрешает аудиопоток для трека из глобального Spotify-каталога (`sp://track/...`),
/// дополнительно возвращая ключ `ym://...`, если поток взят с Яндекс Музыки (для инвалидации кэша и фоллбэка в `audio.rs`).
pub fn resolve_spotify_catalog_audio_source_detailed_cancellable(
    sp_url: &str,
    ym_token: Option<&str>,
    fallback_meta: Option<(&str, &str, u64)>,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<DetailedSpotifyAudioSource, String> {
    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }
    let (artist, title, duration_seconds) = parse_sp_audio_url(sp_url)
        .or_else(|| fallback_meta.map(|(a, t, d)| (a.to_string(), t.to_string(), d)))
        .ok_or_else(|| "Недостаточно метаданных для загрузки трека Spotify".to_string())?;

    // 1. Если есть токен ЯМ — пробуем найти точный оригинал на ЯМ (быстрый 320kbps MP3 progressive stream!)
    if let Some(tok) = ym_token.map(str::trim).filter(|t| !t.is_empty()) {
        if is_gen_cancelled(cancel) {
            return Err("cancelled".to_string());
        }
        let entry = ParsedExternalTrack {
            title: title.clone(),
            artist: artist.clone(),
            album: String::new(),
            duration_seconds,
            cover_url: None,
            sc_id: None,
            sc_permalink_url: None,
            sc_playable: false,
            is_explicit: false,
        };
        if let Some(ym_track) = match_entry_on_yandex(tok, &entry, "spotify") {
            if is_gen_cancelled(cancel) {
                return Err("cancelled".to_string());
            }
            if let Ok(stream_url) = providers::resolve_yandex_stream_url(tok, &ym_track.audio_url) {
                if !stream_url.trim().is_empty() {
                    return Ok(DetailedSpotifyAudioSource {
                        source: ResolvedAudioSource::ProgressiveUrl(stream_url),
                        yandex_audio_url: Some(ym_track.audio_url),
                    });
                }
            }
        }
    }

    if is_gen_cancelled(cancel) {
        return Err("cancelled".to_string());
    }

    // 2. Иначе (треки удалены из ЯМ или ЯМ не подключён) — подбираем оригинал на SoundCloud
    let source = resolve_soundcloud_fallback_for_meta_cancellable(
        &artist,
        &title,
        duration_seconds,
        cancel,
    )?;
    Ok(DetailedSpotifyAudioSource {
        source,
        yandex_audio_url: None,
    })
}

/// Разрешает аудиопоток для трека из глобального Spotify-каталога (`sp://track/...`):
/// при совпадении на Яндекс Музыке возвращает прямой URL (`ProgressiveUrl`) для мгновенного стриминга без буферизации всего файла,
/// иначе подбирает оригинальный поток с SoundCloud (с поддержкой отмены по `play_gen`).
pub fn resolve_spotify_catalog_audio_source_cancellable(
    sp_url: &str,
    ym_token: Option<&str>,
    fallback_meta: Option<(&str, &str, u64)>,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<ResolvedAudioSource, String> {
    resolve_spotify_catalog_audio_source_detailed_cancellable(sp_url, ym_token, fallback_meta, cancel)
        .map(|d| d.source)
}

/// Скачивает аудиопоток для трека из глобального Spotify-каталога (`sp://track/...`):
/// сначала проверяет строгое совпадение на Яндекс Музыке (если пользователь авторизован),
/// затем автоматически подбирает и конвертирует оригинальный поток с SoundCloud.
pub fn download_spotify_catalog_audio_bytes(
    sp_url: &str,
    ym_token: Option<&str>,
    fallback_meta: Option<(&str, &str, u64)>,
) -> Result<Vec<u8>, String> {
    download_spotify_catalog_audio_bytes_cancellable(sp_url, ym_token, fallback_meta, None)
}

pub fn download_spotify_catalog_audio_bytes_cancellable(
    sp_url: &str,
    ym_token: Option<&str>,
    fallback_meta: Option<(&str, &str, u64)>,
    cancel: Option<(&Arc<AtomicU64>, u64)>,
) -> Result<Vec<u8>, String> {
    match resolve_spotify_catalog_audio_source_cancellable(sp_url, ym_token, fallback_meta, cancel)? {
        ResolvedAudioSource::Bytes(buf) => Ok(buf),
        ResolvedAudioSource::ProgressiveUrl(stream_url) => {
            use std::io::Read;
            const MAX_SP_BYTES: u64 = 150 * 1024 * 1024;
            if is_gen_cancelled(cancel) {
                return Err("cancelled".to_string());
            }
            let resp = providers::shared_http_client()
                .get(&stream_url)
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(45))
                .send()
                .map_err(|e| format!("Ошибка загрузки аудиопотока: {}", e))?
                .error_for_status()
                .map_err(|e| format!("Сервер вернул ошибку аудиопотока: {}", e))?;
            if let Some(len) = resp.content_length() {
                if len > MAX_SP_BYTES {
                    return Err("Аудиопоток превысил лимит 150 МБ".to_string());
                }
            }
            let mut buf = Vec::new();
            resp.take(MAX_SP_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| e.to_string())?;
            if is_gen_cancelled(cancel) {
                return Err("cancelled".to_string());
            }
            if (buf.len() as u64) > MAX_SP_BYTES {
                return Err("Аудиопоток превысил лимит 150 МБ".to_string());
            }
            if buf.is_empty() {
                return Err("Пустой аудиопоток".to_string());
            }
            Ok(buf)
        }
    }
}

fn parse_deezer_track_value(v: &Value, album_override: Option<(&str, Option<&str>)>) -> Option<TrackItem> {
    let id = v.get("id").and_then(|x| x.as_u64())?;
    let title = v.get("title").and_then(|x| x.as_str()).map(clean_text)?;
    if title.is_empty() {
        return None;
    }
    let mut artist_names: Vec<String> = Vec::new();
    if let Some(contribs) = v.get("contributors").and_then(|x| x.as_array()) {
        for c in contribs {
            if let Some(n) = c.get("name").and_then(|x| x.as_str()).map(clean_text) {
                if !n.is_empty() && !artist_names.iter().any(|e| e.eq_ignore_ascii_case(&n)) {
                    artist_names.push(n);
                }
            }
        }
    }
    if artist_names.is_empty() {
        if let Some(n) = v.pointer("/artist/name").and_then(|x| x.as_str()).map(clean_text) {
            if !n.is_empty() {
                artist_names.push(n);
            }
        }
    }
    let artist = if artist_names.is_empty() {
        "Неизвестный исполнитель".to_string()
    } else {
        artist_names.join(", ")
    };
    let primary_artist_id = v
        .pointer("/artist/id")
        .and_then(|x| x.as_u64())
        .map(|aid| format!("sp-artist:{}", aid))
        .or_else(|| {
            artist_names
                .first()
                .map(|n| format!("sp-artist-name:{}", n))
        });
    let duration_seconds = v.get("duration").and_then(|x| x.as_u64()).unwrap_or(0);
    if duration_seconds > 0 && duration_seconds < 30 {
        return None;
    }
    let (album, cover_url) = if let Some((alb_title, alb_cov)) = album_override {
        (alb_title.to_string(), alb_cov.map(|s| s.to_string()))
    } else {
        let alb = v
            .pointer("/album/title")
            .and_then(|x| x.as_str())
            .map(clean_text)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Spotify".to_string());
        let cov = v
            .pointer("/album/cover_xl")
            .or_else(|| v.pointer("/album/cover_big"))
            .or_else(|| v.pointer("/album/cover_medium"))
            .and_then(|x| x.as_str())
            .map(|s| s.to_string());
        (alb, cov)
    };

    let is_explicit = v
        .get("explicit_lyrics")
        .and_then(|x| x.as_bool())
        .unwrap_or(false)
        || matches!(
            v.get("explicit_content_lyrics").and_then(|x| x.as_u64()),
            Some(1) | Some(4)
        );

    Some(TrackItem {
        id: format!("sp-{}", id),
        title: title.clone(),
        artist: artist.clone(),
        album,
        duration_seconds,
        source_type: "spotify".to_string(),
        audio_url: build_sp_audio_url(id, &artist, &title, duration_seconds),
        cover_url,
        is_favorite: false,
        favorited_at: None,
        artist_id: primary_artist_id,
        origin_source: Some("spotify".to_string()),
        is_explicit,
    })
}

fn search_deezer_artists_raw(
    client: &reqwest::blocking::Client,
    query: &str,
    limit: usize,
    timeout_secs: u64,
) -> Option<Value> {
    let lim_str = limit.to_string();
    client
        .get("https://api.deezer.com/search/artist")
        .query(&[("q", query), ("limit", lim_str.as_str())])
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(timeout_secs))
        .send()
        .ok()
        .and_then(|r| r.json::<Value>().ok())
        .and_then(deezer_json_ok)
}

fn opposite_script_aliases_for_query(q: &str) -> Vec<String> {
    let q_cyr = text_has_cyrillic(q);
    let aliases = artist_search_aliases(q);
    let mut opp: Vec<String> = aliases
        .iter()
        .filter(|a| text_has_cyrillic(a) != q_cyr)
        .take(2)
        .cloned()
        .collect();
    if opp.is_empty() {
        opp = aliases.into_iter().take(1).collect();
    }
    opp
}

fn artist_candidate_match_tier(q: &str, all_queries: &[String], candidate_name: &str) -> u8 {
    if exact_solo_artist_match(q, candidate_name) {
        return 3;
    }
    let nc = normalize_match_str(candidate_name);
    if nc.is_empty() {
        return 0;
    }
    let tc = translit_cyrillic_to_latin(&nc);
    let padded_nc = format!(" {} ", nc);
    let padded_tc = format!(" {} ", tc);

    let mut best_tier = 0u8;
    for mq in all_queries {
        let nm = normalize_match_str(mq);
        let len = nm.chars().count();
        if len < 2 {
            continue;
        }
        let tm = translit_cyrillic_to_latin(&nm);
        let starts_word = nc.starts_with(&format!("{} ", nm))
            || (!tm.is_empty() && tc.starts_with(&format!("{} ", tm)));
        let starts_prefix = len >= 3
            && (nc.starts_with(&nm) || (!tm.is_empty() && tc.starts_with(&tm)));
        if starts_word || starts_prefix {
            best_tier = best_tier.max(2);
            continue;
        }
        let whole_word = padded_nc.contains(&format!(" {} ", nm))
            || (!tm.is_empty() && padded_tc.contains(&format!(" {} ", tm)));
        if whole_word {
            best_tier = best_tier.max(1);
        }
    }
    best_tier
}

/// Поиск по глобальному каталогу (режим «Spotify»): артисты, их хиты и треки.
pub fn search_spotify_catalog(
    query: &str,
    limit: usize,
) -> (Vec<providers::SearchArtistItem>, Vec<TrackItem>) {
    let q = query.trim();
    if q.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let client_arc = providers::shared_http_client();
    let client = client_arc.as_ref();
    let lim_str = limit.clamp(8, 30).to_string();
    let opp_aliases = opposite_script_aliases_for_query(q);
    let mut all_match_queries: Vec<String> = vec![q.to_string()];
    for a in artist_search_aliases(q) {
        if !all_match_queries.iter().any(|x| x.eq_ignore_ascii_case(&a)) {
            all_match_queries.push(a);
        }
    }

    // Запускаем поиск артистов (основной запрос + противоположный скрипт) и общий поиск треков ПАРАЛЛЕЛЬНО
    let (artists_vals, tracks_val) = std::thread::scope(|s| {
        let mut art_handles = Vec::with_capacity(1 + opp_aliases.len());
        art_handles.push(s.spawn(|| search_deezer_artists_raw(client, q, 20, 5)));
        for alias in &opp_aliases {
            let alias_ref = alias.as_str();
            art_handles.push(s.spawn(move || search_deezer_artists_raw(client, alias_ref, 20, 5)));
        }
        let h_tr = s.spawn(|| {
            client
                .get("https://api.deezer.com/search")
                .query(&[("q", q), ("limit", lim_str.as_str())])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(5))
                .send()
                .ok()
                .and_then(|r| r.json::<Value>().ok())
                .and_then(deezer_json_ok)
        });
        let vals: Vec<Value> = art_handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect();
        (vals, h_tr.join().ok().flatten())
    });

    struct ScoredArtistCand {
        aid: u64,
        name: String,
        cover_url: Option<String>,
        nb_fan: u64,
        nb_album: u64,
        tier: u8,
    }

    let mut seen_ids: HashSet<u64> = HashSet::new();
    let mut dedup_by_canon: HashMap<String, ScoredArtistCand> = HashMap::new();

    for val in artists_vals {
        let Some(arr) = val.get("data").and_then(|x| x.as_array()) else {
            continue;
        };
        for a in arr {
            let Some(aid) = a.get("id").and_then(|x| x.as_u64()) else {
                continue;
            };
            if !seen_ids.insert(aid) {
                continue;
            }
            let Some(name) = a.get("name").and_then(|x| x.as_str()).map(clean_text) else {
                continue;
            };
            if name.is_empty() {
                continue;
            }
            let tier = artist_candidate_match_tier(q, &all_match_queries, &name);
            if tier == 0 {
                continue;
            }
            let nb_fan = a.get("nb_fan").and_then(|x| x.as_u64()).unwrap_or(0);
            let nb_album = a.get("nb_album").and_then(|x| x.as_u64()).unwrap_or(0);
            let cover_url = clean_deezer_cover_url(
                a.get("picture_big")
                    .or_else(|| a.get("picture_medium"))
                    .and_then(|x| x.as_str()),
            );
            let canon_key = canonical_artist_dedup_key(&name);
            if canon_key.is_empty() {
                continue;
            }
            let cand = ScoredArtistCand {
                aid,
                name,
                cover_url,
                nb_fan,
                nb_album,
                tier,
            };
            let rank = |c: &ScoredArtistCand| (c.tier, c.nb_album > 0, c.nb_fan, c.nb_album);
            match dedup_by_canon.get(&canon_key) {
                Some(existing) if rank(existing) >= rank(&cand) => {}
                _ => {
                    dedup_by_canon.insert(canon_key, cand);
                }
            }
        }
    }

    let mut ranked: Vec<ScoredArtistCand> = dedup_by_canon.into_values().collect();
    ranked.sort_by(|a, b| {
        (b.tier, b.nb_album > 0, b.nb_fan, b.nb_album)
            .cmp(&(a.tier, a.nb_album > 0, a.nb_fan, a.nb_album))
    });

    let exact_artist_id: Option<u64> = ranked
        .first()
        .filter(|top| top.tier == 3 && (top.nb_album > 0 || top.nb_fan >= 100))
        .map(|top| top.aid);

    let artists: Vec<providers::SearchArtistItem> = ranked
        .into_iter()
        .take(12)
        .map(|c| providers::SearchArtistItem {
            id: format!("sp-artist:{}", c.aid),
            name: c.name,
            cover_url: c.cover_url,
            tracks_count: c.nb_album,
        })
        .collect();

    let mut tracks: Vec<TrackItem> = Vec::new();
    let mut seen_track_keys: HashSet<String> = HashSet::new();

    // 2. Если нашёлся точный популярный артист (например FACE) — подтягиваем его топ-треки
    if let Some(aid) = exact_artist_id {
        let top_url = format!("https://api.deezer.com/artist/{}/top", aid);
        if let Ok(resp) = client
            .get(&top_url)
            .query(&[("limit", "10")])
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(4))
            .send()
        {
            if let Some(val) = resp.json::<Value>().ok().and_then(deezer_json_ok) {
                if let Some(arr) = val.get("data").and_then(|x| x.as_array()) {
                    for item in arr {
                        if let Some(tr) = parse_deezer_track_value(item, None) {
                            let key = format!(
                                "{}::{}",
                                normalize_match_str(&tr.artist),
                                normalize_match_str(&tr.title)
                            );
                            if seen_track_keys.insert(key) {
                                tracks.push(tr);
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Результаты общего поиска треков
    if let Some(val) = tracks_val {
        if let Some(arr) = val.get("data").and_then(|x| x.as_array()) {
            for item in arr {
                if let Some(tr) = parse_deezer_track_value(item, None) {
                    let key = format!(
                        "{}::{}",
                        normalize_match_str(&tr.artist),
                        normalize_match_str(&tr.title)
                    );
                    if seen_track_keys.insert(key) {
                        tracks.push(tr);
                    }
                }
            }
        }
    }

    (artists, tracks)
}

fn find_best_deezer_artist_candidate(
    client: &reqwest::blocking::Client,
    primary_name: &str,
) -> Option<(u64, u64, u64, String)> {
    let clean = primary_name.trim();
    if clean.is_empty() {
        return None;
    }
    let opp_aliases = opposite_script_aliases_for_query(clean);
    let results: Vec<Value> = std::thread::scope(|s| {
        let mut handles = Vec::with_capacity(1 + opp_aliases.len());
        handles.push(s.spawn(|| search_deezer_artists_raw(client, clean, 20, 7)));
        for alias in &opp_aliases {
            let alias_ref = alias.as_str();
            handles.push(s.spawn(move || search_deezer_artists_raw(client, alias_ref, 20, 7)));
        }
        handles
            .into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    });

    let mut seen_ids: HashSet<u64> = HashSet::new();
    let mut best: Option<(u64, u64, u64, String)> = None;
    for val in results {
        let Some(arr) = val.get("data").and_then(|x| x.as_array()) else {
            continue;
        };
        for a in arr {
            let Some(aid) = a.get("id").and_then(|x| x.as_u64()) else {
                continue;
            };
            if !seen_ids.insert(aid) {
                continue;
            }
            let Some(name) = a.get("name").and_then(|x| x.as_str()).map(clean_text) else {
                continue;
            };
            if !exact_solo_artist_match(clean, &name) {
                continue;
            }
            let nb_fan = a.get("nb_fan").and_then(|x| x.as_u64()).unwrap_or(0);
            let nb_album = a.get("nb_album").and_then(|x| x.as_u64()).unwrap_or(0);
            let cand_rank = (nb_album > 0, nb_fan, nb_album);
            let better = match &best {
                None => true,
                Some((_, bf, ba, _)) => cand_rank > (*ba > 0, *bf, *ba),
            };
            if better {
                best = Some((aid, nb_fan, nb_album, name));
            }
        }
    }
    best
}

fn fetch_deezer_artist_profile_by_id(
    client: &reqwest::blocking::Client,
    aid: u64,
    fallback_name: &str,
) -> Result<providers::ArtistProfile, String> {
    let info_url = format!("https://api.deezer.com/artist/{}", aid);
    let top_url = format!("https://api.deezer.com/artist/{}/top", aid);
    let albums_url = format!("https://api.deezer.com/artist/{}/albums", aid);
    let rel_url = format!("https://api.deezer.com/artist/{}/related", aid);

    // Запрашиваем инфо, топ-треки, альбомы и похожих артистов ПАРАЛЛЕЛЬНО
    let (info_res, top_val, albums_val, rel_val) = std::thread::scope(|s| {
        let h_info = s.spawn(|| {
            client
                .get(&info_url)
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(8))
                .send()
                .map_err(|e| e.to_string())?
                .json::<Value>()
                .map_err(|e| e.to_string())
        });
        let h_top = s.spawn(|| {
            client
                .get(&top_url)
                .query(&[("limit", "100")])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(8))
                .send()
                .ok()
                .and_then(|r| r.json::<Value>().ok())
                .and_then(deezer_json_ok)
        });
        let h_alb = s.spawn(|| {
            client
                .get(&albums_url)
                .query(&[("limit", "100")])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(8))
                .send()
                .ok()
                .and_then(|r| r.json::<Value>().ok())
                .and_then(deezer_json_ok)
        });
        let h_rel = s.spawn(|| {
            client
                .get(&rel_url)
                .query(&[("limit", "10")])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(8))
                .send()
                .ok()
                .and_then(|r| r.json::<Value>().ok())
                .and_then(deezer_json_ok)
        });
        (
            h_info.join().unwrap_or_else(|_| Err("info panic".to_string())),
            h_top.join().ok().flatten(),
            h_alb.join().ok().flatten(),
            h_rel.join().ok().flatten(),
        )
    });

    let info = info_res?;
    if info.get("error").is_some() {
        return Err("Артист недоступен в глобальном каталоге".to_string());
    }

    let name = info
        .get("name")
        .and_then(|x| x.as_str())
        .map(clean_text)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| fallback_name.to_string());
    let cover_url = clean_deezer_cover_url(
        info.get("picture_xl")
            .or_else(|| info.get("picture_big"))
            .or_else(|| info.get("picture_medium"))
            .and_then(|x| x.as_str()),
    );
    let nb_fan = info.get("nb_fan").and_then(|x| x.as_u64()).unwrap_or(0);
    let nb_album = info.get("nb_album").and_then(|x| x.as_u64()).unwrap_or(0);

    let mut all_tracks: Vec<TrackItem> = Vec::new();
    if let Some(arr) = top_val.as_ref().and_then(|v| v.get("data")).and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(tr) = parse_deezer_track_value(item, None) {
                all_tracks.push(tr);
            }
        }
    }

    let mut albums: Vec<providers::ArtistAlbum> = Vec::new();
    if let Some(arr) = albums_val.as_ref().and_then(|v| v.get("data")).and_then(|x| x.as_array()) {
        for al in arr {
            let Some(al_id) = al.get("id").and_then(|x| x.as_u64()) else {
                continue;
            };
            let Some(al_title) = al.get("title").and_then(|x| x.as_str()).map(clean_text) else {
                continue;
            };
            let release_date = al
                .get("release_date")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string());
            let year = release_date
                .as_deref()
                .and_then(|d| d.split('-').next())
                .and_then(|y| y.parse::<u64>().ok());
            let al_cover = clean_deezer_cover_url(
                al.get("cover_big")
                    .or_else(|| al.get("cover_medium"))
                    .and_then(|x| x.as_str()),
            );
            let rec_type = al
                .get("record_type")
                .and_then(|x| x.as_str())
                .unwrap_or("album")
                .to_string();
            albums.push(providers::ArtistAlbum {
                id: format!("sp-album:{}", al_id),
                title: al_title,
                year,
                release_date,
                cover_url: al_cover,
                album_type: rec_type,
            });
        }
    }

    let mut similar_artists: Vec<providers::SimilarArtist> = Vec::new();
    if let Some(arr) = rel_val.as_ref().and_then(|v| v.get("data")).and_then(|x| x.as_array()) {
        for sa in arr {
            let Some(sid) = sa.get("id").and_then(|x| x.as_u64()) else {
                continue;
            };
            let Some(sname) = sa.get("name").and_then(|x| x.as_str()).map(clean_text) else {
                continue;
            };
            let scov = clean_deezer_cover_url(
                sa.get("picture_big")
                    .or_else(|| sa.get("picture_medium"))
                    .and_then(|x| x.as_str()),
            );
            similar_artists.push(providers::SimilarArtist {
                id: format!("sp-artist:{}", sid),
                name: sname,
                cover_url: scov,
            });
        }
    }

    let popular_tracks: Vec<TrackItem> = all_tracks.iter().take(10).cloned().collect();
    Ok(providers::ArtistProfile {
        id: format!("sp-artist:{}", aid),
        name,
        cover_url,
        genres: vec!["Spotify".to_string()],
        tracks_count: all_tracks.len() as u64,
        albums_count: nb_album.max(albums.len() as u64),
        likes_count: nb_fan,
        monthly_listeners: nb_fan,
        popular_tracks,
        all_tracks,
        albums,
        similar_artists,
        listening_sec: 0,
        platform_catalogs: providers::ArtistPlatformCatalogs::default(),
    })
}

/// Загружает карточку артиста из глобального каталога Deezer/Spotify (без фоллбэка на SoundCloud).
pub fn fetch_spotify_artist_profile_only(
    artist_name: &str,
    artist_id: Option<&str>,
) -> Result<providers::ArtistProfile, String> {
    let client_arc = providers::shared_http_client();
    let client = client_arc.as_ref();
    let explicit_num_id: Option<u64> = artist_id
        .and_then(|s| s.strip_prefix("sp-artist:"))
        .and_then(|s| s.trim().parse::<u64>().ok());

    let primary_name = extract_primary_artist_name(artist_name);

    if let Some(aid) = explicit_num_id {
        let profile = fetch_deezer_artist_profile_by_id(client, aid, &primary_name)?;
        if !primary_name.is_empty() {
            let is_empty = profile.all_tracks.is_empty();
            let name_mismatch = !exact_solo_artist_match(&primary_name, &profile.name);
            let is_weak = profile.likes_count < 5_000;
            if is_empty || name_mismatch || is_weak {
                if let Some((better_id, better_fans, better_albums, _)) =
                    find_best_deezer_artist_candidate(client, &primary_name)
                {
                    if better_id != aid {
                        let should_upgrade = (is_empty && better_albums > 0)
                            || name_mismatch
                            || (is_weak
                                && better_fans >= 10_000
                                && better_fans >= profile.likes_count.saturating_mul(10));
                        if should_upgrade {
                            if let Ok(better_prof) =
                                fetch_deezer_artist_profile_by_id(client, better_id, &primary_name)
                            {
                                if !better_prof.all_tracks.is_empty() || is_empty {
                                    return Ok(better_prof);
                                }
                            }
                        }
                    }
                }
            }
        }
        return Ok(profile);
    }

    let Some((aid, _, _, _)) = find_best_deezer_artist_candidate(client, &primary_name) else {
        return Err("Артист не найден в глобальном каталоге Spotify".to_string());
    };
    fetch_deezer_artist_profile_by_id(client, aid, &primary_name)
}

/// Нормализует имя артиста для строгой дедупликации карточек между ЯМ, Spotify и SoundCloud.
pub fn normalize_artist_search_key(name: &str) -> String {
    normalize_match_str(name)
}

fn profile_has_cyrillic(p: &providers::ArtistProfile) -> bool {
    if text_has_cyrillic(&p.name) {
        return true;
    }
    let total = p.all_tracks.len().min(20);
    if total == 0 {
        return false;
    }
    let cyr = p
        .all_tracks
        .iter()
        .take(20)
        .filter(|t| text_has_cyrillic(&t.title))
        .count();
    cyr * 4 >= total
}

fn profile_significant_tokens(p: &providers::ArtistProfile) -> HashSet<String> {
    const STOP: &[&str] = &[
        "feat", "remix", "prod", "intro", "outro", "interlude", "official", "audio", "version",
        "single", "album", "live", "edit", "radio", "original", "part", "with", "from", "that",
        "this", "your", "love", "night", "time", "back", "down", "song", "music", "track",
    ];
    let mut set = HashSet::new();
    for title in p
        .all_tracks
        .iter()
        .chain(p.popular_tracks.iter())
        .map(|t| t.title.as_str())
        .chain(p.albums.iter().map(|a| a.title.as_str()))
    {
        for tok in word_tokens(&strip_brackets(title)) {
            if tok.chars().count() >= 4 && !STOP.contains(&tok.as_str()) {
                set.insert(tok);
            }
        }
    }
    set
}

fn has_shared_significant_tokens(
    primary: &providers::ArtistProfile,
    candidate: &providers::ArtistProfile,
) -> bool {
    let a = profile_significant_tokens(primary);
    if a.is_empty() {
        return false;
    }
    let b = profile_significant_tokens(candidate);
    let mut shared = 0usize;
    for tok in a.intersection(&b) {
        if tok.chars().count() >= 6 {
            return true;
        }
        shared += 1;
        if shared >= 2 {
            return true;
        }
    }
    false
}

/// Проверяет, что два профиля с разных платформ относятся к одному и тому же артисту,
/// а не к случайному тёзке (например, Eurodance «Face» vs рэпер «FACE»).
pub fn profiles_likely_same_artist(
    primary: &providers::ArtistProfile,
    candidate: &providers::ArtistProfile,
) -> bool {
    let names_ok = providers::names_match_ci(&primary.name, &candidate.name)
        || exact_solo_artist_match(&primary.name, &candidate.name);
    if !names_ok {
        return false;
    }

    let primary_titles: HashSet<String> = primary
        .all_tracks
        .iter()
        .chain(primary.popular_tracks.iter())
        .map(|t| normalize_match_str(&strip_brackets(&t.title)))
        .chain(
            primary
                .albums
                .iter()
                .map(|a| normalize_match_str(&strip_brackets(&a.title))),
        )
        .filter(|s| s.chars().count() >= 2)
        .collect();

    let shared_count = candidate
        .all_tracks
        .iter()
        .chain(candidate.popular_tracks.iter())
        .map(|t| normalize_match_str(&strip_brackets(&t.title)))
        .chain(
            candidate
                .albums
                .iter()
                .map(|a| normalize_match_str(&strip_brackets(&a.title))),
        )
        .filter(|k| !k.is_empty() && primary_titles.contains(k))
        .count();

    if shared_count >= 1 {
        return true;
    }

    let prim_cyr = profile_has_cyrillic(primary);
    let cand_cyr = profile_has_cyrillic(candidate);

    // При 0 общих треков/альбомов НИКОГДА не склеиваем разноязычных тёзок (даже если треков < 4,
    // например 2-трековый Eurodance «Face» на ЯМ vs русскоязычный рэпер «FACE»).
    if prim_cyr != cand_cyr {
        return false;
    }

    let either_sc = primary.id.starts_with("sc-artist") || candidate.id.starts_with("sc-artist");
    let either_small = primary.all_tracks.len() < 4 || candidate.all_tracks.len() < 4;

    if either_sc || either_small {
        // Для SC или неполной дискографии с 0 пересечений: требуем совпадения скрипта (уже проверено)
        // И либо кириллический репертуар/имя, либо общие значимые токены в названиях треков/альбомов.
        if prim_cyr {
            return true;
        }
        return has_shared_significant_tokens(primary, candidate);
    }

    // Оба профиля имеют >= 4 треков и 0 общих треков/альбомов — это почти наверняка разные тёзки
    false
}

fn detect_profile_platform(p: &providers::ArtistProfile) -> &'static str {
    let id_l = p.id.trim().to_ascii_lowercase();
    if id_l.starts_with("sp-artist") || id_l.starts_with("sp:") {
        return "spotify";
    }
    if id_l.starts_with("sc-artist") || id_l.starts_with("sc:") {
        return "soundcloud";
    }
    if let Some(first) = p.popular_tracks.first().or_else(|| p.all_tracks.first()) {
        let orig = first.origin_source.as_deref().unwrap_or("");
        if orig.eq_ignore_ascii_case("spotify")
            || first.source_type.eq_ignore_ascii_case("spotify")
            || first.audio_url.starts_with("sp://")
            || first.id.starts_with("sp-")
        {
            return "spotify";
        }
        if orig.eq_ignore_ascii_case("soundcloud")
            || first.source_type.eq_ignore_ascii_case("soundcloud")
            || first.audio_url.starts_with("sc://")
            || first.id.starts_with("sc-")
        {
            return "soundcloud";
        }
    }
    "yandex"
}

fn collect_profile_catalog_snapshot(
    p: &providers::ArtistProfile,
    primary_artist_id: &str,
) -> providers::ArtistPlatformCatalog {
    let mut seen_ids = HashSet::new();
    let mut tracks = Vec::with_capacity(p.popular_tracks.len() + p.all_tracks.len());
    for tr in p.popular_tracks.iter().chain(p.all_tracks.iter()) {
        if seen_ids.insert(tr.id.clone()) {
            let mut copy = tr.clone();
            if copy
                .artist_id
                .as_deref()
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
            {
                copy.artist_id = Some(primary_artist_id.to_string());
            }
            tracks.push(copy);
        }
    }
    providers::ArtistPlatformCatalog {
        tracks,
        albums: p.albums.clone(),
    }
}

fn store_platform_catalog(
    target: &mut providers::ArtistProfile,
    platform: &str,
    catalog: providers::ArtistPlatformCatalog,
) {
    let slot = match platform {
        "spotify" => &mut target.platform_catalogs.spotify,
        "soundcloud" => &mut target.platform_catalogs.soundcloud,
        _ => &mut target.platform_catalogs.yandex,
    };
    if slot.tracks.is_empty() && !catalog.tracks.is_empty() {
        slot.tracks = catalog.tracks;
    }
    if slot.albums.is_empty() && !catalog.albums.is_empty() {
        slot.albums = catalog.albums;
    }
}

fn ensure_self_platform_catalog(profile: &mut providers::ArtistProfile) {
    let platform = detect_profile_platform(profile);
    let snap = collect_profile_catalog_snapshot(profile, &profile.id);
    store_platform_catalog(profile, platform, snap);
}

/// Объединяет уникальные треки, альбомы и похожих артистов из `extra` в единую карточку `primary`,
/// сохраняя полные каталоги каждой подтверждённой площадки в `platform_catalogs`.
pub fn merge_artist_profiles(
    primary: &mut providers::ArtistProfile,
    extra: providers::ArtistProfile,
) {
    ensure_self_platform_catalog(primary);
    let extra_platform = detect_profile_platform(&extra);
    let extra_snap = collect_profile_catalog_snapshot(&extra, &primary.id);
    store_platform_catalog(primary, extra_platform, extra_snap);

    if primary.cover_url.is_none() {
        primary.cover_url = extra.cover_url;
    }
    primary.likes_count = primary.likes_count.max(extra.likes_count);
    primary.monthly_listeners = primary.monthly_listeners.max(extra.monthly_listeners);

    let mut seen_titles: HashSet<String> = primary
        .all_tracks
        .iter()
        .chain(primary.popular_tracks.iter())
        .map(|t| normalize_match_str(&strip_brackets(&t.title)))
        .filter(|s| !s.is_empty())
        .collect();

    let mut added_tracks = 0usize;
    for mut tr in extra.all_tracks {
        let key = normalize_match_str(&strip_brackets(&tr.title));
        if key.is_empty() || !seen_titles.insert(key) {
            continue;
        }
        tr.artist_id = Some(primary.id.clone());
        primary.all_tracks.push(tr);
        added_tracks += 1;
    }

    if primary.popular_tracks.len() < 10 {
        let mut pop_keys: HashSet<String> = primary
            .popular_tracks
            .iter()
            .map(|t| normalize_match_str(&strip_brackets(&t.title)))
            .collect();
        for tr in &primary.all_tracks {
            if primary.popular_tracks.len() >= 10 {
                break;
            }
            let key = normalize_match_str(&strip_brackets(&tr.title));
            if !key.is_empty() && pop_keys.insert(key) {
                primary.popular_tracks.push(tr.clone());
            }
        }
    }

    let mut seen_albums: HashSet<String> = primary
        .albums
        .iter()
        .map(|a| normalize_match_str(&strip_brackets(&a.title)))
        .filter(|s| !s.is_empty())
        .collect();
    let mut added_albums = false;
    for alb in extra.albums {
        let key = normalize_match_str(&strip_brackets(&alb.title));
        if !key.is_empty() && seen_albums.insert(key) {
            primary.albums.push(alb);
            added_albums = true;
        }
    }
    if added_albums {
        primary.albums.sort_by(|a, b| {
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
    }

    let mut seen_sim: HashSet<String> = primary
        .similar_artists
        .iter()
        .map(|s| normalize_match_str(&s.name))
        .filter(|s| !s.is_empty())
        .collect();
    for sa in extra.similar_artists {
        let key = normalize_match_str(&sa.name);
        if !key.is_empty() && seen_sim.insert(key) {
            primary.similar_artists.push(sa);
        }
    }

    if added_tracks > 0 || primary.genres.is_empty() || primary.genres == ["Spotify"] {
        for g in extra.genres {
            if g.eq_ignore_ascii_case("Spotify") || g.eq_ignore_ascii_case("SoundCloud") {
                continue;
            }
            if !primary.genres.iter().any(|x| x.eq_ignore_ascii_case(&g)) {
                primary.genres.push(g);
            }
        }
        if primary.genres.len() > 1 {
            primary.genres.retain(|g| !g.eq_ignore_ascii_case("Spotify"));
        }
    }

    primary.tracks_count = primary.tracks_count.max(primary.all_tracks.len() as u64);
    primary.albums_count = primary.albums_count.max(primary.albums.len() as u64);
}

/// Объединяет профили одного артиста с 3 платформ (Spotify + Яндекс Музыка + SoundCloud)
/// в единую карточку с учётом предпочтительного источника (`preferred_source`),
/// отбрасыванием выбивающегося тёзки при согласии двух других площадок и дедупликацией.
pub fn unify_three_platform_profiles_with_pref(
    ym_res: Result<providers::ArtistProfile, String>,
    sp_res: Result<providers::ArtistProfile, String>,
    sc_res: Result<providers::ArtistProfile, String>,
    requested_name: &str,
    preferred_source: Option<&str>,
) -> Result<providers::ArtistProfile, String> {
    let raw_ym = ym_res.ok();
    let raw_sp = sp_res.ok();
    let raw_sc = sc_res.ok();

    let is_usable = |p: &providers::ArtistProfile| {
        !p.all_tracks.is_empty() || !p.popular_tracks.is_empty()
    };

    let mut ym_opt = raw_ym.as_ref().filter(|p| is_usable(p)).cloned();
    let mut sp_opt = raw_sp.as_ref().filter(|p| is_usable(p)).cloned();
    let mut sc_opt = raw_sc.as_ref().filter(|p| is_usable(p)).cloned();

    let pref = preferred_source
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());

    // 1. Попарная проверка согласия между площадками: если 2 площадки совпадают,
    // а 3-я не совпадает ни с одной из них — отбрасываем 3-ю как иностранного тёзку/выброс.
    if ym_opt.is_some() && sp_opt.is_some() && sc_opt.is_some() {
        let ym_ref = ym_opt.as_ref().unwrap();
        let sp_ref = sp_opt.as_ref().unwrap();
        let sc_ref = sc_opt.as_ref().unwrap();
        let ym_sc = profiles_likely_same_artist(ym_ref, sc_ref);
        let ym_sp = profiles_likely_same_artist(ym_ref, sp_ref);
        let sp_sc = profiles_likely_same_artist(sp_ref, sc_ref);

        if ym_sc && !ym_sp && !sp_sc && pref.as_deref() != Some("spotify") {
            sp_opt = None;
        } else if ym_sp && !ym_sc && !sp_sc && pref.as_deref() != Some("soundcloud") {
            sc_opt = None;
        } else if sp_sc && !ym_sp && !ym_sc && pref.as_deref() != Some("yandex") {
            ym_opt = None;
        }
    }

    let merge_matching = |mut primary: providers::ArtistProfile,
                          a: Option<providers::ArtistProfile>,
                          b: Option<providers::ArtistProfile>| {
        ensure_self_platform_catalog(&mut primary);
        if let Some(other) = a {
            if profiles_likely_same_artist(&primary, &other) {
                merge_artist_profiles(&mut primary, other);
            }
        }
        if let Some(other) = b {
            if profiles_likely_same_artist(&primary, &other) {
                merge_artist_profiles(&mut primary, other);
            }
        }
        primary
    };

    let finalize_single = |mut p: providers::ArtistProfile| {
        ensure_self_platform_catalog(&mut p);
        p
    };

    // 2. Авторитет треков всегда за Spotify, если профиль Spotify верифицирован как тот же артист!
    // Исключение — если пользователь открыл карточку с ЯМ/SC, а Spotify оказался иностранным тёзкой или отсутствует.
    match pref.as_deref() {
        Some("yandex") => {
            if let Some(ym) = ym_opt {
                if let Some(sp) = sp_opt {
                    if profiles_likely_same_artist(&sp, &ym) {
                        return Ok(merge_matching(sp, Some(ym), sc_opt));
                    }
                }
                return Ok(merge_matching(ym, None, sc_opt));
            }
        }
        Some("soundcloud") => {
            if let Some(sc) = sc_opt {
                if let Some(sp) = sp_opt {
                    if profiles_likely_same_artist(&sp, &sc) {
                        return Ok(merge_matching(sp, ym_opt, Some(sc)));
                    }
                }
                return Ok(merge_matching(sc, ym_opt, None));
            }
        }
        Some("spotify") => {
            if let Some(sp) = sp_opt {
                return Ok(merge_matching(sp, ym_opt, sc_opt));
            }
        }
        _ => {}
    }

    let audience = |p: &providers::ArtistProfile| p.monthly_listeners.max(p.likes_count);
    let name_matches_req = |p: &providers::ArtistProfile| {
        let req = extract_primary_artist_name(requested_name);
        req.is_empty()
            || providers::names_match_ci(&p.name, &req)
            || exact_solo_artist_match(&req, &p.name)
    };
    let req_cyr = text_has_cyrillic(requested_name);

    // 3. Общая защита от тёзок на Spotify/Deezer (сравнение и с ЯМ, и со SoundCloud)
    if let Some(sp) = sp_opt {
        let sp_aud = audience(&sp);
        let sp_cyr = profile_has_cyrillic(&sp);

        let sp_loses_to_ym = ym_opt
            .as_ref()
            .map(|ym| {
                if !name_matches_req(ym) || profiles_likely_same_artist(&sp, ym) {
                    return false;
                }
                let ym_aud = audience(ym);
                let ym_cyr = profile_has_cyrillic(ym);
                (req_cyr && ym_cyr && !sp_cyr)
                    || (ym_cyr && !sp_cyr && ym_aud >= sp_aud.saturating_mul(3) && ym_aud >= 5_000)
                    || (ym_aud >= sp_aud.saturating_mul(5) && ym_aud >= 20_000)
                    || (ym.all_tracks.len() >= 10 && sp.all_tracks.len() <= 3 && ym_aud >= sp_aud)
            })
            .unwrap_or(false);

        let sp_loses_to_sc = sc_opt
            .as_ref()
            .map(|sc| {
                if !name_matches_req(sc) || profiles_likely_same_artist(&sp, sc) {
                    return false;
                }
                let sc_aud = audience(sc);
                let sc_cyr = profile_has_cyrillic(sc);
                (req_cyr && sc_cyr && !sp_cyr)
                    || (sc_cyr && !sp_cyr && sc_aud >= sp_aud.saturating_mul(5))
                    || (sc_aud >= sp_aud.saturating_mul(10)
                        && sc_aud >= 20_000
                        && sc.all_tracks.len() >= 5)
                    || (sc.all_tracks.len() >= 10
                        && sp.all_tracks.len() <= 3
                        && sc_aud >= sp_aud.saturating_mul(2))
            })
            .unwrap_or(false);

        if !sp_loses_to_ym && !sp_loses_to_sc {
            return Ok(merge_matching(sp, ym_opt, sc_opt));
        }

        // Spotify оказался слабым/иностранным тёзкой: выбираем между ЯМ и SC
        return match (ym_opt, sc_opt) {
            (Some(ym), Some(sc)) => {
                if profiles_likely_same_artist(&ym, &sc) {
                    Ok(merge_matching(ym, Some(sc), None))
                } else if sp_loses_to_ym && !sp_loses_to_sc {
                    Ok(finalize_single(ym))
                } else if sp_loses_to_sc && !sp_loses_to_ym {
                    Ok(finalize_single(sc))
                } else if audience(&sc) >= audience(&ym).saturating_mul(5)
                    && profile_has_cyrillic(&sc)
                    && !profile_has_cyrillic(&ym)
                {
                    Ok(finalize_single(sc))
                } else {
                    Ok(finalize_single(ym))
                }
            }
            (Some(ym), None) => Ok(finalize_single(ym)),
            (None, Some(sc)) => Ok(finalize_single(sc)),
            (None, None) => Ok(finalize_single(sp)),
        };
    }

    // 4. Фоллбэк: если Spotify недоступен, пуст или был отброшен как выброс — используем ЯМ + SoundCloud
    match (ym_opt, sc_opt) {
        (Some(ym), Some(sc)) => {
            if profiles_likely_same_artist(&ym, &sc) {
                return Ok(merge_matching(ym, Some(sc), None));
            }
            if !name_matches_req(&ym) && name_matches_req(&sc) {
                return Ok(finalize_single(sc));
            }
            let ym_cyr = profile_has_cyrillic(&ym);
            let sc_cyr = profile_has_cyrillic(&sc);
            if req_cyr && sc_cyr && !ym_cyr {
                return Ok(finalize_single(sc));
            }
            if sc_cyr && !ym_cyr && audience(&sc) >= audience(&ym).saturating_mul(5) {
                return Ok(finalize_single(sc));
            }
            Ok(finalize_single(ym))
        }
        (Some(ym), None) => Ok(finalize_single(ym)),
        (None, Some(sc)) => Ok(finalize_single(sc)),
        (None, None) => raw_sp
            .or(raw_ym)
            .or(raw_sc)
            .map(finalize_single)
            .ok_or_else(|| "Артист не найден ни на одной площадке".to_string()),
    }
}

/// Объединяет профили одного артиста с 3 платформ (Spotify + Яндекс Музыка + SoundCloud)
/// в единую карточку с приоритетом Spotify, защитой от однофамильцев и дедупликацией.
pub fn unify_three_platform_profiles(
    ym_res: Result<providers::ArtistProfile, String>,
    sp_res: Result<providers::ArtistProfile, String>,
    sc_res: Result<providers::ArtistProfile, String>,
    requested_name: &str,
) -> Result<providers::ArtistProfile, String> {
    unify_three_platform_profiles_with_pref(ym_res, sp_res, sc_res, requested_name, None)
}

#[allow(dead_code)]
/// Загружает объединённую карточку артиста (Spotify-каталог + SoundCloud) параллельно в один профиль.
pub fn fetch_unified_external_artist_profile(
    artist_name: &str,
    artist_id: Option<&str>,
) -> Result<providers::ArtistProfile, String> {
    let sp_id = artist_id.filter(|id| id.starts_with("sp-artist:"));
    let sc_id = artist_id.filter(|id| id.starts_with("sc-artist"));

    let (sp_res, sc_res) = std::thread::scope(|s| {
        let h_sp = s.spawn(|| fetch_spotify_artist_profile_only(artist_name, sp_id));
        let h_sc = s.spawn(|| fetch_soundcloud_artist_profile(artist_name, sc_id));
        (
            h_sp.join().unwrap_or_else(|_| Err("sp panic".to_string())),
            h_sc.join().unwrap_or_else(|_| Err("sc panic".to_string())),
        )
    });

    unify_three_platform_profiles(
        Err("Яндекс Музыка не запрашивалась".to_string()),
        sp_res,
        sc_res,
        artist_name,
    )
}

/// Загружает полную карточку альбома и все его треки из глобального каталога Spotify/Deezer.
pub fn fetch_spotify_album_details_by_name(
    album_name: &str,
    artist_hint: Option<&str>,
    known_album_id: Option<&str>,
) -> Result<providers::AlbumDetails, String> {
    let client = providers::shared_http_client();
    let target_name = album_name.trim();
    let primary_artist = artist_hint
        .map(str::trim)
        .map(|a| a.split(',').next().unwrap_or(a).trim())
        .filter(|s| !s.is_empty());

    let mut resolved_num_id: Option<u64> = known_album_id
        .and_then(|s| s.trim().strip_prefix("sp-album:"))
        .and_then(|n| n.parse::<u64>().ok());

    if resolved_num_id.is_none() && !target_name.is_empty() {
        let norm_target = normalize_match_str(&strip_brackets(target_name));
        let queries: Vec<String> = match primary_artist {
            Some(a) => vec![format!("{} {}", a, target_name), target_name.to_string()],
            None => vec![target_name.to_string()],
        };
        let mut best_match: Option<(i64, u64)> = None;
        for q in queries {
            if let Ok(resp) = client
                .get("https://api.deezer.com/search/album")
                .query(&[("q", q.as_str()), ("limit", "12")])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(7))
                .send()
            {
                if let Some(val) = resp.json::<Value>().ok().and_then(deezer_json_ok) {
                    if let Some(arr) = val.get("data").and_then(|x| x.as_array()) {
                        for al in arr {
                            let Some(al_id) = al.get("id").and_then(|x| x.as_u64()) else {
                                continue;
                            };
                            let al_title = al
                                .get("title")
                                .and_then(|x| x.as_str())
                                .map(clean_text)
                                .unwrap_or_default();
                            let nt = normalize_match_str(&strip_brackets(&al_title));
                            if nt.is_empty() {
                                continue;
                            }
                            let mut score: i64 = 0;
                            if nt == norm_target {
                                score += 110;
                            } else if nt.contains(&norm_target) || norm_target.contains(&nt) {
                                score += 60;
                            } else {
                                continue;
                            }
                            if let Some(pa) = primary_artist {
                                let al_art = al
                                    .pointer("/artist/name")
                                    .and_then(|x| x.as_str())
                                    .unwrap_or("");
                                let ascore = artist_match_score(pa, al_art);
                                if ascore >= 0.85 {
                                    score += 95;
                                } else if ascore >= 0.55 {
                                    score += 35;
                                } else {
                                    score -= 70;
                                }
                            }
                            let nb_tracks = al.get("nb_tracks").and_then(|x| x.as_u64()).unwrap_or(0) as i64;
                            score += nb_tracks.min(35);
                            if score > 20 && best_match.map(|(bs, _)| score > bs).unwrap_or(true) {
                                best_match = Some((score, al_id));
                            }
                        }
                    }
                }
            }
            if best_match.map(|(bs, _)| bs >= 140).unwrap_or(false) {
                break;
            }
        }
        resolved_num_id = best_match.map(|(_, id)| id);
    }

    let Some(aid) = resolved_num_id else {
        return Err("Альбом не найден в каталоге Spotify".to_string());
    };

    let url = format!("https://api.deezer.com/album/{}", aid);
    let val: Value = client
        .get(&url)
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(10))
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    if val.get("error").is_some() {
        return Err("Альбом недоступен в каталоге Spotify".to_string());
    }

    let alb_title = val
        .get("title")
        .and_then(|x| x.as_str())
        .map(clean_text)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| target_name.to_string());
    let alb_cover = val
        .get("cover_xl")
        .or_else(|| val.get("cover_big"))
        .or_else(|| val.get("cover_medium"))
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    let artist = val
        .pointer("/artist/name")
        .and_then(|x| x.as_str())
        .map(clean_text)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| primary_artist.unwrap_or("Неизвестный исполнитель").to_string());
    let artist_id = val
        .pointer("/artist/id")
        .and_then(|x| x.as_u64())
        .map(|id| format!("sp-artist:{}", id));
    let release_date = val
        .get("release_date")
        .and_then(|x| x.as_str())
        .map(|s| s.to_string());
    let year = release_date
        .as_deref()
        .and_then(|d| d.split('-').next())
        .and_then(|y| y.parse::<u64>().ok());
    let rec_type = val
        .get("record_type")
        .and_then(|x| x.as_str())
        .unwrap_or("album");
    let album_type = match rec_type {
        "single" => "Сингл",
        "ep" => "EP",
        "compile" | "compilation" => "Сборник",
        _ => "Альбом",
    }
    .to_string();

    let mut tracks = Vec::new();
    if let Some(arr) = val.pointer("/tracks/data").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(tr) = parse_deezer_track_value(item, Some((&alb_title, alb_cover.as_deref()))) {
                tracks.push(tr);
            }
        }
    }

    Ok(providers::AlbumDetails {
        id: format!("sp-album:{}", aid),
        title: alb_title,
        artist,
        artist_id,
        year,
        release_date,
        album_type,
        cover_url: alb_cover,
        source: "spotify".to_string(),
        tracks,
    })
}

/// Загружает треки альбома из глобального каталога (`sp-album:<id>`).
pub fn fetch_spotify_album_tracks(album_id: &str) -> Result<Vec<TrackItem>, String> {
    let clean_id = album_id
        .trim()
        .trim_start_matches("sp-album:");
    if clean_id.is_empty() || !clean_id.chars().all(|c| c.is_ascii_digit()) {
        return Err("Некорректный идентификатор альбома".to_string());
    }
    let url = format!("https://api.deezer.com/album/{}", clean_id);
    let val: Value = providers::shared_http_client()
        .get(&url)
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(10))
        .send()
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    if val.get("error").is_some() {
        return Err("Альбом недоступен в глобальном каталоге".to_string());
    }

    let alb_title = val
        .get("title")
        .and_then(|x| x.as_str())
        .map(clean_text)
        .unwrap_or_else(|| "Альбом".to_string());
    let alb_cover = val
        .get("cover_xl")
        .or_else(|| val.get("cover_big"))
        .or_else(|| val.get("cover_medium"))
        .and_then(|x| x.as_str());

    let mut out = Vec::new();
    if let Some(arr) = val.pointer("/tracks/data").and_then(|x| x.as_array()) {
        for item in arr {
            if let Some(tr) = parse_deezer_track_value(item, Some((&alb_title, alb_cover))) {
                out.push(tr);
            }
        }
    }
    Ok(out)
}

fn text_has_cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

fn text_has_latin(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_alphabetic())
}

fn text_has_non_english_script(s: &str) -> bool {
    let mut accented_latin = 0usize;
    for c in s.chars() {
        if ('\u{0400}'..='\u{04FF}').contains(&c) // Cyrillic
            || ('\u{3040}'..='\u{30FF}').contains(&c) // Hiragana / Katakana
            || ('\u{4E00}'..='\u{9FFF}').contains(&c) // CJK
            || ('\u{AC00}'..='\u{D7AF}').contains(&c) // Hangul
            || ('\u{0600}'..='\u{06FF}').contains(&c) // Arabic
            || ('\u{0590}'..='\u{05FF}').contains(&c) // Hebrew
            || ('\u{0370}'..='\u{03FF}').contains(&c) // Greek
            || ('\u{0E00}'..='\u{0E7F}').contains(&c) // Thai
            || matches!(
                c,
                'ñ' | 'Ñ'
                    | '¿'
                    | '¡'
                    | 'ç'
                    | 'Ç'
                    | 'ã'
                    | 'Ã'
                    | 'õ'
                    | 'Õ'
                    | 'ß'
                    | 'ğ'
                    | 'Ğ'
                    | 'ş'
                    | 'Ş'
                    | 'ı'
                    | 'İ'
                    | 'á'
                    | 'Á'
                    | 'í'
                    | 'Í'
                    | 'ó'
                    | 'Ó'
                    | 'ú'
                    | 'Ú'
                    | 'à'
                    | 'À'
                    | 'è'
                    | 'È'
                    | 'ì'
                    | 'Ì'
                    | 'ò'
                    | 'Ò'
                    | 'ù'
                    | 'Ù'
                    | 'â'
                    | 'Â'
                    | 'ê'
                    | 'Ê'
                    | 'î'
                    | 'Î'
                    | 'ô'
                    | 'Ô'
                    | 'û'
                    | 'Û'
                    | 'ä'
                    | 'Ä'
                    | 'ö'
                    | 'Ö'
                    | 'ü'
                    | 'Ü'
                    | 'ł'
                    | 'Ł'
                    | 'ż'
                    | 'Ż'
                    | 'ź'
                    | 'Ź'
                    | 'ć'
                    | 'Ć'
                    | 'ś'
                    | 'Ś'
                    | 'å'
                    | 'Å'
                    | 'ø'
                    | 'Ø'
                    | 'æ'
                    | 'Æ'
                    | 'ș'
                    | 'Ș'
                    | 'ț'
                    | 'Ț'
                    | 'ă'
                    | 'Ă'
            )
        {
            return true;
        }
        if matches!(c, 'é' | 'É' | 'ë' | 'Ë' | 'ï' | 'Ï') {
            accented_latin += 1;
            if accented_latin >= 2 {
                return true;
            }
        }
    }
    false
}

fn looks_like_vocal_track(title: &str, artist: &str) -> bool {
    let low: String = format!(" {} {} ", artist, title)
        .to_lowercase()
        .chars()
        .map(|c| match c {
            '(' | ')' | '[' | ']' | '{' | '}' | '/' | '|' => ' ',
            _ => c,
        })
        .collect();
    const VOCAL_MARKERS: &[&str] = &[
        " feat.", " feat ", " ft.", " ft ", " featuring ", " vocal", " lyrics", " lyric ",
        " acapella", " a capella", " karaoke", " singing", " spoken", " podcast",
        " freestyle", " интервью", " стихи", " песня ",
    ];
    VOCAL_MARKERS.iter().any(|m| low.contains(m))
}

/// Проверяет первые 2 буквы ISRC-кода трека (ISO 3166-1 alpha-2 страны регистрации).
/// Это главный индустриальный сигнал, который отличает русские/СНГ/французские/испанские/корейские треки
/// от англоязычных даже при 100% латинском названии (например `ICEGERGERT - Hoodtrapstar` имеет ISRC `RU...`).
pub(crate) fn isrc_is_cis_country(isrc: &str) -> bool {
    let clean = isrc.trim().to_ascii_uppercase();
    if clean.len() < 2 {
        return false;
    }
    matches!(
        &clean[..2],
        "RU" | "UA" | "BY" | "KZ" | "UZ" | "AM" | "GE" | "AZ" | "MD" | "KG"
    )
}

pub(crate) fn isrc_is_non_english_country(isrc: &str) -> bool {
    let clean = isrc.trim().to_ascii_uppercase();
    if clean.len() < 2 {
        return false;
    }
    isrc_is_cis_country(&clean)
        || matches!(
            &clean[..2],
            "FR" | "ES"
                | "MX"
                | "CO"
                | "AR"
                | "CL"
                | "PE"
                | "BR"
                | "PT"
                | "KR"
                | "JP"
                | "CN"
                | "TW"
                | "DE"
                | "AT"
                | "CH"
                | "IT"
                | "PL"
                | "TR"
                | "RO"
                | "BG"
                | "CZ"
                | "SK"
                | "HU"
                | "GR"
                | "TH"
                | "VN"
                | "ID"
                | "IN"
        )
}

pub(crate) fn isrc_is_clearly_non_cis_country(isrc: &str) -> bool {
    let clean = isrc.trim().to_ascii_uppercase();
    if clean.len() < 2 {
        return false;
    }
    if isrc_is_cis_country(&clean) {
        return false;
    }
    matches!(
        &clean[..2],
        "US" | "GB"
            | "UK"
            | "CA"
            | "AU"
            | "NZ"
            | "IE"
            | "FR"
            | "DE"
            | "AT"
            | "CH"
            | "ES"
            | "IT"
            | "JP"
            | "KR"
            | "CN"
            | "TW"
            | "BR"
            | "MX"
            | "CO"
            | "AR"
            | "CL"
            | "PE"
            | "PT"
            | "SE"
            | "NO"
            | "DK"
            | "FI"
            | "NL"
            | "BE"
            | "PL"
            | "TR"
            | "RO"
            | "BG"
            | "CZ"
            | "SK"
            | "HU"
            | "GR"
            | "TH"
            | "VN"
            | "ID"
            | "IN"
            | "ZA"
            | "IL"
            | "NG"
    )
}

fn sc_item_fails_english_metadata(item: &Value) -> bool {
    if let Some(cc) = item.pointer("/user/country_code").and_then(|v| v.as_str()) {
        if isrc_is_non_english_country(cc) {
            return true;
        }
    }
    if let Some(isrc) = item.pointer("/publisher_metadata/isrc").and_then(|v| v.as_str()) {
        if isrc_is_non_english_country(isrc) {
            return true;
        }
    }
    if let Some(uploader) = item.pointer("/user/username").and_then(|v| v.as_str()) {
        if text_has_cyrillic(uploader)
            || text_has_non_english_script(uploader)
            || is_likely_russian_track("", uploader)
        {
            return true;
        }
    }
    for field in [
        item.get("tag_list").and_then(|v| v.as_str()),
        item.get("description").and_then(|v| v.as_str()),
        item.pointer("/user/city").and_then(|v| v.as_str()),
        item.pointer("/user/description").and_then(|v| v.as_str()),
        item.pointer("/publisher_metadata/artist").and_then(|v| v.as_str()),
    ] {
        if let Some(txt) = field {
            if text_has_cyrillic(txt) || text_has_non_english_script(txt) {
                return true;
            }
        }
    }
    false
}

/// Проверка метаданных SoundCloud для фильтра «Иностранный»: отсекаем ТОЛЬКО русские/СНГ треки и кириллицу.
fn sc_item_fails_foreign_metadata(item: &Value) -> bool {
    if let Some(cc) = item.pointer("/user/country_code").and_then(|v| v.as_str()) {
        if isrc_is_cis_country(cc) {
            return true;
        }
    }
    if let Some(isrc) = item.pointer("/publisher_metadata/isrc").and_then(|v| v.as_str()) {
        if isrc_is_cis_country(isrc) {
            return true;
        }
    }
    if let Some(uploader) = item.pointer("/user/username").and_then(|v| v.as_str()) {
        if text_has_cyrillic(uploader) || is_likely_russian_track("", uploader) {
            return true;
        }
    }
    for field in [
        item.get("tag_list").and_then(|v| v.as_str()),
        item.get("description").and_then(|v| v.as_str()),
        item.pointer("/user/city").and_then(|v| v.as_str()),
        item.pointer("/user/description").and_then(|v| v.as_str()),
    ] {
        if let Some(txt) = field {
            if text_has_cyrillic(txt) {
                return true;
            }
        }
    }
    false
}

fn sc_item_is_remix_by_tags(item: &Value) -> bool {
    let tags = item
        .get("tag_list")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let genre = item
        .get("genre")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let cleaned: String = format!("{} {}", tags, genre)
        .to_lowercase()
        .chars()
        .map(|c| match c {
            '"' | '#' | '(' | ')' | '[' | ']' | ',' | '/' | '|' => ' ',
            _ => c,
        })
        .collect();
    let normalized = format!(
        " {} ",
        cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
    );
    normalized.contains(" remix ")
        || normalized.contains(" rmx ")
        || normalized.contains(" ремикс ")
        || normalized.contains(" mashup ")
        || normalized.contains(" мэшап ")
        || normalized.contains(" bootleg ")
        || normalized.contains(" slowed ")
        || normalized.contains(" nightcore ")
        || normalized.contains(" sped up ")
        || normalized.contains(" speed up ")
}

fn playlist_title_is_instrumental_valid(title: &str) -> bool {
    let low = title.trim().to_lowercase();
    if low.is_empty() {
        return false;
    }
    if low.contains("sing along") || low.contains("sing-along") {
        return false;
    }
    let tokens: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric() && c != '-')
        .filter(|t| !t.is_empty())
        .collect();
    const FORBIDDEN_TOKENS: &[&str] = &[
        "songs", "song", "vocal", "vocals", "lyrics", "lyric", "sing", "singing",
        "singer", "singalong", "хиты", "хит", "песни", "песня", "песен",
        "вокал", "вокальные", "караоке", "karaoke",
    ];
    if tokens.iter().any(|t| FORBIDDEN_TOKENS.contains(t)) {
        return false;
    }
    const REQUIRED_MARKERS: &[&str] = &[
        "instrumental", "инструмент", "без слов", "lofi", "lo-fi", "lo fi",
        "ambient", "beats", "beat", "биты", "piano", "пианино", "фортепиано",
        "guitar", "гитар", "classical", "классик", "ost", "soundtrack", "саундтрек",
        "study", "synthwave", "chillhop", "jazz", "джаз", "chillout", "orchestra",
        "focus", "retrowave", "post-rock", "post rock",
    ];
    REQUIRED_MARKERS.iter().any(|m| low.contains(m))
}

/// Известные русскоязычные / СНГ исполнители с латинскими никами, чтобы они никогда
/// не просачивались в «Мою волну» при выбранном фильтре языка «Английский».
const RUSSIAN_LATIN_ARTISTS: &[&str] = &[
    "serega pirat", "serega", "icegergert", "baby melo", "fortuna 812", "unki",
    "madk1d", "dabbackwood", "whole lotta swag", "elyoplugg", "code80", "bato",
    "dope17", "voskresenskii", "nkeeei", "uniqe", "artem shilovets", "kiliana",
    "scirena", "kambulat", "miidas", "daryana", "daybe", "dk", "booker",
    "slava kpss", "zamay", "horus", "cakeboy", "iroh", "flipper floyd",
    "fem.love", "104", "niman", "tumaniyo", "ollane", "polyana", "mellowbite",
    "ghostface playa", "playaphonk",
    "kizaru", "pharaoh", "face", "big baby tape",
    "obladaet", "shadowraze", "zxcursed", "miyagi", "andy panda", "morgenshtern",
    "ic3peak", "oxxxymiron", "lizer", "gone.fludd", "gone fludd", "og buda",
    "mayot", "soda luv", "scally milano", "uglystephan", "bushido zho", "aarne",
    "yanix", "markul", "scriptonite", "skriptonit", "t-fest", "lida", "cmh",
    "gspd", "dead blonde", "mzlff", "pyrokinesis", "kai angel", "9mice",
    "heronwater", "friendly thug 52 ngg", "alblak 52", "toxi$", "macan", "basta",
    "kasta", "noize mc", "bumble beezy", "thrill pill", "dvrst", "lxst cxntury",
    "kaito shoma", "slava marlow", "instasamka", "eldzhey", "feduk", "allj",
    "mot", "egor kreed", "jony", "rakhim", "rauf & faik", "hammali", "navai",
    "zivert", "niletto", "klava koka", "artik & asti", "sqwoz bab", "koresh",
    "jeembo", "tveth", "boulevard depo", "saluki", "truwer", "blago white",
    "lovv66", "platina", "lil krystalll", "rocket", "xolidayboy", "tri dnya dozhdya",
    "kis-kis", "nervy", "lsp", "maks korzh", "zemfira", "kino", "splean", "bi-2",
    "lumen", "wildways", "shortparis", "molchat doma", "chernikovskaya hata",
    "ploho", "buerak", "ssshhhiiittt", "poshlaya molly", "monetochka", "dora",
    "gio pika", "kaspiyskiy gruz", "guf", "ak-47", "noggano", "endshpil",
    "jah khalib", "little big", "cream soda", "the hatters", "2rbina 2rista",
    "anacondaz", "pornofilmy", "mukka", "verbee", "konfuz", "andrey gubin",
    "ruki vverh", "t.a.t.u.", "serebro", "loboda", "dima bilan", "sergey lazarev",
    "shaman", "163onmyneck", "pasha technik", "krovostok", "rem digga", "smoky mo",
    "lildrughill", "lil morty", "white punk", "thomas mraz", "i61", "mnogoznaal",
    "loqiemean", "atl", "v $ x v prince", "irina kairatovna", "maslo chernogo tmina",
    "morgenstern", "timati", "l'one", "flesh", "a.v.g", "jakone", "ramil",
];

const RUSSIAN_TRANSLIT_WORDS: &[&str] = &[
    "serega", "pirat", "tebya", "menya", "lyubov", "serdtse", "vremya", "gorod",
    "zhizn", "privet", "skazhi", "znayu", "hochu", "kholod", "zima", "vesna",
    "doroga", "pochemu", "zachem", "kogda", "nikogda", "navsegda", "prosti",
    "verni", "dusha", "glaza", "slezy", "dozhd", "sneg", "veter", "ogon", "voda",
    "nebo", "zvezdy", "solntse", "tishina", "pustota", "temnota", "krylya",
    "strakh", "mechta", "nadezhda", "smert", "pulya", "gubin", "korzh", "shanson",
];

/// Частые французские / испанские / немецкие слова без диакритики (чтобы отсекать французский рэп Deezer при выборе «Английский»).
const NON_ENGLISH_LATIN_STOPWORDS: &[&str] = &[
    "avec", "dans", "pour", "tout", "mais", "sans", "chez", "jamais", "toujours",
    "nous", "vous", "une", "des", "les", "aux", "sur", "pas", "qui", "que", "quoi",
    "para", "pero", "como", "todo", "nada", "siempre", "nunca", "corazon", "amor",
    "noche", "vida", "maquiavelico", "canserbero", "reggaeton", "espanol",
    "korea", "korean", "kpop", "jpop", "brasil", "brazil", "francais",
    "punjabi", "punajbi", "hindi", "bollywood", "bhangra", "sufi", "urdu",
    "comigo", "foguete", "pinga", "peste", "stiu", "vrea", "dhola", "akhiyan",
    "ich", "und", "nicht", "mein", "dein", "sein", "wir", "ihr",
    "mit", "von", "aus", "auf",
];

fn normalize_word_tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '$' && c != '.')
        .filter(|w| !w.is_empty())
        .map(|w| w.trim_matches('.').to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

pub(crate) fn is_likely_russian_track(title: &str, artist: &str) -> bool {
    if text_has_cyrillic(title) || text_has_cyrillic(artist) {
        return true;
    }
    let artist_low = artist.to_lowercase();
    for seg in artist_low.split([',', '&', '×']).flat_map(|s| s.split(" x ")).map(str::trim) {
        let seg_clean = seg
            .trim_start_matches("feat.")
            .trim_start_matches("ft.")
            .trim();
        if !seg_clean.is_empty() && RUSSIAN_LATIN_ARTISTS.iter().any(|&a| a == seg_clean) {
            return true;
        }
    }
    if RUSSIAN_LATIN_ARTISTS
        .iter()
        .any(|&a| a.contains(' ') && artist_low.contains(a))
    {
        return true;
    }
    let combined = format!("{} {}", artist, title);
    let tokens = normalize_word_tokens(&combined);
    if tokens
        .iter()
        .any(|t| RUSSIAN_TRANSLIT_WORDS.iter().any(|&w| w == t))
    {
        return true;
    }
    false
}

fn has_non_english_latin_stopwords(title: &str, artist: &str) -> bool {
    let combined = format!("{} {}", artist, title);
    let low = combined.to_lowercase();
    if low.contains("c'est") || low.contains("j'ai") || low.contains("l'amour") || low.contains("d'un") || low.contains("est-ce") {
        return true;
    }
    let tokens = normalize_word_tokens(&combined);
    let hits = tokens
        .iter()
        .filter(|t| NON_ENGLISH_LATIN_STOPWORDS.iter().any(|&w| w == t.as_str()))
        .count();
    hits >= 1
}

pub(crate) fn matches_wave_language_filter(
    title: &str,
    artist: &str,
    language: Option<&str>,
    trusted_playlist_lang: bool,
) -> bool {
    let Some(lang) = language.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let lower = lang.to_lowercase();
    if lower.contains("люб") || lower == "any" {
        return true;
    }
    let combined = format!("{} {}", artist, title);
    if lower.contains("рус") || lower == "russian" || lower == "ru" {
        if text_has_cyrillic(&combined) || is_likely_russian_track(title, artist) {
            return true;
        }
        if trusted_playlist_lang
            && !combined.chars().any(|c| {
                ('\u{3040}'..='\u{9FFF}').contains(&c)
                    || ('\u{AC00}'..='\u{D7AF}').contains(&c)
                    || matches!(c, 'ö' | 'Ö' | 'ü' | 'Ü' | 'ä' | 'Ä' | 'é' | 'É' | 'è' | 'È' | 'ñ' | 'Ñ' | 'ç' | 'Ç' | 'ß' | 'å' | 'Å' | 'ø' | 'Ø')
            })
        {
            return true;
        }
        false
    } else if lower.contains("иностр") || lower == "foreign" {
        if text_has_cyrillic(&combined) || is_likely_russian_track(title, artist) {
            return false;
        }
        true
    } else if lower.contains("англ") || lower == "english" || lower == "en" {
        if is_likely_russian_track(title, artist) {
            return false;
        }
        if text_has_non_english_script(&combined) || has_non_english_latin_stopwords(title, artist) {
            return false;
        }
        text_has_latin(&combined)
    } else if lower.contains("без слов") || lower.contains("инструм") || lower == "instrumental" {
        if looks_like_vocal_track(title, artist) {
            return false;
        }
        if trusted_playlist_lang {
            return true;
        }
        let low = combined.to_lowercase();
        low.contains("instrumental")
            || low.contains("beat")
            || low.contains("lofi")
            || low.contains("lo-fi")
            || low.contains("ambient")
            || low.contains("piano")
            || low.contains("synth")
            || low.contains("phonk")
            || low.contains("guitar")
            || low.contains("orchestra")
            || low.contains("soundtrack")
            || low.contains("ost")
    } else {
        true
    }
}

/// Возвращает Deezer `genre_id` для официальных жанровых чартов (`/chart/{id}/tracks`), как станции жанров в ЯМ.
fn deezer_genre_id_for_wave(genre: Option<&str>) -> Option<u64> {
    let gl = genre?.trim().to_lowercase();
    // Поджанры проверяем раньше широких жанров (например "битпоп"/"bitpop" до "поп"/"pop").
    if gl.contains("биг-бит")
        || gl.contains("биг бит")
        || gl.contains("big-beat")
        || gl.contains("big beat")
        || gl.contains("битпоп")
        || gl.contains("bitpop")
        || gl.contains("синтвейв")
        || gl.contains("ночной вайб")
        || gl.contains("synthwave")
        || gl.contains("электр")
        || gl.contains("electro")
    {
        Some(106) // Electro / Synthwave / Big-beat / Bitpop
    } else if gl.contains("хип")
        || gl.contains("рэп")
        || gl.contains("hip")
        || gl.contains("rap")
        || gl.contains("фонк")
        || gl.contains("phonk")
    {
        Some(116) // Rap/Hip Hop / Phonk
    } else if gl.contains("метал") || gl.contains("metal") {
        Some(464) // Metal
    } else if gl.contains("рок") || gl.contains("rock") {
        Some(152) // Rock
    } else if gl.contains("инди") || gl.contains("indie") {
        Some(85) // Alternative / Indie
    } else if gl.contains("r'n'b")
        || gl.contains("r&b")
        || gl.contains("rnb")
        || gl.contains("рнб")
        || gl.contains("соул")
        || gl.contains("soul")
    {
        Some(165) // R&B / Soul
    } else if gl.contains("джаз")
        || gl.contains("jazz")
        || gl.contains("бибоп")
        || gl.contains("bebop")
    {
        Some(129) // Jazz / Bebop
    } else if gl.contains("акуст")
        || gl.contains("acoustic")
        || gl.contains("фолк")
        || gl.contains("folk")
    {
        Some(466) // Folk / Acoustic
    } else if gl.contains("классик") || gl.contains("classical") {
        Some(98) // Classical
    } else if gl.contains("поп") || gl.contains("pop") {
        Some(132) // Pop
    } else {
        None
    }
}

/// Подбирает точные запросы для поиска курируемых плейлистов (Deezer/SoundCloud),
/// комбинируя ВСЕ активные фильтры (жанр + настроение + занятие + характер + язык) по аналогии с ЯМ.
fn build_wave_playlist_queries(
    mood: Option<&str>,
    activity: Option<&str>,
    character: Option<&str>,
    genre: Option<&str>,
    language: Option<&str>,
) -> Vec<(String, bool)> {
    // (query, trusted_language_match)
    let mut out: Vec<(String, bool)> = Vec::new();
    let mut push_unique = |q: String, trusted: bool| {
        let trimmed = q.trim().to_string();
        if !trimmed.is_empty() && !out.iter().any(|(x, _)| x.eq_ignore_ascii_case(&trimmed)) {
            out.push((trimmed, trusted));
        }
    };

    let lang_low = language.unwrap_or("").trim().to_lowercase();
    let is_rus = lang_low.contains("рус") || lang_low == "russian" || lang_low == "ru";
    let is_eng = lang_low.contains("англ") || lang_low == "english" || lang_low == "en";
    let is_foreign = lang_low.contains("иностр") || lang_low == "foreign";
    let is_non_rus = is_eng || is_foreign;
    let is_instrumental = lang_low.contains("без слов")
        || lang_low.contains("инструм")
        || lang_low == "instrumental";

    let gl = genre.unwrap_or("").trim().to_lowercase();
    let ml = mood.unwrap_or("").trim().to_lowercase();
    let al = activity.unwrap_or("").trim().to_lowercase();
    let cl = character.unwrap_or("").trim().to_lowercase();
    let cur_year = providers::current_utc_year();
    let year_suffix = if cl.contains("новин") {
        format!(" {}", cur_year)
    } else {
        String::new()
    };

    // 1. Инструментальный режим («Без слов»): комбинируем с жанром / настроением / занятием / новинками
    if is_instrumental {
        if gl.contains("биг-бит") || gl.contains("биг бит") || gl.contains("big-beat") || gl.contains("big beat") {
            push_unique(format!("big beat instrumental{}", year_suffix), true);
        } else if gl.contains("битпоп") || gl.contains("bitpop") {
            push_unique(format!("bitpop chiptune instrumental{}", year_suffix), true);
        } else if gl.contains("синтвейв") || gl.contains("ночной вайб") || gl.contains("synthwave") {
            push_unique(format!("synthwave retrowave instrumental{}", year_suffix), true);
        } else if gl.contains("фонк") || gl.contains("phonk") {
            push_unique(format!("drift phonk instrumental{}", year_suffix), true);
        } else if gl.contains("бибоп") || gl.contains("bebop") {
            push_unique(format!("bebop jazz instrumental{}", year_suffix), true);
        } else if gl.contains("джаз") || gl.contains("jazz") {
            push_unique(format!("jazz instrumental{}", year_suffix), true);
        } else if gl.contains("r'n'b") || gl.contains("r&b") || gl.contains("rnb") || gl.contains("рнб") || gl.contains("соул") || gl.contains("soul") {
            push_unique(format!("r&b soul instrumental{}", year_suffix), true);
        } else if gl.contains("метал") || gl.contains("metal") {
            push_unique(format!("instrumental metal guitar{}", year_suffix), true);
        } else if gl.contains("классик") || gl.contains("classical") {
            push_unique(format!("classical piano orchestra{}", year_suffix), true);
        } else if gl.contains("шансон") || gl.contains("chanson") {
            push_unique(format!("chanson guitar instrumental{}", year_suffix), true);
        } else if gl.contains("поп") || gl.contains("pop") {
            push_unique(format!("pop piano instrumental{}", year_suffix), true);
        } else if gl.contains("рок") || gl.contains("rock") {
            push_unique(format!("instrumental post rock{}", year_suffix), true);
        } else if gl.contains("акуст") || gl.contains("acoustic") || gl.contains("фолк") {
            push_unique(format!("acoustic guitar instrumental{}", year_suffix), true);
        } else if gl.contains("электр") || gl.contains("electro") {
            push_unique(format!("electronic ambient instrumental{}", year_suffix), true);
            push_unique("synthwave instrumental".to_string(), true);
        } else if gl.contains("хип") || gl.contains("рэп") || gl.contains("hip") || gl.contains("rap") {
            push_unique(format!("hip hop instrumental beats{}", year_suffix), true);
        } else if gl.contains("инди") || gl.contains("indie") {
            push_unique(format!("indie instrumental chill{}", year_suffix), true);
        } else if gl.contains("лоу") || gl.contains("lofi") || gl.contains("lo-fi") {
            push_unique(format!("lofi instrumental beats{}", year_suffix), true);
        } else if !gl.is_empty() {
            push_unique(format!("{} instrumental{}", gl, year_suffix), true);
        }

        if ml.contains("мрач") {
            push_unique("dark ambient instrumental".to_string(), true);
        } else if ml.contains("бодр") || al.contains("трен") {
            push_unique("phonk workout instrumental".to_string(), true);
        } else if ml.contains("груст") || ml.contains("романт") {
            push_unique("sad piano instrumental".to_string(), true);
        } else if ml.contains("спокой") || al.contains("фокус") || al.contains("код") {
            push_unique("lofi study instrumental".to_string(), true);
            push_unique("deep focus ambient".to_string(), true);
        } else if al.contains("дорог") || al.contains("ноч") {
            push_unique("night drive synthwave".to_string(), true);
        } else if al.contains("чилл") {
            push_unique("chillout lounge instrumental".to_string(), true);
        }
        push_unique(format!("lofi instrumental beats{}", year_suffix), true);
        push_unique("ambient chill instrumental".to_string(), true);
        return out;
    }

    // 2. Комбинированный приоритетный запрос (Жанр + Настроение + Занятие + Новинки + Язык)
    // Лаконичный (2–3 ключевых слова), всегда идёт ПЕРВЫМ, чтобы ни один фильтр не потерялся!
    let genre_ru: Option<&str> = if gl.contains("биг-бит") || gl.contains("биг бит") || gl.contains("big-beat") || gl.contains("big beat") {
        Some("биг-бит")
    } else if gl.contains("битпоп") || gl.contains("bitpop") {
        Some("битпоп")
    } else if gl.contains("синтвейв") || gl.contains("ночной вайб") || gl.contains("synthwave") {
        Some("синтвейв")
    } else if gl.contains("фонк") || gl.contains("phonk") {
        Some("фонк")
    } else if gl.contains("бибоп") || gl.contains("bebop") {
        Some("бибоп")
    } else if gl.contains("джаз") || gl.contains("jazz") {
        Some("джаз")
    } else if gl.contains("r'n'b") || gl.contains("r&b") || gl.contains("rnb") || gl.contains("рнб") || gl.contains("соул") || gl.contains("soul") {
        Some("r&b")
    } else if gl.contains("метал") || gl.contains("metal") {
        Some("метал")
    } else if gl.contains("классик") || gl.contains("classical") {
        Some("классика")
    } else if gl.contains("шансон") || gl.contains("chanson") {
        Some("шансон")
    } else if gl.contains("поп") || gl.contains("pop") {
        Some("русский поп")
    } else if gl.contains("хип") || gl.contains("рэп") || gl.contains("hip") || gl.contains("rap") {
        Some("русский рэп")
    } else if gl.contains("рок") || gl.contains("rock") {
        Some("русский рок")
    } else if gl.contains("инди") || gl.contains("indie") {
        Some("русский инди")
    } else if gl.contains("электр") || gl.contains("electro") {
        Some("русская электроника")
    } else if gl.contains("лоу") || gl.contains("lofi") || gl.contains("lo-fi") {
        Some("лоу-фай")
    } else if gl.contains("акуст") || gl.contains("acoustic") || gl.contains("фолк") {
        Some("акустика")
    } else if !gl.is_empty() {
        Some(gl.as_str())
    } else {
        None
    };
    let genre_en: Option<&str> = if gl.contains("биг-бит") || gl.contains("биг бит") || gl.contains("big-beat") || gl.contains("big beat") {
        Some("big beat")
    } else if gl.contains("битпоп") || gl.contains("bitpop") {
        Some("bitpop")
    } else if gl.contains("синтвейв") || gl.contains("ночной вайб") || gl.contains("synthwave") {
        Some("synthwave")
    } else if gl.contains("фонк") || gl.contains("phonk") {
        Some("phonk")
    } else if gl.contains("бибоп") || gl.contains("bebop") {
        Some("bebop")
    } else if gl.contains("джаз") || gl.contains("jazz") {
        Some("jazz")
    } else if gl.contains("r'n'b") || gl.contains("r&b") || gl.contains("rnb") || gl.contains("рнб") || gl.contains("соул") || gl.contains("soul") {
        Some("r&b")
    } else if gl.contains("метал") || gl.contains("metal") {
        Some("metal")
    } else if gl.contains("классик") || gl.contains("classical") {
        Some("classical")
    } else if gl.contains("шансон") || gl.contains("chanson") {
        Some("chanson")
    } else if gl.contains("поп") || gl.contains("pop") {
        Some("pop")
    } else if gl.contains("хип") || gl.contains("рэп") || gl.contains("hip") || gl.contains("rap") {
        Some("hip hop")
    } else if gl.contains("рок") || gl.contains("rock") {
        Some("rock")
    } else if gl.contains("инди") || gl.contains("indie") {
        Some("indie")
    } else if gl.contains("электр") || gl.contains("electro") {
        Some("electronic")
    } else if gl.contains("лоу") || gl.contains("lofi") || gl.contains("lo-fi") {
        Some("lofi")
    } else if gl.contains("акуст") || gl.contains("acoustic") || gl.contains("фолк") {
        Some("acoustic")
    } else if !gl.is_empty() {
        Some(gl.as_str())
    } else {
        None
    };

    let mood_word_ru = if ml.contains("груст") {
        Some("грустный")
    } else if ml.contains("бодр") || ml.contains("энерг") {
        Some("бодрый")
    } else if ml.contains("спокой") {
        Some("спокойный")
    } else if ml.contains("весел") || ml.contains("весё") {
        Some("весёлый")
    } else if ml.contains("мрач") {
        Some("мрачный")
    } else if ml.contains("романт") {
        Some("лирика")
    } else {
        None
    };
    let mood_word_en = if ml.contains("груст") {
        Some("sad")
    } else if ml.contains("бодр") || ml.contains("энерг") {
        Some("energetic")
    } else if ml.contains("спокой") {
        Some("chill")
    } else if ml.contains("весел") || ml.contains("весё") {
        Some("happy")
    } else if ml.contains("мрач") {
        Some("dark")
    } else if ml.contains("романт") {
        Some("romantic")
    } else {
        None
    };

    let act_word_ru = if al.contains("трен") {
        Some("тренировка")
    } else if al.contains("дорог") {
        Some("в дорогу")
    } else if al.contains("фокус") || al.contains("код") {
        Some("фокус")
    } else if al.contains("чилл") {
        Some("чилл")
    } else if al.contains("ноч") {
        Some("ночная")
    } else {
        None
    };
    let act_word_en = if al.contains("трен") {
        Some("workout")
    } else if al.contains("дорог") {
        Some("drive")
    } else if al.contains("фокус") {
        Some("focus")
    } else if al.contains("код") {
        Some("coding")
    } else if al.contains("чилл") {
        Some("chill")
    } else if al.contains("ноч") {
        Some("night")
    } else {
        None
    };

    let (comb_m, comb_g, comb_a, comb_trusted) = if is_rus {
        (mood_word_ru, genre_ru, act_word_ru, true)
    } else {
        (mood_word_en, genre_en, act_word_en, is_non_rus)
    };
    match (comb_m, comb_g, comb_a) {
        (Some(m), Some(g), Some(a)) => {
            let joined = format!("{} {} {}", m, g, a);
            if joined.split_whitespace().count() <= 3 {
                push_unique(format!("{}{}", joined, year_suffix), comb_trusted);
            } else {
                push_unique(format!("{} {}{}", m, g, year_suffix), comb_trusted);
                push_unique(format!("{} {}{}", g, a, year_suffix), comb_trusted);
            }
        }
        (Some(m), Some(g), None) => {
            push_unique(format!("{} {}{}", m, g, year_suffix), comb_trusted);
        }
        (None, Some(g), Some(a)) => {
            push_unique(format!("{} {}{}", g, a, year_suffix), comb_trusted);
        }
        (Some(m), None, Some(a)) => {
            push_unique(format!("{} {}{}", m, a, year_suffix), comb_trusted);
        }
        (Some(x), None, None) | (None, Some(x), None) | (None, None, Some(x))
            if !year_suffix.is_empty() =>
        {
            push_unique(format!("{}{}", x, year_suffix), comb_trusted);
        }
        _ => {}
    }

    // 3. Точные запросы по Жанру (поджанры раньше широких жанров + catch-all для любого неизвестного жанра!)
    if !gl.is_empty() {
        if gl.contains("биг-бит") || gl.contains("биг бит") || gl.contains("big-beat") || gl.contains("big beat") {
            if is_rus {
                push_unique("русский биг-бит".to_string(), true);
                push_unique("биг-бит электроника".to_string(), true);
            } else {
                push_unique("big beat electronic".to_string(), is_non_rus);
                push_unique("big beat breakbeat".to_string(), is_non_rus);
            }
        } else if gl.contains("битпоп") || gl.contains("bitpop") {
            if is_rus {
                push_unique("битпоп электроника".to_string(), true);
                push_unique("русский чиптюн".to_string(), true);
            } else {
                push_unique("bitpop chiptune".to_string(), is_non_rus);
                push_unique("bitpop synthpop".to_string(), is_non_rus);
            }
        } else if gl.contains("синтвейв") || gl.contains("ночной вайб") || gl.contains("synthwave") {
            if is_rus {
                push_unique("русский синтвейв".to_string(), true);
                push_unique("ночной вайб синтвейв".to_string(), true);
            } else {
                push_unique("synthwave retrowave".to_string(), is_non_rus);
                push_unique("synthwave night drive".to_string(), is_non_rus);
            }
        } else if gl.contains("фонк") || gl.contains("phonk") {
            if is_rus {
                push_unique("русский фонк".to_string(), true);
                push_unique("дрифт фонк".to_string(), true);
            } else {
                push_unique("drift phonk".to_string(), is_non_rus);
                push_unique("phonk house".to_string(), is_non_rus);
            }
        } else if gl.contains("бибоп") || gl.contains("bebop") {
            if is_rus {
                push_unique("бибоп джаз".to_string(), true);
                push_unique("русский джаз".to_string(), true);
            } else {
                push_unique("bebop jazz".to_string(), is_non_rus);
                push_unique("hard bop jazz".to_string(), is_non_rus);
            }
        } else if gl.contains("джаз") || gl.contains("jazz") {
            if is_rus {
                push_unique("русский джаз".to_string(), true);
                push_unique("джаз музыка".to_string(), true);
            } else {
                push_unique("jazz classics".to_string(), is_non_rus);
                push_unique("smooth jazz".to_string(), is_non_rus);
            }
        } else if gl.contains("r'n'b") || gl.contains("r&b") || gl.contains("rnb") || gl.contains("рнб") || gl.contains("соул") || gl.contains("soul") {
            if is_rus {
                push_unique("русский r&b".to_string(), true);
                push_unique("русский рнб соул".to_string(), true);
            } else {
                push_unique("r&b soul hits".to_string(), is_non_rus);
                push_unique("r&b chill vibes".to_string(), is_non_rus);
            }
        } else if gl.contains("метал") || gl.contains("metal") {
            if is_rus {
                push_unique("русский метал".to_string(), true);
                push_unique("тяжелый русский рок".to_string(), true);
            } else {
                push_unique("heavy metal hits".to_string(), is_non_rus);
                push_unique("metal rock".to_string(), is_non_rus);
            }
        } else if gl.contains("классик") || gl.contains("classical") {
            if is_rus {
                push_unique("классическая музыка".to_string(), true);
                push_unique("русская классика".to_string(), true);
            } else {
                push_unique("classical music".to_string(), is_non_rus);
                push_unique("classical piano".to_string(), is_non_rus);
            }
        } else if gl.contains("шансон") || gl.contains("chanson") {
            if is_rus {
                push_unique("русский шансон".to_string(), true);
                push_unique("шансон хиты".to_string(), true);
            } else {
                push_unique("french chanson".to_string(), is_non_rus);
                push_unique("chanson hits".to_string(), is_non_rus);
            }
        } else if gl.contains("поп") || gl.contains("pop") {
            if is_rus {
                push_unique("русский поп".to_string(), true);
                push_unique("русская поп музыка".to_string(), true);
            } else {
                push_unique("pop hits".to_string(), is_non_rus);
                push_unique("modern pop".to_string(), is_non_rus);
            }
        } else if gl.contains("хип") || gl.contains("рэп") || gl.contains("hip") || gl.contains("rap") {
            if is_rus {
                push_unique("русский рэп".to_string(), true);
                push_unique("русский хип хоп".to_string(), true);
            } else {
                push_unique("hip hop rap".to_string(), is_non_rus);
                push_unique("trap rap hits".to_string(), is_non_rus);
            }
        } else if gl.contains("рок") || gl.contains("rock") {
            if is_rus {
                push_unique("русский рок".to_string(), true);
                push_unique("русский пост панк".to_string(), true);
            } else {
                push_unique("rock hits".to_string(), is_non_rus);
                push_unique("alternative rock".to_string(), is_non_rus);
            }
        } else if gl.contains("инди") || gl.contains("indie") {
            if is_rus {
                push_unique("русский инди".to_string(), true);
                push_unique("инди музыка русская".to_string(), true);
            } else {
                push_unique("indie pop rock".to_string(), is_non_rus);
                push_unique("indie hits".to_string(), is_non_rus);
            }
        } else if gl.contains("электр") || gl.contains("electro") {
            if is_rus {
                push_unique("русская электроника".to_string(), true);
                push_unique("русский хаус электроника".to_string(), true);
            } else {
                push_unique("electronic house".to_string(), is_non_rus);
                push_unique("edm dance electronic".to_string(), is_non_rus);
            }
        } else if gl.contains("лоу") || gl.contains("lofi") || gl.contains("lo-fi") {
            if is_rus {
                push_unique("русский лоу фай".to_string(), true);
                push_unique("спокойная русская музыка".to_string(), true);
            } else {
                push_unique("lofi chill beats".to_string(), true);
                push_unique("lo-fi study relax".to_string(), true);
            }
        } else if gl.contains("акуст") || gl.contains("acoustic") || gl.contains("фолк") {
            if is_rus {
                push_unique("русская акустика".to_string(), true);
                push_unique("под гитару русские".to_string(), true);
            } else {
                push_unique("acoustic chill hits".to_string(), is_non_rus);
                push_unique("acoustic guitar songs".to_string(), is_non_rus);
            }
        } else {
            // Catch-all: НИ ОДИН жанр не должен провалиться в "top hits"!
            if is_rus {
                push_unique(format!("русский {}", gl), true);
                push_unique(gl.clone(), true);
            } else {
                push_unique(format!("{} hits", gl), is_non_rus);
                push_unique(gl.clone(), is_non_rus);
            }
        }
    }

    // 4. Точные запросы по Настроению (без перекоса в русский рэп!)
    if !ml.is_empty() {
        if ml.contains("бодр") || ml.contains("энерг") {
            if is_rus {
                push_unique("бодрая русская музыка".to_string(), true);
                push_unique("энергичные русские хиты".to_string(), true);
            } else {
                push_unique("workout energy hits".to_string(), is_non_rus);
                push_unique("upbeat pop dance".to_string(), is_non_rus);
            }
        } else if ml.contains("спокой") {
            if is_rus {
                push_unique("спокойная русская музыка".to_string(), true);
                push_unique("русский инди чилл".to_string(), true);
            } else {
                push_unique("chill vibes relaxing".to_string(), is_non_rus);
                push_unique("soft indie chill".to_string(), is_non_rus);
            }
        } else if ml.contains("груст") {
            if is_rus {
                push_unique("грустные русские песни".to_string(), true);
                push_unique("русская меланхолия".to_string(), true);
            } else {
                push_unique("sad songs hits".to_string(), is_non_rus);
                push_unique("sad indie pop".to_string(), is_non_rus);
            }
        } else if ml.contains("весел") || ml.contains("весё") {
            if is_rus {
                push_unique("русский поп хиты".to_string(), true);
                push_unique("веселая русская музыка".to_string(), true);
            } else {
                push_unique("happy pop hits".to_string(), is_non_rus);
                push_unique("summer dance pop".to_string(), is_non_rus);
            }
        } else if ml.contains("мрач") {
            if is_rus {
                push_unique("русский пост панк".to_string(), true);
                push_unique("мрачная русская музыка".to_string(), true);
            } else {
                push_unique("dark trap phonk".to_string(), is_non_rus);
                push_unique("dark alternative synthwave".to_string(), is_non_rus);
            }
        } else if ml.contains("романт") {
            if is_rus {
                push_unique("русская лирика".to_string(), true);
                push_unique("романтические русские песни".to_string(), true);
            } else {
                push_unique("romantic r&b chill".to_string(), is_non_rus);
                push_unique("love songs pop".to_string(), is_non_rus);
            }
        }
    }

    // 5. Точные запросы по Занятию
    if !al.is_empty() {
        if al.contains("трен") {
            if is_rus {
                push_unique("русская музыка тренировка".to_string(), true);
                push_unique("фонк тренировка".to_string(), true);
            } else {
                push_unique("gym workout hits".to_string(), is_non_rus);
                push_unique("phonk workout bass".to_string(), is_non_rus);
            }
        } else if al.contains("дорог") {
            if is_rus {
                push_unique("русские треки в дорогу".to_string(), true);
                push_unique("русский драйв".to_string(), true);
            } else {
                push_unique("night drive road trip".to_string(), is_non_rus);
                push_unique("driving hits".to_string(), is_non_rus);
            }
        } else if al.contains("фокус") {
            if is_rus {
                push_unique("спокойная фоновая музыка".to_string(), true);
                push_unique("русский инди фокус".to_string(), true);
            } else {
                push_unique("deep focus lofi".to_string(), true);
                push_unique("focus ambient beats".to_string(), true);
            }
        } else if al.contains("код") {
            if is_rus {
                push_unique("русский чилл для работы".to_string(), true);
                push_unique("русская электроника фокус".to_string(), true);
            } else {
                push_unique("coding lofi beats".to_string(), true);
                push_unique("programming focus electronic".to_string(), true);
            }
        } else if al.contains("чилл") {
            if is_rus {
                push_unique("вечерний чилл русская".to_string(), true);
            } else {
                push_unique("evening chillout lounge".to_string(), is_non_rus);
                push_unique("chill vibes lofi".to_string(), is_non_rus);
            }
        } else if al.contains("ноч") {
            if is_rus {
                push_unique("ночная русская музыка".to_string(), true);
            } else {
                push_unique("late night chill".to_string(), is_non_rus);
                push_unique("midnight drive synthwave".to_string(), is_non_rus);
            }
        }
    }

    // 6. Характер («Новинки» / «Популярное» / «Незнакомое»)
    if cl.contains("новин") {
        let cur_year = providers::current_utc_year();
        if is_rus {
            push_unique(format!("русские новинки {}", cur_year), true);
            push_unique(format!("русские хиты {}", cur_year), true);
            push_unique(format!("новинки музыки {}", cur_year), true);
            push_unique("новинки".to_string(), true);
        } else {
            push_unique(format!("new music friday {}", cur_year), is_non_rus);
            push_unique(format!("new releases {}", cur_year), is_non_rus);
            push_unique(format!("fresh hits {}", cur_year), is_non_rus);
            push_unique(format!("new music {}", cur_year), is_non_rus);
        }
    } else if cl.contains("попул") {
        if is_rus {
            push_unique("топ россия хиты".to_string(), true);
            push_unique("русские хиты".to_string(), true);
        } else {
            push_unique("top global hits".to_string(), is_non_rus);
            push_unique("pop rap top hits".to_string(), is_non_rus);
        }
    } else if cl.contains("незнак") {
        if is_rus {
            if let Some(gr) = genre_ru {
                push_unique(format!("{} андеграунд", gr), true);
            } else {
                push_unique("русский инди андеграунд".to_string(), true);
                push_unique("новые русские артисты".to_string(), true);
            }
        } else if let Some(ge) = genre_en {
            push_unique(format!("underground {}", ge), is_non_rus);
        } else {
            push_unique("underground indie discovery".to_string(), is_non_rus);
            push_unique("hidden gems indie".to_string(), is_non_rus);
        }
    }

    drop(push_unique);

    if out.is_empty() {
        if is_rus {
            out.push(("русские хиты".to_string(), true));
            out.push(("русский поп".to_string(), true));
        } else if is_eng {
            out.push(("top english hits".to_string(), true));
            out.push(("pop rap hits".to_string(), true));
        } else if is_foreign {
            out.push(("top global hits".to_string(), true));
            out.push(("international pop hits".to_string(), true));
        } else {
            out.push(("top hits".to_string(), false));
            out.push(("русские хиты".to_string(), false));
        }
    }

    out
}

fn diversify_wave_list(mut tracks: Vec<TrackItem>, max_len: usize, preserve_order: bool) -> Vec<TrackItem> {
    if tracks.len() <= 2 {
        tracks.truncate(max_len);
        return tracks;
    }
    if !preserve_order {
        // Полноценный Fisher-Yates на xorshift64 (без смещённой формулы)
        let mut state: u64 = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| (d.as_nanos() as u64) ^ 0x9E37_79B9_7F4A_7C15)
            .unwrap_or(0xCAFE_BABE_1234_5678);
        if state == 0 {
            state = 0xDEAD_BEEF_CAFE_BABE;
        }
        for i in (1..tracks.len()).rev() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let j = (state as usize) % (i + 1);
            tracks.swap(i, j);
        }
    }

    let mut out: Vec<TrackItem> = Vec::with_capacity(tracks.len().min(max_len));
    let mut artist_counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut deferred: Vec<TrackItem> = Vec::new();
    let mut last_artist = String::new();

    for tr in tracks {
        let art = tr.artist.split(',').next().unwrap_or(&tr.artist).trim().to_lowercase();
        let cnt = artist_counts.get(&art).copied().unwrap_or(0);
        if cnt >= 2 || (!last_artist.is_empty() && art == last_artist) {
            deferred.push(tr);
            continue;
        }
        *artist_counts.entry(art.clone()).or_insert(0) += 1;
        last_artist = art;
        out.push(tr);
        if out.len() >= max_len {
            break;
        }
    }
    // Вставляем отложенные треки с проверкой `last_artist`, чтобы один артист не слипался в конце
    let mut remaining = std::collections::VecDeque::from(deferred);
    while out.len() < max_len && !remaining.is_empty() {
        let pick_idx = remaining
            .iter()
            .position(|t| {
                let a = t.artist.split(',').next().unwrap_or(&t.artist).trim().to_lowercase();
                a != last_artist
            })
            .unwrap_or(0);
        if let Some(tr) = remaining.remove(pick_idx) {
            last_artist = tr.artist.split(',').next().unwrap_or(&tr.artist).trim().to_lowercase();
            out.push(tr);
        }
    }
    out
}

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as AtomicOrdering};

static HIDE_AI_TRACKS: AtomicBool = AtomicBool::new(false);
static WAVE_ROTATION_COUNTER: AtomicUsize = AtomicUsize::new(0);

pub fn set_hide_ai_tracks(enabled: bool) {
    HIDE_AI_TRACKS.store(enabled, AtomicOrdering::Relaxed);
}

pub fn get_hide_ai_tracks() -> bool {
    HIDE_AI_TRACKS.load(AtomicOrdering::Relaxed)
}

fn contains_word_token(haystack_low: &str, token: &str) -> bool {
    let bytes = haystack_low.as_bytes();
    let tlen = token.len();
    if tlen == 0 || bytes.len() < tlen {
        return false;
    }
    let mut start = 0usize;
    while let Some(pos) = haystack_low[start..].find(token) {
        let abs = start + pos;
        let before_ok = haystack_low[..abs]
            .chars()
            .next_back()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        let after_ok = haystack_low[abs + tlen..]
            .chars()
            .next()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
        start = abs + token.chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    false
}

/// Проверяет, содержит ли текст (название, артист, альбом, теги, описание, лейбл)
/// явные признаки ИИ-генерации / Suno / Udio / нейрокаверов (с проверкой границ слов, без ложных срабатываний на «studio»/«audio»/«rain»).
pub fn is_ai_generated_text(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let low = text.to_lowercase();

    // 1. Точные фразы и хэштеги ИИ-генераторов и нейрокаверов
    const EXACT_PHRASES: &[&str] = &[
        "suno.ai",
        "suno.com",
        "sunoai",
        "suno ai",
        "suno v3",
        "suno v4",
        "suno v5",
        "udio.com",
        "udio ai",
        "riffusion",
        "boomy",
        "mubert",
        "soundraw",
        "aiva.ai",
        "musicgen",
        "audiocraft",
        "stable audio",
        "ace-step",
        "minimax music",
        "ai generated",
        "ai-generated",
        "generated by ai",
        "generated with ai",
        "made with ai",
        "made by ai",
        "created with ai",
        "created by ai",
        "ai music",
        "ai-music",
        "ai song",
        "ai-song",
        "ai cover",
        "ai-cover",
        "ai remix",
        "ai-remix",
        "ai version",
        "ai-version",
        "ai voice",
        "ai vocal",
        "ai vocals",
        "ai singer",
        "ai band",
        "ai artist",
        "ai track",
        "ai slop",
        "rvc cover",
        "rvc ai",
        "rvc voice",
        "(ai)",
        "[ai]",
        "(ai ",
        "[ai ",
        " ai)",
        " ai]",
        "#ai ",
        "#aimusic",
        "#aigenerated",
        "#aicover",
        "#aisong",
        "#suno",
        "#sunoai",
        "#udio",
        "нейрокавер",
        "нейро-кавер",
        "нейро кавер",
        "нейромузык",
        "нейропесн",
        "нейросеть",
        "нейросет",
        "нейротрек",
        "нейро-трек",
        "нейро трек",
        "нейроартист",
        "нейрохит",
        "нейрошансон",
        "нейрорэп",
        "нейророк",
        "нейропоп",
        "ии кавер",
        "ии-кавер",
        "ии версия",
        "ии-версия",
        "ии ремикс",
        "ии-ремикс",
        "ии музык",
        "ии-музык",
        "ии песн",
        "ии-песн",
        "ии трек",
        "ии-трек",
        "сделано ии",
        "создано ии",
        "сгенерировано ии",
        "сгенерировано нейросетью",
        "голос ии",
        "#нейросеть",
        "#нейрокавер",
        "#иимузыка",
    ];
    if EXACT_PHRASES.iter().any(|p| low.contains(p)) {
        return true;
    }

    // 2. Слова-генераторы со строгой проверкой границ (не срабатывает на "studio", "audio", "tsunomi" и т.п.)
    const WORD_TOKENS: &[&str] = &["suno", "udio", "суно", "удио", "#ai"];
    if WORD_TOKENS.iter().any(|tok| contains_word_token(&low, tok)) {
        return true;
    }

    // 3. Одиночный токен "ai" в конце строки или в сочетании с кавером/музыкой/версией
    if low.ends_with(" #ai") || low == "#ai" || low.ends_with(" (ai)") || low.ends_with(" [ai]") {
        return true;
    }

    false
}

/// База подтверждённых 100% ИИ-проектов и ИИ-ферм (строгое совпадение имени артиста).
pub fn is_known_ai_artist(artist_name: &str) -> bool {
    const KNOWN_AI_ARTISTS: &[&str] = &[
        "the velvet sundown",
        "the velvet sundown unplugged",
        "velvet meadow",
        "breaking rust",
        "xania monet",
        "aventhis",
        "sienna rose",
        "enlly blue",
        "suno",
        "suno ai",
        "udio",
        "udio ai",
        "ai music",
        "ai covers",
        "ai cover",
        "ai slop",
        "нейросеть",
        "нейрокавер",
        "нейромузыка",
        "нейрошансон",
        "нейрорэп",
        "нейророк",
        "нейропоп",
        "ии музыка",
        "ии кавер",
    ];
    for part in artist_name.split(&[',', '&', ';'][..]) {
        let low = part.trim().to_lowercase();
        if low.is_empty() {
            continue;
        }
        if KNOWN_AI_ARTISTS.iter().any(|k| *k == low) || is_ai_generated_text(&low) {
            return true;
        }
    }
    false
}

pub fn is_ai_track_item(t: &TrackItem) -> bool {
    is_known_ai_artist(&t.artist)
        || is_ai_generated_text(&t.title)
        || is_ai_generated_text(&t.album)
}

fn username_looks_like_ai_farm(name: &str) -> bool {
    let low = name.trim().to_lowercase();
    if low.is_empty() {
        return false;
    }
    if low.contains("aimusic")
        || low.contains("aigenerated")
        || low.contains("aicover")
        || low.contains("aisong")
        || low.contains("aislop")
    {
        return true;
    }
    if low.contains("suno") && !low.contains("tsuno") && !low.contains("kasuno") {
        return true;
    }
    // Проверяем "udio" в составных никах (UdioBeats, MyUdio), но не ловим "studio", "audio", "claudio", "gaudio"
    let mut search_from = 0usize;
    while let Some(pos) = low[search_from..].find("udio") {
        let abs = search_from + pos;
        let prefix = &low[..abs];
        let benign = prefix.ends_with("st")
            || prefix.ends_with('a')
            || prefix.ends_with("cl")
            || prefix.ends_with("ep");
        if !benign {
            return true;
        }
        search_from = abs + 4;
    }
    false
}

/// Проверяет сырой JSON трека SoundCloud (включая `tag_list`, `description`, `label_name`, `user.description` и `publisher_metadata.artist`!).
pub fn is_ai_sc_track_json(item: &Value) -> bool {
    let artist = item.pointer("/user/username").and_then(|v| v.as_str()).unwrap_or("");
    if is_known_ai_artist(artist) || username_looks_like_ai_farm(artist) {
        return true;
    }
    if let Some(permalink) = item.pointer("/user/permalink").and_then(|v| v.as_str()) {
        if username_looks_like_ai_farm(permalink) {
            return true;
        }
    }
    if let Some(pub_art) = item.pointer("/publisher_metadata/artist").and_then(|v| v.as_str()) {
        if is_known_ai_artist(pub_art) || username_looks_like_ai_farm(pub_art) {
            return true;
        }
    }
    for ptr in [
        "/title",
        "/tag_list",
        "/description",
        "/genre",
        "/label_name",
        "/publisher_metadata/publisher",
        "/publisher_metadata/artist",
        "/user/description",
    ] {
        if let Some(s) = item.pointer(ptr).and_then(|v| v.as_str()) {
            if is_ai_generated_text(s) {
                return true;
            }
        }
    }
    false
}

/// Проверяет сырой JSON трека Deezer/Spotify (название, версия, контрибьюторы, альбом, лейбл, флаг `ai_generated`).
pub fn is_ai_dz_track_json(item: &Value) -> bool {
    if item
        .get("ai_generated")
        .or_else(|| item.pointer("/album/ai_generated"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return true;
    }
    if let Some(art) = item.pointer("/artist/name").and_then(|v| v.as_str()) {
        if is_known_ai_artist(art) {
            return true;
        }
    }
    if let Some(contribs) = item.get("contributors").and_then(|v| v.as_array()) {
        for c in contribs {
            if let Some(n) = c.get("name").and_then(|v| v.as_str()) {
                if is_known_ai_artist(n) {
                    return true;
                }
            }
        }
    }
    for ptr in ["/title", "/title_version", "/album/title", "/album/label"] {
        if let Some(s) = item.pointer(ptr).and_then(|v| v.as_str()) {
            if is_ai_generated_text(s) {
                return true;
            }
        }
    }
    false
}

/// Проверяет сырой JSON трека Яндекс Музыки (название, версия, артисты, альбомы, лейблы альбомов, флаги).
pub fn is_ai_ym_track_json(item: &Value) -> bool {
    if item
        .get("aiGenerated")
        .or_else(|| item.get("isAi"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return true;
    }
    if let Some(artists) = item.get("artists").and_then(|v| v.as_array()) {
        for a in artists {
            if let Some(n) = a.get("name").and_then(|v| v.as_str()) {
                if is_known_ai_artist(n) {
                    return true;
                }
            }
        }
    }
    for ptr in ["/title", "/version"] {
        if let Some(s) = item.pointer(ptr).and_then(|v| v.as_str()) {
            if is_ai_generated_text(s) {
                return true;
            }
        }
    }
    if let Some(albums) = item.get("albums").and_then(|v| v.as_array()) {
        for alb in albums {
            for field in ["title", "version"] {
                if let Some(s) = alb.get(field).and_then(|v| v.as_str()) {
                    if is_ai_generated_text(s) {
                        return true;
                    }
                }
            }
            if let Some(labels) = alb.get("labels").and_then(|v| v.as_array()) {
                for lbl in labels {
                    let lname = lbl
                        .as_str()
                        .or_else(|| lbl.get("name").and_then(|v| v.as_str()))
                        .unwrap_or("");
                    if is_ai_generated_text(lname) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn parse_year_prefix(raw: &str) -> Option<u64> {
    let digits: String = raw.trim().chars().take(4).collect();
    if digits.len() == 4 && digits.chars().all(|c| c.is_ascii_digit()) {
        let y = digits.parse::<u64>().ok()?;
        if (1900..=2100).contains(&y) {
            return Some(y);
        }
    }
    None
}

/// Извлекает точный год релиза из ISO 3901 ISRC-кода (`CC-XXX-YY-NNNNN`, позиции 5..7 = YY).
/// В Deezer `/playlist/{id}/tracks` и `/search` поле `release_date` пустое, но `isrc` есть почти у каждого трека!
fn parse_isrc_year(isrc: &str) -> Option<u64> {
    let clean: String = isrc.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if clean.len() < 7 {
        return None;
    }
    let yy = clean[5..7].parse::<u64>().ok()?;
    let cur_yy = providers::current_utc_year() % 100;
    if yy <= cur_yy + 1 {
        Some(2000 + yy)
    } else {
        Some(1900 + yy)
    }
}

/// Отсекает перезаливы/миксы, в названии которых явно указан прошлый год (например «2019» или «2022»).
fn title_mentions_old_year(title: &str, min_year: u64) -> bool {
    let bytes = title.as_bytes();
    if bytes.len() < 4 {
        return false;
    }
    let mut i = 0usize;
    while i + 4 <= bytes.len() {
        if bytes[i..i + 4].iter().all(|b| b.is_ascii_digit()) {
            let before_digit = i > 0 && bytes[i - 1].is_ascii_digit();
            let after_digit = i + 4 < bytes.len() && bytes[i + 4].is_ascii_digit();
            if !before_digit && !after_digit {
                if let Ok(s) = std::str::from_utf8(&bytes[i..i + 4]) {
                    if let Ok(y) = s.parse::<u64>() {
                        if y >= 1980 && y < min_year {
                            return true;
                        }
                    }
                }
            }
            i += 4;
        } else {
            i += 1;
        }
    }
    false
}

fn extract_sc_track_year(item: &Value) -> Option<u64> {
    // Сначала проверяем официальную дату релиза и ISRC (чтобы перезаливы старых треков в 2026 не проходили как новинки)
    for ptr in ["/release_date", "/publisher_metadata/released"] {
        if let Some(s) = item.pointer(ptr).and_then(|v| v.as_str()) {
            if let Some(y) = parse_year_prefix(s) {
                return Some(y);
            }
        }
    }
    if let Some(isrc) = item.pointer("/publisher_metadata/isrc").and_then(|v| v.as_str()) {
        if let Some(y) = parse_isrc_year(isrc) {
            return Some(y);
        }
    }
    for ptr in ["/display_date", "/created_at"] {
        if let Some(s) = item.pointer(ptr).and_then(|v| v.as_str()) {
            if let Some(y) = parse_year_prefix(s) {
                return Some(y);
            }
        }
    }
    None
}

fn unix_secs_to_utc_year(secs: u64) -> Option<u64> {
    if secs < 31_536_000 {
        return None;
    }
    let z = (secs / 86_400) as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    if (1970..=2100).contains(&year) {
        Some(year as u64)
    } else {
        None
    }
}

fn extract_dz_track_year(item: &Value) -> Option<u64> {
    for ptr in ["/release_date", "/album/release_date"] {
        if let Some(s) = item.pointer(ptr).and_then(|v| v.as_str()) {
            if let Some(y) = parse_year_prefix(s) {
                return Some(y);
            }
        }
    }
    if let Some(isrc) = item.get("isrc").and_then(|v| v.as_str()) {
        if let Some(y) = parse_isrc_year(isrc) {
            return Some(y);
        }
    }
    if let Some(ts) = item.get("time_add").and_then(|v| v.as_u64()) {
        if let Some(y) = unix_secs_to_utc_year(ts) {
            return Some(y);
        }
    }
    None
}

fn extract_all_artist_keys(raw: &str) -> Vec<String> {
    let mut normalized = raw.to_lowercase().replace('ё', "е");
    for ch in ['(', ')', '[', ']'] {
        normalized = normalized.replace(ch, " ");
    }
    for sep in [
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " x ",
        " × ",
        "&",
        ";",
        "/",
    ] {
        normalized = normalized.replace(sep, ",");
    }
    normalized
        .split(',')
        .map(|s| {
            s.trim()
                .trim_start_matches("feat.")
                .trim_start_matches("ft.")
                .trim()
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn shuffle_ranked_tracks(ranked: &mut [(u64, TrackItem)], seed_salt: usize) {
    if ranked.len() <= 1 {
        return;
    }
    let mut state: u64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_nanos() as u64) ^ ((seed_salt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)))
        .unwrap_or(0xCAFE_BABE_1234_5678 ^ (seed_salt as u64));
    if state == 0 {
        state = 0xDEAD_BEEF_CAFE_BABE;
    }
    for i in (1..ranked.len()).rev() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let j = (state as usize) % (i + 1);
        ranked.swap(i, j);
    }
}

/// Проверяет, действительно ли плейлист преимущественно русскоязычный (>=75% кириллицы) по ВСЕМУ срезу,
/// чтобы не пропускать зарубежные треки из смешанных подборок вроде «Новинки 2026».
fn playlist_is_genuinely_russian(items: &[Value]) -> bool {
    let mut total = 0usize;
    let mut cyr = 0usize;
    for it in items.iter() {
        let title = it.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let artist = it
            .pointer("/artist/name")
            .or_else(|| it.pointer("/user/username"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if title.is_empty() && artist.is_empty() {
            continue;
        }
        total += 1;
        if text_has_cyrillic(title) || text_has_cyrillic(artist) {
            cyr += 1;
        }
    }
    total > 0 && (cyr * 100 / total) >= 75
}

/// Проверяет, содержит ли подборка/артист заметную долю русскоязычных треков (>=20% кириллицы
/// или известный русскоязычный артист на латинице), чтобы не пускать русские сиды в «Английский».
fn items_indicate_russian_artist(items: &[Value]) -> bool {
    let mut total = 0usize;
    let mut rus = 0usize;
    for it in items.iter().take(20) {
        let title = it.get("title").and_then(|v| v.as_str()).unwrap_or("");
        let artist = it
            .pointer("/artist/name")
            .or_else(|| it.pointer("/user/username"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if title.is_empty() && artist.is_empty() {
            continue;
        }
        total += 1;
        if text_has_cyrillic(title) || text_has_cyrillic(artist) || is_likely_russian_track(title, artist) {
            rus += 1;
        }
    }
    total > 0 && (rus * 100 / total) >= 20
}

/// Моя волна по SoundCloud:
/// - При выборе жанра / настроения / занятия / «Без слов» приоритет отдаётся целевым курируемым плейлистам SC (`/search/playlists`) и тематическому поиску (как станции ЯМ),
/// - При чистой волне или «Любимое» — персонализация по любимым артистам и `/tracks/{id}/related` (строго с учётом языка!),
/// - Поддержка всех фильтров: `Популярное` (ранжирование по прослушиваниям), `Незнакомое`, `Новинки`, `Русский`/`Английский`/`Без слов`.
pub fn wave_soundcloud(
    seed_artists: &[String],
    seed_sc_tracks: &[(String, String, String)],
    mood: Option<&str>,
    activity: Option<&str>,
    character: Option<&str>,
    genre: Option<&str>,
    language: Option<&str>,
    queue_track_id: Option<&str>,
    exclude_ids: &HashSet<String>,
) -> Result<Vec<TrackItem>, String> {
    let _ = get_soundcloud_client_id(None)?;
    let mut ranked: Vec<(u64, TrackItem)> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    let char_low = character.unwrap_or("").trim().to_lowercase();
    let prefer_unfamiliar = char_low.contains("незнак");
    let prefer_popular = char_low.contains("попул");
    let is_new_only = char_low.contains("новин");
    let lang_low = language.unwrap_or("").trim().to_lowercase();
    let is_rus = lang_low.contains("рус") || lang_low == "russian" || lang_low == "ru";
    let is_eng = lang_low.contains("англ") || lang_low == "english" || lang_low == "en";
    let is_foreign = lang_low.contains("иностр") || lang_low == "foreign";
    let is_non_rus = is_eng || is_foreign;
    let is_instrumental = lang_low.contains("без слов")
        || lang_low.contains("инструм")
        || lang_low == "instrumental";
    let is_acoustic = genre.unwrap_or("").trim().to_lowercase().contains("акуст");
    let has_targeted_style = genre.is_some() || mood.is_some() || activity.is_some() || is_instrumental;
    let active_style_count = usize::from(genre.is_some())
        + usize::from(mood.is_some())
        + usize::from(activity.is_some())
        + usize::from(is_instrumental);

    let cur_year = providers::current_utc_year();
    let hide_ai = get_hide_ai_tracks();
    let mut seed_artist_lowers: HashSet<String> = HashSet::new();
    for s in seed_artists {
        let low = s.trim().to_lowercase();
        if !low.is_empty() {
            seed_artist_lowers.insert(low);
        }
        for part in extract_all_artist_keys(s) {
            seed_artist_lowers.insert(part);
        }
    }

    let push_sc_item = |item: &Value,
                        trusted_lang: bool,
                        ignore_exclude: bool,
                        min_year_opt: Option<u64>,
                        list: &mut Vec<(u64, TrackItem)>,
                        seen: &mut HashSet<String>| {
        if hide_ai && is_ai_sc_track_json(item) {
            return;
        }
        if let Some(min_y) = min_year_opt {
            if extract_sc_track_year(item).map(|y| y < min_y).unwrap_or(true) {
                return;
            }
        }
        let Some((parsed, raw_title, uploader)) = parse_sc_sound_value(item, "SoundCloud") else {
            return;
        };
        if let Some(min_y) = min_year_opt {
            if title_mentions_old_year(&raw_title, min_y) || title_mentions_old_year(&parsed.title, min_y) {
                return;
            }
        }
        if hide_ai && (is_known_ai_artist(&parsed.artist) || is_ai_generated_text(&parsed.title)) {
            return;
        }
        if !parsed.sc_playable || parsed.duration_seconds < 55 || parsed.duration_seconds > 540 {
            return;
        }
        if is_instrumental && parsed.is_explicit {
            return;
        }
        if has_unwanted_wave_variant(&parsed.title, is_instrumental, is_acoustic)
            || sc_item_is_remix_by_tags(item)
        {
            return;
        }
        if is_eng
            && (sc_item_fails_english_metadata(item)
                || is_likely_russian_track("", &uploader)
                || text_has_cyrillic(&uploader))
        {
            return;
        }
        if is_foreign
            && (sc_item_fails_foreign_metadata(item)
                || is_likely_russian_track("", &uploader)
                || text_has_cyrillic(&uploader))
        {
            return;
        }
        if is_rus {
            let has_cyr = text_has_cyrillic(&parsed.title) || text_has_cyrillic(&parsed.artist);
            if !has_cyr && !is_likely_russian_track(&parsed.title, &parsed.artist) {
                if let Some(isrc) = item.pointer("/publisher_metadata/isrc").and_then(|v| v.as_str()) {
                    if isrc_is_clearly_non_cis_country(isrc) {
                        return;
                    }
                }
            }
        }
        let low_raw = raw_title.to_lowercase();
        let low_art = parsed.artist.to_lowercase();
        if raw_title.chars().count() > 88
            || raw_title.matches('|').count() >= 2
            || low_art == "hip hop rap"
            || low_art.contains("new punjabi")
            || low_raw.contains("музыка в машину")
            || low_raw.contains("mp3cut")
            || low_raw.contains("лучшие ремиксы")
            || low_raw.contains("подборка ")
            || low_raw.contains("сборник ")
            || low_raw.contains("deep house mix")
            || low_raw.contains("free download")
            || low_raw.contains("[free]")
            || low_raw.contains("freecoryright")
            || low_raw.contains("free copyright")
            || low_raw.contains("no copyright")
            || low_raw.contains("mini-mix")
            || low_raw.contains("mini mix")
            || low_raw.contains("snippet")
            || low_raw.contains("new leak")
            || low_raw.contains(".mp3")
            || low_raw.contains("official video")
            || low_raw.contains("official music video")
            || low_raw.contains("official song")
            || low_raw.contains("maxi single")
            || low_raw.contains("premiere:")
            || (!is_new_only && low_raw.contains("new single"))
            || low_raw.contains("punjabi")
            || low_raw.contains("punajbi")
            || low_raw.contains("style instrumental")
            || low_raw.contains("[bedroom pop")
            || low_raw.contains("indie pop alternative rock")
            || (!is_instrumental && (low_raw.contains("type beat") || low_raw.contains("free beat")))
        {
            return;
        }
        if !matches_wave_language_filter(&parsed.title, &parsed.artist, language, trusted_lang) {
            return;
        }
        if prefer_unfamiliar
            && extract_all_artist_keys(&parsed.artist)
                .iter()
                .any(|k| seed_artist_lowers.contains(k))
        {
            return;
        }
        let plays = item
            .get("playback_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        // Отсекаем ноунейм-шлак и домашние демки с крошечным числом прослушиваний
        let min_plays: u64 = if ignore_exclude {
            500
        } else if prefer_popular {
            25_000
        } else if is_new_only {
            1_200
        } else if prefer_unfamiliar {
            1_000
        } else {
            5_000
        };
        if plays < min_plays {
            return;
        }
        if let Some(tr) = build_sc_track_item(
            parsed.sc_id.as_deref(),
            parsed.sc_permalink_url.as_deref(),
            &parsed,
            parsed.duration_seconds,
            parsed.cover_url.clone(),
            "soundcloud",
        ) {
            if providers::is_wave_track_disliked(&tr.id, &tr.artist, &tr.title) {
                return;
            }
            if !ignore_exclude {
                if exclude_ids.contains(&tr.id)
                    || providers::is_wave_track_seen(&tr.id, &tr.artist, &tr.title)
                {
                    return;
                }
            } else if providers::is_wave_track_in_cooldown(&tr.id, &tr.artist, &tr.title) {
                return;
            }
            let canon = providers::canonical_wave_meta_key(&tr.artist, &tr.title);
            let dedup = if canon.is_empty() {
                format!(
                    "{}::{}",
                    normalize_match_str(&tr.artist),
                    normalize_match_str(&strip_brackets(&tr.title))
                )
            } else {
                canon
            };
            if seen.insert(dedup) {
                list.push((plays, tr));
            }
        }
    };

    let min_year_strict = if is_new_only { Some(cur_year) } else { None };
    let time_salt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as usize)
        .unwrap_or(0);
    let tick = (WAVE_ROTATION_COUNTER.fetch_add(1, AtomicOrdering::Relaxed) * 7 + 13) ^ (time_salt / 5);

    // 1. Персонализация по сидам — ТОЛЬКО для чистой волны (без жанра / настроения / занятия / «Без слов» / «Новинки» / «Незнакомое»)!
    let use_personal_seeds =
        genre.is_none() && !has_targeted_style && !is_instrumental && !is_new_only && !prefer_unfamiliar;
    let seed_cap = 14usize;

    if use_personal_seeds {
        let mut sc_seeds: Vec<String> = Vec::new();
        // Если задан строгий язык («Английский»/«Иностранный»/«Русский»), не берём queue_track_id вслепую —
        // берём только проверенные по языку SC-сиды из медиатеки!
        if !is_non_rus && !is_rus {
            if let Some(qid) = queue_track_id {
                let clean = qid
                    .trim()
                    .trim_start_matches("sc-")
                    .trim_start_matches("sc://track/")
                    .trim_start_matches("sc://");
                let clean = clean.split('|').next().unwrap_or(clean);
                if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_digit()) {
                    sc_seeds.push(clean.to_string());
                }
            }
        }
        for (sid, s_title, s_artist) in seed_sc_tracks {
            if sc_seeds.len() >= 2 {
                break;
            }
            if !matches_wave_language_filter(s_title, s_artist, language, false) {
                continue;
            }
            if !sc_seeds.contains(sid) {
                sc_seeds.push(sid.clone());
            }
        }
        for sid in sc_seeds.iter().take(2) {
            if ranked.len() >= seed_cap {
                break;
            }
            let rel_url = format!("https://api-v2.soundcloud.com/tracks/{}/related", sid);
            if let Some(val) = sc_api_get_json(&rel_url, &[("limit", "18")], 4) {
                if let Some(arr) = val.get("collection").and_then(|v| v.as_array()) {
                    for item in arr {
                        if ranked.len() >= seed_cap {
                            break;
                        }
                        push_sc_item(item, false, false, min_year_strict, &mut ranked, &mut seen_keys);
                    }
                }
            }
        }

        // Предварительно фильтруем seed_artists по языку ДО обрезки до 2
        let filtered_seed_artists: Vec<&String> = seed_artists
            .iter()
            .filter(|art| {
                let art_is_rus = is_likely_russian_track("", art);
                if is_non_rus && art_is_rus {
                    return false;
                }
                if is_rus && !art_is_rus {
                    return false;
                }
                true
            })
            .collect();

        if !filtered_seed_artists.is_empty() && ranked.len() < seed_cap {
            let start = tick % filtered_seed_artists.len();
            let chosen_arts: Vec<&str> = (0..filtered_seed_artists.len().min(2))
                .map(|off| filtered_seed_artists[(start + off) % filtered_seed_artists.len()].as_str())
                .collect();
            let art_results: Vec<(&str, Option<Value>)> = std::thread::scope(|s| {
                let handles: Vec<_> = chosen_arts
                    .iter()
                    .map(|&art| {
                        s.spawn(move || {
                            (
                                art,
                                sc_api_get_json(
                                    "https://api-v2.soundcloud.com/search/tracks",
                                    &[("q", art), ("limit", "10")],
                                    4,
                                ),
                            )
                        })
                    })
                    .collect();
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            for (art, val_opt) in art_results {
                if ranked.len() >= seed_cap {
                    break;
                }
                if let Some(val) = val_opt {
                    if let Some(arr) = val.get("collection").and_then(|v| v.as_array()) {
                        let is_art_rus = is_likely_russian_track("", art) || items_indicate_russian_artist(arr);
                        if is_rus && !is_art_rus {
                            continue;
                        }
                        if is_non_rus && is_art_rus {
                            continue;
                        }
                        for item in arr {
                            if ranked.len() >= seed_cap {
                                break;
                            }
                            push_sc_item(item, is_art_rus, false, min_year_strict, &mut ranked, &mut seen_keys);
                        }
                    }
                }
            }
        }
    }

    // 2. Целевые курируемые плейлисты SoundCloud (/search/playlists) — параллельно!
    let playlist_queries = build_wave_playlist_queries(mood, activity, character, genre, language);
    let max_pl_queries = if is_new_only || active_style_count >= 2 { 3 } else { 2 };
    let pl_slice: Vec<&(String, bool)> = playlist_queries.iter().take(max_pl_queries).collect();
    let pl_results: Vec<(&(String, bool), Option<Value>)> = std::thread::scope(|s| {
        let handles: Vec<_> = pl_slice
            .iter()
            .map(|&pq| {
                s.spawn(move || {
                    (
                        pq,
                        sc_api_get_json(
                            "https://api-v2.soundcloud.com/search/playlists",
                            &[("q", pq.0.as_str()), ("limit", "8")],
                            4,
                        ),
                    )
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    for ((_q, trusted_hint), val_opt) in pl_results {
        if ranked.len() >= 28 {
            break;
        }
        if let Some(val) = val_opt {
            if let Some(arr) = val.get("collection").and_then(|v| v.as_array()) {
                let mut good_pls: Vec<&Value> = arr
                    .iter()
                    .filter(|p| {
                        let count_ok = p.get("track_count").and_then(|x| x.as_u64()).unwrap_or(0) >= 10;
                        if !count_ok {
                            return false;
                        }
                        if is_instrumental {
                            let pl_title = p.get("title").and_then(|x| x.as_str()).unwrap_or("");
                            if !playlist_title_is_instrumental_valid(pl_title) {
                                return false;
                            }
                        }
                        true
                    })
                    .collect();
                // Берём самые популярные плейлисты (по лайкам), а не случайные подборки школьников
                good_pls.sort_by(|a, b| {
                    let la = a.get("likes_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    let lb = b.get("likes_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    lb.cmp(&la)
                });
                good_pls.truncate(6);
                if !good_pls.is_empty() {
                    let pls_to_scan = if is_new_only { good_pls.len().min(2) } else { 1 };
                    for pl_off in 0..pls_to_scan {
                        if ranked.len() >= 28 {
                            break;
                        }
                        let pl = good_pls[(tick + pl_off) % good_pls.len()];
                        if let Some(tracks_arr) = pl.get("tracks").and_then(|v| v.as_array()) {
                            let pl_rus_ok = !is_rus || playlist_is_genuinely_russian(tracks_arr);
                            let full_tracks: Vec<&Value> = tracks_arr
                                .iter()
                                .filter(|t| t.get("title").and_then(|v| v.as_str()).is_some())
                                .collect();
                            for item in full_tracks {
                                push_sc_item(
                                    item,
                                    *trusted_hint && pl_rus_ok,
                                    false,
                                    min_year_strict,
                                    &mut ranked,
                                    &mut seen_keys,
                                );
                            }
                            // Если в плейлисте часть треков только по ID — догружаем пачкой до 20 шт.
                            if ranked.len() < 18 {
                                let stub_ids: Vec<String> = tracks_arr
                                    .iter()
                                    .filter(|t| t.get("title").is_none())
                                    .filter_map(|t| t.get("id").and_then(|v| v.as_u64()).map(|n| n.to_string()))
                                    .take(20)
                                    .collect();
                                if !stub_ids.is_empty() {
                                    let ids_str = stub_ids.join(",");
                                    if let Some(tval) = sc_api_get_json(
                                        "https://api-v2.soundcloud.com/tracks",
                                        &[("ids", ids_str.as_str())],
                                        7,
                                    ) {
                                        if let Some(tarr) = tval.as_array() {
                                            let batch_rus_ok = !is_rus || playlist_is_genuinely_russian(tarr);
                                            for item in tarr {
                                                push_sc_item(
                                                    item,
                                                    *trusted_hint && batch_rus_ok,
                                                    false,
                                                    min_year_strict,
                                                    &mut ranked,
                                                    &mut seen_keys,
                                                );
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
    }

    // 3. Тематический поиск треков по фильтрам (для «Новинки» используем официальный фильтр SC v2 `filter.created_at`)
    let mut track_search_queries: Vec<(String, bool)> = playlist_queries.iter().take(3).cloned().collect();
    if is_new_only {
        if is_rus {
            track_search_queries.push(("премьера".to_string(), true));
            track_search_queries.push(("русский рэп".to_string(), true));
            track_search_queries.push(("русский поп".to_string(), true));
        } else {
            track_search_queries.push(("new single".to_string(), !is_rus));
            track_search_queries.push(("hip hop".to_string(), false));
            track_search_queries.push(("indie pop".to_string(), false));
        }
    }
    for (idx, (q, trusted_hint)) in track_search_queries.iter().enumerate() {
        if ranked.len() >= 30 {
            break;
        }
        let offset_str = (((tick + idx * 3) % 5) * 20).to_string();
        let val_opt = if is_new_only {
            let window = if idx < 3 { "last_month" } else { "last_year" };
            sc_api_get_json(
                "https://api-v2.soundcloud.com/search/tracks",
                &[
                    ("q", q.as_str()),
                    ("filter.created_at", window),
                    ("limit", "30"),
                    ("offset", offset_str.as_str()),
                ],
                5,
            )
        } else {
            sc_api_get_json(
                "https://api-v2.soundcloud.com/search/tracks",
                &[
                    ("q", q.as_str()),
                    ("limit", "20"),
                    ("offset", offset_str.as_str()),
                ],
                5,
            )
        };
        if let Some(val) = val_opt {
            if let Some(arr) = val.get("collection").and_then(|v| v.as_array()) {
                let batch_rus_ok = !is_rus || playlist_is_genuinely_russian(arr);
                for item in arr {
                    push_sc_item(
                        item,
                        *trusted_hint && batch_rus_ok,
                        false,
                        min_year_strict,
                        &mut ranked,
                        &mut seen_keys,
                    );
                }
            }
        }
    }

    // 4. Гарантированный добор, если редкая комбинация фильтров (или Go+ сниппеты на SC) дала < 8 треков
    if ranked.len() < 8 {
        let mut fallback_queries: Vec<String> = Vec::new();
        if has_targeted_style {
            // При выбранном жанре / настроении / занятии / «Без слов» добираем строго по активным целевым запросам,
            // НИКОГДА не сваливаясь в общие «top hits» / «русские хиты»!
            if is_instrumental && is_new_only {
                fallback_queries.push(format!("instrumental beats {}", cur_year));
            }
            for (q, _) in playlist_queries.iter().take(4) {
                if !fallback_queries.iter().any(|x| x.eq_ignore_ascii_case(q)) {
                    fallback_queries.push(q.clone());
                }
            }
            if is_instrumental {
                for extra in ["lofi instrumental ambient beats", "chillhop study beats"] {
                    if !fallback_queries.iter().any(|x| x.eq_ignore_ascii_case(extra)) {
                        fallback_queries.push(extra.to_string());
                    }
                }
            }
        } else if is_rus {
            fallback_queries.extend(["русские хиты".to_string(), "русский поп".to_string()]);
        } else if is_eng {
            fallback_queries.extend([
                "hip hop rap".to_string(),
                "indie pop rock".to_string(),
                "r&b chill vibes".to_string(),
                "alternative rock".to_string(),
                "pop hits".to_string(),
            ]);
        } else if is_foreign {
            fallback_queries.extend([
                "top global hits".to_string(),
                "indie pop rock".to_string(),
                "electronic dance hits".to_string(),
            ]);
        } else {
            fallback_queries.extend([
                "hip hop electronic indie hits".to_string(),
                "top rap pop".to_string(),
            ]);
        }
        let prev_year = cur_year.saturating_sub(1);
        let allow_relax_seen = has_targeted_style || ranked.len() < 6;
        for fb_q in &fallback_queries {
            if ranked.len() >= 14 {
                break;
            }
            let val_opt = if is_new_only {
                sc_api_get_json(
                    "https://api-v2.soundcloud.com/search/tracks",
                    &[
                        ("q", fb_q.as_str()),
                        ("filter.created_at", "last_year"),
                        ("limit", "35"),
                    ],
                    5,
                )
            } else {
                sc_api_get_json(
                    "https://api-v2.soundcloud.com/search/tracks",
                    &[("q", fb_q.as_str()), ("limit", "30")],
                    5,
                )
            };
            if let Some(val) = val_opt {
                if let Some(arr) = val.get("collection").and_then(|v| v.as_array()) {
                    let relaxed_year = if is_new_only { Some(prev_year) } else { None };
                    for item in arr {
                        push_sc_item(
                            item,
                            if is_instrumental {
                                false
                            } else {
                                !is_rus || playlist_is_genuinely_russian(arr)
                            },
                            allow_relax_seen,
                            relaxed_year,
                            &mut ranked,
                            &mut seen_keys,
                        );
                    }
                }
            }
        }
    }

    if ranked.is_empty() {
        return Err("SoundCloud не вернул подходящих треков для волны".to_string());
    }
    // Для «Незнакомое» перемешиваем/стратифицируем, чтобы не отсекать андеграунд сортировкой по максимуму прослушиваний!
    if prefer_unfamiliar {
        shuffle_ranked_tracks(&mut ranked, tick);
    } else {
        ranked.sort_by(|a, b| b.0.cmp(&a.0));
    }
    ranked.truncate(36);
    let collected: Vec<TrackItem> = ranked.into_iter().map(|(_, tr)| tr).collect();
    Ok(diversify_wave_list(collected, 22, prefer_popular))
}

/// Моя волна по глобальному каталогу (режим «Spotify»):
/// 1) При выборе жанра / настроения / занятия / «Без слов» — строгий приоритет целевым плейлистам и официальным жанровым чартам Deezer (как в ЯМ!),
/// 2) При чистой волне или «Любимое» — персональное радио по любимым и похожим артистам,
/// 3) Поддержка всех 5 категорий фильтров: `Популярное` (ранжирование по `rank`), `Незнакомое`, `Новинки`, `Русский`/`Английский`/`Без слов`.
pub fn wave_spotify(
    seed_artists: &[String],
    mood: Option<&str>,
    activity: Option<&str>,
    character: Option<&str>,
    genre: Option<&str>,
    language: Option<&str>,
    exclude_ids: &HashSet<String>,
) -> Result<Vec<TrackItem>, String> {
    let client_arc = providers::shared_http_client();
    let client = client_arc.as_ref();
    let mut ranked: Vec<(u64, TrackItem)> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    let char_low = character.unwrap_or("").trim().to_lowercase();
    let prefer_familiar = char_low.contains("любим");
    let prefer_unfamiliar = char_low.contains("незнак");
    let prefer_popular = char_low.contains("попул");
    let is_new_only = char_low.contains("новин");
    let cur_year = providers::current_utc_year();
    let lang_low = language.unwrap_or("").trim().to_lowercase();
    let is_rus = lang_low.contains("рус") || lang_low == "russian" || lang_low == "ru";
    let is_eng = lang_low.contains("англ") || lang_low == "english" || lang_low == "en";
    let is_foreign = lang_low.contains("иностр") || lang_low == "foreign";
    let is_non_rus = is_eng || is_foreign;
    let is_instrumental = lang_low.contains("без слов")
        || lang_low.contains("инструм")
        || lang_low == "instrumental";
    let is_acoustic = genre.unwrap_or("").trim().to_lowercase().contains("акуст");
    let has_targeted_style = genre.is_some() || mood.is_some() || activity.is_some() || is_instrumental;
    let active_style_count = usize::from(genre.is_some())
        + usize::from(mood.is_some())
        + usize::from(activity.is_some())
        + usize::from(is_instrumental);

    let hide_ai = get_hide_ai_tracks();
    let mut seed_artist_lowers: HashSet<String> = HashSet::new();
    for s in seed_artists {
        let low = s.trim().to_lowercase();
        if !low.is_empty() {
            seed_artist_lowers.insert(low);
        }
        for part in extract_all_artist_keys(s) {
            seed_artist_lowers.insert(part);
        }
    }

    let push_dz = |item: &Value,
                   trusted_lang: bool,
                   ignore_exclude: bool,
                   min_year_opt: Option<u64>,
                   require_known_fresh: bool,
                   list: &mut Vec<(u64, TrackItem)>,
                   seen: &mut HashSet<String>| {
        if item.get("readable").and_then(|x| x.as_bool()) == Some(false) {
            return;
        }
        if is_eng {
            if let Some(isrc) = item.get("isrc").and_then(|x| x.as_str()) {
                if isrc_is_non_english_country(isrc) {
                    return;
                }
            }
        } else if is_foreign {
            if let Some(isrc) = item.get("isrc").and_then(|x| x.as_str()) {
                if isrc_is_cis_country(isrc) {
                    return;
                }
            }
        }
        if hide_ai && is_ai_dz_track_json(item) {
            return;
        }
        if let Some(min_y) = min_year_opt {
            match extract_dz_track_year(item) {
                Some(y) if y < min_y => return,
                None if require_known_fresh => return,
                _ => {}
            }
        }
        let Some(tr) = parse_deezer_track_value(item, None) else {
            return;
        };
        if tr.duration_seconds < 45 || tr.duration_seconds > 540 {
            return;
        }
        // В режиме «Без слов» отсекаем explicit-треки (инструментальный лоу-фай не бывает Explicit — это вокальный рэп/R&B)
        if is_instrumental && tr.is_explicit {
            return;
        }
        if is_rus {
            let has_cyr = text_has_cyrillic(&tr.title) || text_has_cyrillic(&tr.artist);
            if !has_cyr && !is_likely_russian_track(&tr.title, &tr.artist) {
                if let Some(isrc) = item.get("isrc").and_then(|x| x.as_str()) {
                    if isrc_is_clearly_non_cis_country(isrc) {
                        return;
                    }
                }
            }
        }
        if has_unwanted_wave_variant(&tr.title, is_instrumental, is_acoustic) {
            return;
        }
        if let Some(min_y) = min_year_opt {
            if title_mentions_old_year(&tr.title, min_y) {
                return;
            }
        }
        if hide_ai && is_ai_track_item(&tr) {
            return;
        }
        if providers::is_wave_track_disliked(&tr.id, &tr.artist, &tr.title) {
            return;
        }
        if !ignore_exclude {
            if exclude_ids.contains(&tr.id)
                || providers::is_wave_track_seen(&tr.id, &tr.artist, &tr.title)
            {
                return;
            }
        } else if providers::is_wave_track_in_cooldown(&tr.id, &tr.artist, &tr.title) {
            return;
        }
        if !matches_wave_language_filter(&tr.title, &tr.artist, language, trusted_lang) {
            return;
        }
        if prefer_unfamiliar
            && extract_all_artist_keys(&tr.artist)
                .iter()
                .any(|k| seed_artist_lowers.contains(k))
        {
            return;
        }
        let rank = item.get("rank").and_then(|x| x.as_u64()).unwrap_or(0);
        // Отсекаем ноунейм-шлак с низким рейтингом (кроме «Незнакомое» и «Новинки»);
        // при «Популярное» НЕ пропускаем треки с rank == 0!
        let min_rank: u64 = if ignore_exclude || is_new_only || prefer_unfamiliar {
            0
        } else if prefer_popular {
            if is_rus || is_instrumental || is_acoustic {
                60_000
            } else {
                120_000
            }
        } else {
            45_000
        };
        if prefer_popular {
            if rank < min_rank {
                return;
            }
        } else if rank > 0 && rank < min_rank {
            return;
        }
        let canon = providers::canonical_wave_meta_key(&tr.artist, &tr.title);
        let dedup = if canon.is_empty() {
            format!(
                "{}::{}",
                normalize_match_str(&tr.artist),
                normalize_match_str(&strip_brackets(&tr.title))
            )
        } else {
            canon
        };
        if seen.insert(dedup) {
            list.push((rank, tr));
        }
    };

    let min_year_strict = if is_new_only { Some(cur_year) } else { None };
    let time_salt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as usize)
        .unwrap_or(0);
    let tick = (WAVE_ROTATION_COUNTER.fetch_add(1, AtomicOrdering::Relaxed) * 7 + 17) ^ (time_salt / 5);

    // 1. Персональное радио по сидам — ТОЛЬКО для чистой волны (без жанра/настроения/занятия/«Без слов»/«Новинки»/«Незнакомое»)!
    let filtered_seed_artists: Vec<&String> = seed_artists
        .iter()
        .filter(|art| {
            let art_is_rus = is_likely_russian_track("", art);
            if is_non_rus && art_is_rus {
                return false;
            }
            if is_rus && !art_is_rus {
                return false;
            }
            true
        })
        .collect();
    let use_personal_seeds = !filtered_seed_artists.is_empty()
        && genre.is_none()
        && !has_targeted_style
        && !is_instrumental
        && !is_new_only
        && !prefer_unfamiliar;
    let seed_cap = 14usize;

    if use_personal_seeds {
        let seeds_to_use = if prefer_familiar { 3 } else { 2 };
        let start = tick % filtered_seed_artists.len();
        for offset in 0..filtered_seed_artists.len().min(seeds_to_use) {
            if ranked.len() >= seed_cap {
                break;
            }
            let chosen_seed = filtered_seed_artists[(start + offset) % filtered_seed_artists.len()];
            let Ok(resp) = client
                .get("https://api.deezer.com/search/artist")
                .query(&[("q", chosen_seed.as_str()), ("limit", "5")])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(6))
                .send()
            else {
                continue;
            };
            let Some(val) = resp.json::<Value>().ok().and_then(deezer_json_ok) else {
                continue;
            };
            let Some(arr) = val.get("data").and_then(|x| x.as_array()) else {
                continue;
            };
            // Не берём случайного `arr.first()` при несовпадении имени артиста
            let best_art = arr
                .iter()
                .filter(|a| {
                    a.get("name")
                        .and_then(|x| x.as_str())
                        .map(|n| artist_match_score(chosen_seed, n) >= 0.80)
                        .unwrap_or(false)
                })
                .max_by_key(|a| a.get("nb_fan").and_then(|x| x.as_u64()).unwrap_or(0));
            let Some(aid) = best_art.and_then(|a| a.get("id").and_then(|x| x.as_u64())) else {
                continue;
            };

            let mut seed_top_items: Vec<Value> = Vec::new();
            let top_url = format!("https://api.deezer.com/artist/{}/top", aid);
            if let Ok(t_resp) = client
                .get(&top_url)
                .query(&[("limit", "25")])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(6))
                .send()
            {
                if let Some(t_val) = t_resp.json::<Value>().ok().and_then(deezer_json_ok) {
                    if let Some(t_arr) = t_val.get("data").and_then(|x| x.as_array()) {
                        seed_top_items = t_arr.clone();
                    }
                }
            }
            let artist_is_rus = is_likely_russian_track("", chosen_seed)
                || items_indicate_russian_artist(&seed_top_items);

            if is_rus && !artist_is_rus {
                continue;
            }
            if is_non_rus && artist_is_rus {
                continue;
            }

            if !prefer_unfamiliar && !seed_top_items.is_empty() {
                let take_n = if prefer_familiar { 4 } else { 2 };
                let t_start = tick % seed_top_items.len();
                let mut added_from_seed = 0usize;
                for off in 0..seed_top_items.len() {
                    if ranked.len() >= seed_cap || added_from_seed >= take_n {
                        break;
                    }
                    let before = ranked.len();
                    let item = &seed_top_items[(t_start + off) % seed_top_items.len()];
                    push_dz(item, artist_is_rus, false, min_year_strict, false, &mut ranked, &mut seen_keys);
                    if ranked.len() > before {
                        added_from_seed += 1;
                    }
                }
            }

            let rel_url = format!("https://api.deezer.com/artist/{}/related", aid);
            if let Ok(r_resp) = client
                .get(&rel_url)
                .query(&[("limit", "15")])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(6))
                .send()
            {
                if let Some(r_val) = r_resp.json::<Value>().ok().and_then(deezer_json_ok) {
                    if let Some(r_arr) = r_val.get("data").and_then(|x| x.as_array()) {
                        let rel_start = if r_arr.is_empty() { 0 } else { tick % r_arr.len() };
                        for r_off in 0..r_arr.len().min(4) {
                            if ranked.len() >= seed_cap {
                                break;
                            }
                            let sa = &r_arr[(rel_start + r_off) % r_arr.len()];
                            let rel_name = sa.get("name").and_then(|x| x.as_str()).unwrap_or("");
                            if is_non_rus && is_likely_russian_track("", rel_name) {
                                continue;
                            }
                            let Some(sid) = sa.get("id").and_then(|x| x.as_u64()) else {
                                continue;
                            };
                            let rel_top_url = format!("https://api.deezer.com/artist/{}/top", sid);
                            if let Ok(rt_resp) = client
                                .get(&rel_top_url)
                                .query(&[("limit", "15")])
                                .header("User-Agent", BROWSER_UA)
                                .timeout(Duration::from_secs(6))
                                .send()
                            {
                                if let Some(rt_val) = rt_resp.json::<Value>().ok().and_then(deezer_json_ok) {
                                    if let Some(rt_arr) = rt_val.get("data").and_then(|x| x.as_array()) {
                                        let rel_is_rus = is_likely_russian_track("", rel_name)
                                            || items_indicate_russian_artist(rt_arr);
                                        if is_non_rus && rel_is_rus {
                                            continue;
                                        }
                                        if is_rus && !rel_is_rus {
                                            continue;
                                        }
                                        if !rt_arr.is_empty() {
                                            let rt_start = (tick + r_off * 3) % rt_arr.len();
                                            let mut added_rel = 0usize;
                                            for k in 0..rt_arr.len() {
                                                if ranked.len() >= seed_cap || added_rel >= 2 {
                                                    break;
                                                }
                                                let before = ranked.len();
                                                let item = &rt_arr[(rt_start + k) % rt_arr.len()];
                                                push_dz(item, rel_is_rus, false, min_year_strict, false, &mut ranked, &mut seen_keys);
                                                if ranked.len() > before {
                                                    added_rel += 1;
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
        }
    }

    // 2. Официальный жанровый чарт Deezer (`/chart/{genre_id}/tracks`), только когда выбран чистый жанр без mood/activity и не «Незнакомое»
    if !is_rus
        && !is_instrumental
        && !is_new_only
        && !prefer_unfamiliar
        && mood.is_none()
        && activity.is_none()
    {
        if let Some(gid) = deezer_genre_id_for_wave(genre) {
            let chart_g_url = format!("https://api.deezer.com/chart/{}/tracks", gid);
            if let Ok(resp) = client
                .get(&chart_g_url)
                .query(&[("limit", "25")])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(6))
                .send()
            {
                if let Some(val) = resp.json::<Value>().ok().and_then(deezer_json_ok) {
                    if let Some(arr) = val.get("data").and_then(|x| x.as_array()) {
                        for item in arr {
                            push_dz(item, false, false, min_year_strict, false, &mut ranked, &mut seen_keys);
                        }
                    }
                }
            }
        }
    }

    // 3. Курируемые плейлисты по комбинации фильтров — параллельно по запросам (ускорение в 3-4 раза!)
    let playlist_queries = build_wave_playlist_queries(mood, activity, character, genre, language);
    let max_pl_queries = if is_new_only || active_style_count >= 2 { 3 } else { 2 };
    let pl_track_limit = if is_new_only { "60" } else { "32" };
    let pl_search_batches: Vec<(bool, Vec<Value>)> = std::thread::scope(|s| {
        let handles: Vec<_> = playlist_queries
            .iter()
            .take(max_pl_queries)
            .map(|(pq, trusted_hint)| {
                let trusted = *trusted_hint;
                let pq_str = pq.as_str();
                s.spawn(move || -> (bool, Vec<Value>) {
                    let Ok(resp) = client
                        .get("https://api.deezer.com/search/playlist")
                        .query(&[("q", pq_str), ("limit", "8")])
                        .header("User-Agent", BROWSER_UA)
                        .timeout(Duration::from_secs(4))
                        .send()
                    else {
                        return (trusted, Vec::new());
                    };
                    let Some(val) = resp.json::<Value>().ok().and_then(deezer_json_ok) else {
                        return (trusted, Vec::new());
                    };
                    let Some(arr) = val.get("data").and_then(|x| x.as_array()) else {
                        return (trusted, Vec::new());
                    };
                    let good_playlists: Vec<(u64, usize)> = arr
                        .iter()
                        .filter_map(|p| {
                            let nb = p.get("nb_tracks").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                            let id = p.get("id").and_then(|x| x.as_u64())?;
                            if nb < 12 {
                                return None;
                            }
                            if is_instrumental {
                                let pl_title = p.get("title").and_then(|x| x.as_str()).unwrap_or("");
                                if !playlist_title_is_instrumental_valid(pl_title) {
                                    return None;
                                }
                            }
                            Some((id, nb))
                        })
                        .collect();
                    if good_playlists.is_empty() {
                        return (trusted, Vec::new());
                    }
                    let mut items = Vec::new();
                    let pls_to_scan = good_playlists.len().min(2);
                    for pl_off in 0..pls_to_scan {
                        let (chosen_pid, nb_tracks) = good_playlists[(tick + pl_off) % good_playlists.len()];
                        let max_start = nb_tracks.saturating_sub(32);
                        // Для «Новинки» всегда начинаем с index = 0 (самые свежие релизы в начале плейлиста)
                        let depth_idx = if is_new_only || max_start == 0 {
                            0
                        } else {
                            (tick.wrapping_mul(17) + pl_off * 11) % max_start
                        };
                        let depth_str = depth_idx.to_string();
                        let tr_url = format!("https://api.deezer.com/playlist/{}/tracks", chosen_pid);
                        if let Ok(tr_resp) = client
                            .get(&tr_url)
                            .query(&[("limit", pl_track_limit), ("index", depth_str.as_str())])
                            .header("User-Agent", BROWSER_UA)
                            .timeout(Duration::from_secs(4))
                            .send()
                        {
                            if let Some(tr_val) = tr_resp.json::<Value>().ok().and_then(deezer_json_ok) {
                                if let Some(tr_arr) = tr_val.get("data").and_then(|x| x.as_array()) {
                                    items.extend(tr_arr.iter().cloned());
                                }
                            }
                        }
                    }
                    (trusted, items)
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    for (trusted_hint, tr_arr) in pl_search_batches {
        if ranked.len() >= 30 {
            break;
        }
        let pl_rus_ok = !is_rus || playlist_is_genuinely_russian(&tr_arr);
        for item in &tr_arr {
            push_dz(
                item,
                trusted_hint && pl_rus_ok,
                false,
                min_year_strict,
                is_new_only,
                &mut ranked,
                &mut seen_keys,
            );
        }
    }

    // 4. Гарантированный резерв (если редкая комбинация фильтров дала < 8 треков)
    if ranked.len() < 8 {
        let relaxed_year = if is_new_only {
            Some(cur_year.saturating_sub(1))
        } else {
            None
        };
        if has_targeted_style {
            // При выбранном жанре / настроении / занятии / «Без слов» строим добор ИЗ активных `playlist_queries`
            // через прямой `/search?q=...` с `allow_relax_seen = true` (min_rank = 0) — НИКОГДА не сваливаемся в «top hits»!
            let mut fb_queries: Vec<(String, bool)> = Vec::new();
            if is_instrumental && is_new_only {
                fb_queries.push((format!("instrumental beats {}", cur_year), false));
            }
            for (q, tr) in playlist_queries.iter().take(3) {
                if !fb_queries.iter().any(|(x, _)| x.eq_ignore_ascii_case(q)) {
                    fb_queries.push((q.clone(), if is_instrumental { false } else { *tr }));
                }
            }
            if is_instrumental {
                let extra = if is_new_only {
                    format!("lofi instrumental {}", cur_year)
                } else {
                    "lofi instrumental beats".to_string()
                };
                if !fb_queries.iter().any(|(x, _)| x.eq_ignore_ascii_case(&extra)) {
                    fb_queries.push((extra, false));
                }
            }
            for (q_idx, (fb_q, fb_trusted)) in fb_queries.iter().enumerate() {
                if ranked.len() >= 18 {
                    break;
                }
                let idx_str = if is_new_only {
                    "0".to_string()
                } else {
                    (((tick + q_idx * 3) % 4) * 20).to_string()
                };
                if let Ok(resp) = client
                    .get("https://api.deezer.com/search")
                    .query(&[("q", fb_q.as_str()), ("limit", "35"), ("index", idx_str.as_str())])
                    .header("User-Agent", BROWSER_UA)
                    .timeout(Duration::from_secs(5))
                    .send()
                {
                    if let Some(val) = resp.json::<Value>().ok().and_then(deezer_json_ok) {
                        if let Some(arr) = val.get("data").and_then(|x| x.as_array()) {
                            let pl_rus_ok = !is_rus || playlist_is_genuinely_russian(arr);
                            for item in arr {
                                push_dz(
                                    item,
                                    *fb_trusted && pl_rus_ok,
                                    true, // allow_relax_seen = true -> min_rank = 0 и проверка cooldown вместо permanent seen
                                    relaxed_year,
                                    false,
                                    &mut ranked,
                                    &mut seen_keys,
                                );
                            }
                        }
                    }
                }
            }
        } else {
            let fallback_q = if is_new_only {
                if is_rus {
                    format!("русские новинки {}", cur_year)
                } else {
                    format!("new releases {}", cur_year)
                }
            } else if is_rus {
                "русские хиты".to_string()
            } else if is_eng {
                "top english hits".to_string()
            } else if is_foreign {
                "top global hits".to_string()
            } else {
                "top hits".to_string()
            };
            let allow_relax_seen = ranked.len() < 6;
            if let Ok(resp) = client
                .get("https://api.deezer.com/search/playlist")
                .query(&[("q", fallback_q.as_str()), ("limit", "10")])
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(5))
                .send()
            {
                if let Some(val) = resp.json::<Value>().ok().and_then(deezer_json_ok) {
                    if let Some(pl_arr) = val.get("data").and_then(|x| x.as_array()) {
                        let pl_start = if pl_arr.is_empty() { 0 } else { tick % pl_arr.len() };
                        for off in 0..pl_arr.len().min(3) {
                            if ranked.len() >= 18 {
                                break;
                            }
                            let pl = &pl_arr[(pl_start + off) % pl_arr.len()];
                            let Some(pid) = pl.get("id").and_then(|x| x.as_u64()) else {
                                continue;
                            };
                            let tr_url = format!("https://api.deezer.com/playlist/{}/tracks", pid);
                            if let Ok(tr_resp) = client
                                .get(&tr_url)
                                .query(&[("limit", "50")])
                                .header("User-Agent", BROWSER_UA)
                                .timeout(Duration::from_secs(5))
                                .send()
                            {
                                if let Some(tr_val) = tr_resp.json::<Value>().ok().and_then(deezer_json_ok) {
                                    if let Some(tr_arr) = tr_val.get("data").and_then(|x| x.as_array()) {
                                        let pl_rus_ok = !is_rus || playlist_is_genuinely_russian(tr_arr);
                                        for item in tr_arr {
                                            push_dz(
                                                item,
                                                pl_rus_ok,
                                                allow_relax_seen,
                                                relaxed_year,
                                                false,
                                                &mut ranked,
                                                &mut seen_keys,
                                            );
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

    if ranked.is_empty() {
        return Err("Spotify-каталог не вернул подходящих треков для волны".to_string());
    }
    // Для «Незнакомое» перемешиваем, чтобы не выкидывать андеграунд сортировкой по максимальному rank!
    if prefer_unfamiliar {
        shuffle_ranked_tracks(&mut ranked, tick);
    } else {
        ranked.sort_by(|a, b| b.0.cmp(&a.0));
    }
    ranked.truncate(36);
    let collected: Vec<TrackItem> = ranked.into_iter().map(|(_, tr)| tr).collect();
    Ok(diversify_wave_list(collected, 22, prefer_popular))
}

fn phonetic_artist_norm(s: &str) -> String {
    let base = normalize_match_str(s);
    translit_cyrillic_to_latin(&base)
        .replace("ks", "x")
        .replace("ph", "f")
        .replace('c', "k")
        .replace('w', "v")
}

fn artist_wave_match_score(expected: &str, candidate: &str) -> f32 {
    let mut best = artist_match_score(expected, candidate);
    let exp_p = phonetic_artist_norm(expected);
    let cand_p = phonetic_artist_norm(candidate);
    if exp_p.is_empty() || cand_p.is_empty() {
        return best;
    }
    if exp_p == cand_p {
        return best.max(0.95);
    }
    let min_len = exp_p.chars().count().min(cand_p.chars().count());
    let max_len = exp_p.chars().count().max(cand_p.chars().count()).max(1);
    if min_len >= 4 && (cand_p.contains(&exp_p) || exp_p.contains(&cand_p)) {
        let ratio = (min_len as f32) / (max_len as f32);
        best = best.max(0.88 * ratio);
    }
    let tok = token_match_score(&exp_p, &cand_p) * 0.94;
    best.max(tok)
}

fn weave_artist_wave(
    mut own_tracks: Vec<TrackItem>,
    other_tracks: Vec<TrackItem>,
    max_len: usize,
    tick: usize,
) -> Vec<TrackItem> {
    if own_tracks.len() > 1 {
        let rot = tick % own_tracks.len();
        own_tracks.rotate_left(rot);
    }
    let own_cap = own_tracks.len().min(6);
    let mut own_iter = own_tracks.into_iter().take(own_cap);
    let diversified_others = diversify_wave_list(other_tracks, max_len, false);
    let mut other_iter = diversified_others.into_iter();

    let mut out: Vec<TrackItem> = Vec::with_capacity(max_len);
    // Открываем волну треком самого артиста, затем равномерно вплетаем его каждые 4–5 треков
    if let Some(first_own) = own_iter.next() {
        out.push(first_own);
    }
    let mut others_since_own = 0usize;
    while out.len() < max_len {
        if others_since_own >= 3 {
            if let Some(own) = own_iter.next() {
                out.push(own);
                others_since_own = 0;
                continue;
            }
        }
        if let Some(other) = other_iter.next() {
            out.push(other);
            others_since_own += 1;
        } else if let Some(own) = own_iter.next() {
            out.push(own);
        } else {
            break;
        }
    }
    out
}

/// Выделенная волна по конкретному исполнителю (Spotify/Deezer):
/// 1) Резолвим артиста через `/search/artist` (с поддержкой транслита «Скриптонит»/«Макс Корж»),
/// 2) Берём официальное радио `/artist/{id}/radio?limit=40`, `/artist/{id}/top?limit=15` (4–6 треков самого артиста)
///    и до 8 похожих артистов через `/artist/{id}/related?limit=12` -> `/artist/{rel_id}/top?limit=8`,
/// 3) `min_rank = 0`, уважаем `relax_seen`, НИКОГДА не сваливаемся в «top hits» / «русские хиты»!
pub fn wave_spotify_artist(
    artist_name: &str,
    exclude_ids: &HashSet<String>,
    relax_seen: bool,
) -> Result<Vec<TrackItem>, String> {
    let artist_trimmed = artist_name.trim();
    if artist_trimmed.is_empty() {
        return Err("Не указан исполнитель для волны".to_string());
    }
    let client_arc = providers::shared_http_client();
    let client = client_arc.as_ref();
    let hide_ai = get_hide_ai_tracks();
    let time_salt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as usize)
        .unwrap_or(0);
    let tick = (WAVE_ROTATION_COUNTER.fetch_add(1, AtomicOrdering::Relaxed) * 7 + 23) ^ (time_salt / 5);

    // 1. Поиск артиста на Deezer (пробуем исходное имя и при необходимости транслит)
    let mut search_queries: Vec<String> = vec![artist_trimmed.to_string()];
    if text_has_cyrillic(artist_trimmed) {
        let tr = translit_cyrillic_to_latin(&artist_trimmed.to_lowercase());
        if !tr.is_empty() && !search_queries.iter().any(|x| x.eq_ignore_ascii_case(&tr)) {
            search_queries.push(tr);
        }
    }

    let mut resolved_artist: Option<(u64, String)> = None;
    for q in &search_queries {
        let Ok(resp) = client
            .get("https://api.deezer.com/search/artist")
            .query(&[("q", q.as_str()), ("limit", "10")])
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(6))
            .send()
        else {
            continue;
        };
        let Some(val) = resp.json::<Value>().ok().and_then(deezer_json_ok) else {
            continue;
        };
        let Some(arr) = val.get("data").and_then(|x| x.as_array()) else {
            continue;
        };
        let best = arr
            .iter()
            .filter_map(|a| {
                let id = a.get("id").and_then(|x| x.as_u64())?;
                let name = a.get("name").and_then(|x| x.as_str())?;
                let score = artist_wave_match_score(artist_trimmed, name);
                if score >= 0.72 {
                    let fans = a.get("nb_fan").and_then(|x| x.as_u64()).unwrap_or(0);
                    Some((id, name.to_string(), score, fans))
                } else {
                    None
                }
            })
            .max_by(|a, b| {
                a.2.partial_cmp(&b.2)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.3.cmp(&b.3))
            });
        if let Some((id, name, _, _)) = best {
            resolved_artist = Some((id, name));
            break;
        }
    }

    let mut own_tracks: Vec<TrackItem> = Vec::new();
    let mut other_tracks: Vec<TrackItem> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    let push_artist_dz = |item: &Value,
                          is_target_artist_hint: bool,
                          own_list: &mut Vec<TrackItem>,
                          other_list: &mut Vec<TrackItem>,
                          seen: &mut HashSet<String>| {
        if item.get("readable").and_then(|x| x.as_bool()) == Some(false) {
            return;
        }
        if hide_ai && is_ai_dz_track_json(item) {
            return;
        }
        let Some(tr) = parse_deezer_track_value(item, None) else {
            return;
        };
        if tr.duration_seconds < 45 || tr.duration_seconds > 540 {
            return;
        }
        if has_unwanted_wave_variant(&tr.title, true, true) {
            return;
        }
        if hide_ai && is_ai_track_item(&tr) {
            return;
        }
        if providers::is_wave_track_disliked(&tr.id, &tr.artist, &tr.title) {
            return;
        }
        if exclude_ids.contains(&tr.id) {
            return;
        }
        if relax_seen {
            if providers::is_wave_track_in_cooldown(&tr.id, &tr.artist, &tr.title) {
                return;
            }
        } else if providers::is_wave_track_seen(&tr.id, &tr.artist, &tr.title) {
            return;
        }
        let canon = providers::canonical_wave_meta_key(&tr.artist, &tr.title);
        let dedup = if canon.is_empty() {
            format!(
                "{}::{}",
                normalize_match_str(&tr.artist),
                normalize_match_str(&strip_brackets(&tr.title))
            )
        } else {
            canon
        };
        if !seen.insert(dedup) {
            return;
        }
        let is_own = is_target_artist_hint || artist_wave_match_score(artist_trimmed, &tr.artist) >= 0.72;
        if is_own {
            own_list.push(tr);
        } else {
            other_list.push(tr);
        }
    };

    if let Some((aid, _resolved_name)) = resolved_artist {
        // Параллельно забираем официальное радио, топ артиста и список похожих артистов!
        let (radio_items, top_items, related_ids) = std::thread::scope(|s| {
            let h_radio = s.spawn(|| {
                let url = format!("https://api.deezer.com/artist/{}/radio", aid);
                client
                    .get(&url)
                    .query(&[("limit", "40")])
                    .header("User-Agent", BROWSER_UA)
                    .timeout(Duration::from_secs(6))
                    .send()
                    .ok()
                    .and_then(|r| r.json::<Value>().ok())
                    .and_then(deezer_json_ok)
                    .and_then(|v| v.get("data").and_then(|x| x.as_array()).cloned())
                    .unwrap_or_default()
            });
            let h_top = s.spawn(|| {
                let url = format!("https://api.deezer.com/artist/{}/top", aid);
                client
                    .get(&url)
                    .query(&[("limit", "15")])
                    .header("User-Agent", BROWSER_UA)
                    .timeout(Duration::from_secs(6))
                    .send()
                    .ok()
                    .and_then(|r| r.json::<Value>().ok())
                    .and_then(deezer_json_ok)
                    .and_then(|v| v.get("data").and_then(|x| x.as_array()).cloned())
                    .unwrap_or_default()
            });
            let h_rel = s.spawn(|| {
                let url = format!("https://api.deezer.com/artist/{}/related", aid);
                client
                    .get(&url)
                    .query(&[("limit", "12")])
                    .header("User-Agent", BROWSER_UA)
                    .timeout(Duration::from_secs(6))
                    .send()
                    .ok()
                    .and_then(|r| r.json::<Value>().ok())
                    .and_then(deezer_json_ok)
                    .and_then(|v| v.get("data").and_then(|x| x.as_array()).cloned())
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|a| a.get("id").and_then(|x| x.as_u64()))
                    .collect::<Vec<u64>>()
            });
            (
                h_radio.join().unwrap_or_default(),
                h_top.join().unwrap_or_default(),
                h_rel.join().unwrap_or_default(),
            )
        });

        // 1) Топ самого артиста (берём 4–6 треков с ротацией)
        if !top_items.is_empty() {
            let t_start = tick % top_items.len();
            let mut added_own = 0usize;
            for off in 0..top_items.len() {
                if added_own >= 6 {
                    break;
                }
                let before = own_tracks.len();
                let item = &top_items[(t_start + off) % top_items.len()];
                push_artist_dz(item, true, &mut own_tracks, &mut other_tracks, &mut seen_keys);
                if own_tracks.len() > before {
                    added_own += 1;
                }
            }
        }

        // 2) Официальное радио артиста (`/artist/{id}/radio?limit=40`)
        for item in &radio_items {
            push_artist_dz(item, false, &mut own_tracks, &mut other_tracks, &mut seen_keys);
        }

        // 3) До 8 похожих артистов (по 2–3 трека с каждого через `/artist/{rel_id}/top?limit=8`)
        if !related_ids.is_empty() {
            let rel_start = tick % related_ids.len();
            let chosen_rels: Vec<u64> = (0..related_ids.len().min(8))
                .map(|off| related_ids[(rel_start + off) % related_ids.len()])
                .collect();
            let rel_batches: Vec<Vec<Value>> = std::thread::scope(|s| {
                let handles: Vec<_> = chosen_rels
                    .iter()
                    .map(|&rid| {
                        s.spawn(move || {
                            let url = format!("https://api.deezer.com/artist/{}/top", rid);
                            client
                                .get(&url)
                                .query(&[("limit", "8")])
                                .header("User-Agent", BROWSER_UA)
                                .timeout(Duration::from_secs(5))
                                .send()
                                .ok()
                                .and_then(|r| r.json::<Value>().ok())
                                .and_then(deezer_json_ok)
                                .and_then(|v| v.get("data").and_then(|x| x.as_array()).cloned())
                                .unwrap_or_default()
                        })
                    })
                    .collect();
                handles.into_iter().filter_map(|h| h.join().ok()).collect()
            });
            for (r_idx, batch) in rel_batches.into_iter().enumerate() {
                if batch.is_empty() {
                    continue;
                }
                let b_start = (tick + r_idx * 3) % batch.len();
                let mut added_rel = 0usize;
                for off in 0..batch.len() {
                    if added_rel >= 3 {
                        break;
                    }
                    let before = other_tracks.len() + own_tracks.len();
                    let item = &batch[(b_start + off) % batch.len()];
                    push_artist_dz(item, false, &mut own_tracks, &mut other_tracks, &mut seen_keys);
                    if other_tracks.len() + own_tracks.len() > before {
                        added_rel += 1;
                    }
                }
            }
        }
    } else {
        // Редкий случай, когда `/search/artist` не нашёл точный профиль — ищем треки именно этого артиста (НИКОГДА не «top hits»!)
        let q_exact = format!("artist:\"{}\"", artist_trimmed);
        if let Ok(resp) = client
            .get("https://api.deezer.com/search")
            .query(&[("q", q_exact.as_str()), ("limit", "25")])
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(6))
            .send()
        {
            if let Some(val) = resp.json::<Value>().ok().and_then(deezer_json_ok) {
                if let Some(arr) = val.get("data").and_then(|x| x.as_array()) {
                    for item in arr {
                        let cand_art = item.pointer("/artist/name").and_then(|v| v.as_str()).unwrap_or("");
                        if artist_wave_match_score(artist_trimmed, cand_art) >= 0.72 {
                            push_artist_dz(item, true, &mut own_tracks, &mut other_tracks, &mut seen_keys);
                        }
                    }
                }
            }
        }
    }

    if own_tracks.is_empty() && other_tracks.is_empty() {
        return Err(format!(
            "Spotify-каталог не нашёл треков для волны по артисту «{}»",
            artist_trimmed
        ));
    }

    Ok(weave_artist_wave(own_tracks, other_tracks, 24, tick))
}

/// Выделенная волна по конкретному исполнителю (SoundCloud):
/// 1) Ищем треки артиста (`min_plays = 300`), берём его лучшие треки и до 3 playable track IDs (+ `queue_track_id` если это SC),
/// 2) Разворачиваем похожие треки через `/tracks/{id}/related?limit=20`,
/// 3) Уважаем `relax_seen` (cooldown vs permanent seen), НИКОГДА не сваливаемся в «top hits» / «русские хиты»!
pub fn wave_soundcloud_artist(
    artist_name: &str,
    queue_track_id: Option<&str>,
    exclude_ids: &HashSet<String>,
    relax_seen: bool,
) -> Result<Vec<TrackItem>, String> {
    let artist_trimmed = artist_name.trim();
    if artist_trimmed.is_empty() {
        return Err("Не указан исполнитель для волны SoundCloud".to_string());
    }
    let _ = get_soundcloud_client_id(None)?;
    let hide_ai = get_hide_ai_tracks();
    let time_salt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as usize)
        .unwrap_or(0);
    let tick = (WAVE_ROTATION_COUNTER.fetch_add(1, AtomicOrdering::Relaxed) * 7 + 29) ^ (time_salt / 5);

    let mut own_tracks: Vec<(u64, TrackItem)> = Vec::new();
    let mut other_tracks: Vec<(u64, TrackItem)> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let mut seed_track_ids: Vec<String> = Vec::new();

    if let Some(qid) = queue_track_id {
        let clean = qid
            .trim()
            .trim_start_matches("sc-")
            .trim_start_matches("sc://track/")
            .trim_start_matches("sc://");
        let clean = clean.split('|').next().unwrap_or(clean);
        if !clean.is_empty() && clean.chars().all(|c| c.is_ascii_digit()) {
            seed_track_ids.push(clean.to_string());
        }
    }

    let push_sc_artist_item = |item: &Value,
                               is_own_hint: bool,
                               own_list: &mut Vec<(u64, TrackItem)>,
                               other_list: &mut Vec<(u64, TrackItem)>,
                               seen: &mut HashSet<String>| {
        if hide_ai && is_ai_sc_track_json(item) {
            return;
        }
        let Some((parsed, raw_title, _uploader)) = parse_sc_sound_value(item, "SoundCloud") else {
            return;
        };
        if hide_ai && (is_known_ai_artist(&parsed.artist) || is_ai_generated_text(&parsed.title)) {
            return;
        }
        if !parsed.sc_playable || parsed.duration_seconds < 55 || parsed.duration_seconds > 540 {
            return;
        }
        if has_unwanted_wave_variant(&parsed.title, true, true) || sc_item_is_remix_by_tags(item) {
            return;
        }
        let low_raw = raw_title.to_lowercase();
        if raw_title.chars().count() > 88
            || raw_title.matches('|').count() >= 2
            || low_raw.contains("mp3cut")
            || low_raw.contains("подборка ")
            || low_raw.contains("сборник ")
            || low_raw.contains("free download")
            || low_raw.contains("mini-mix")
            || low_raw.contains("mini mix")
            || low_raw.contains("snippet")
            || low_raw.contains(".mp3")
            || low_raw.contains("type beat")
            || low_raw.contains("free beat")
        {
            return;
        }
        let plays = item
            .get("playback_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if plays < 300 {
            return;
        }
        let Some(tr) = build_sc_track_item(
            parsed.sc_id.as_deref(),
            parsed.sc_permalink_url.as_deref(),
            &parsed,
            parsed.duration_seconds,
            parsed.cover_url.clone(),
            "soundcloud",
        ) else {
            return;
        };
        if providers::is_wave_track_disliked(&tr.id, &tr.artist, &tr.title) {
            return;
        }
        if exclude_ids.contains(&tr.id) {
            return;
        }
        if relax_seen {
            if providers::is_wave_track_in_cooldown(&tr.id, &tr.artist, &tr.title) {
                return;
            }
        } else if providers::is_wave_track_seen(&tr.id, &tr.artist, &tr.title) {
            return;
        }
        let canon = providers::canonical_wave_meta_key(&tr.artist, &tr.title);
        let dedup = if canon.is_empty() {
            format!(
                "{}::{}",
                normalize_match_str(&tr.artist),
                normalize_match_str(&strip_brackets(&tr.title))
            )
        } else {
            canon
        };
        if !seen.insert(dedup) {
            return;
        }
        let is_own = is_own_hint || artist_wave_match_score(artist_trimmed, &tr.artist) >= 0.72;
        if is_own {
            own_list.push((plays, tr));
        } else {
            other_list.push((plays, tr));
        }
    };

    // 1. Поиск треков артиста на SoundCloud
    let mut candidate_seeds: Vec<(u64, String)> = Vec::new();
    if let Some(val) = sc_api_get_json(
        "https://api-v2.soundcloud.com/search/tracks",
        &[("q", artist_trimmed), ("limit", "25")],
        6,
    ) {
        if let Some(arr) = val.get("collection").and_then(|v| v.as_array()) {
            for item in arr {
                let Some((parsed, raw_title, uploader)) = parse_sc_sound_value(item, "SoundCloud") else {
                    continue;
                };
                let matches_artist = artist_wave_match_score(artist_trimmed, &parsed.artist) >= 0.72
                    || artist_wave_match_score(artist_trimmed, &uploader) >= 0.72
                    || text_contains_artist_whole_words(artist_trimmed, &raw_title) >= 0.85;
                if !matches_artist {
                    continue;
                }
                if parsed.sc_playable
                    && parsed.duration_seconds >= 55
                    && parsed.duration_seconds <= 540
                    && !has_unwanted_wave_variant(&parsed.title, true, true)
                    && !sc_item_is_remix_by_tags(item)
                {
                    let plays = item.get("playback_count").and_then(|v| v.as_u64()).unwrap_or(0);
                    if plays >= 300 {
                        if let Some(sc_id) = parsed.sc_id.as_ref() {
                            candidate_seeds.push((plays, sc_id.clone()));
                        }
                    }
                }
                push_sc_artist_item(item, true, &mut own_tracks, &mut other_tracks, &mut seen_keys);
            }
        }
    }

    // Берём до 3 самых прослушиваемых playable track IDs артиста (+ queue_track_id, если задан)
    candidate_seeds.sort_by(|a, b| b.0.cmp(&a.0));
    let mut artist_seeds_added = 0usize;
    for (_, sid) in candidate_seeds {
        if artist_seeds_added >= 3 {
            break;
        }
        if !seed_track_ids.contains(&sid) {
            seed_track_ids.push(sid);
            artist_seeds_added += 1;
        }
    }

    // 2. Разворачиваем `/tracks/{id}/related?limit=20` параллельно по всем найденным seed IDs!
    if !seed_track_ids.is_empty() {
        let rel_batches: Vec<Option<Value>> = std::thread::scope(|s| {
            let handles: Vec<_> = seed_track_ids
                .iter()
                .take(4)
                .map(|sid| {
                    let url = format!("https://api-v2.soundcloud.com/tracks/{}/related", sid);
                    s.spawn(move || sc_api_get_json(&url, &[("limit", "20")], 5))
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for val_opt in rel_batches {
            if let Some(val) = val_opt {
                if let Some(arr) = val.get("collection").and_then(|v| v.as_array()) {
                    for item in arr {
                        push_sc_artist_item(item, false, &mut own_tracks, &mut other_tracks, &mut seen_keys);
                    }
                }
            }
        }
    }

    if own_tracks.is_empty() && other_tracks.is_empty() {
        return Err(format!(
            "SoundCloud не нашёл треков для волны по артисту «{}»",
            artist_trimmed
        ));
    }

    own_tracks.sort_by(|a, b| b.0.cmp(&a.0));
    other_tracks.sort_by(|a, b| b.0.cmp(&a.0));
    other_tracks.truncate(32);

    let own_vec: Vec<TrackItem> = own_tracks.into_iter().map(|(_, t)| t).collect();
    let other_vec: Vec<TrackItem> = other_tracks.into_iter().map(|(_, t)| t).collect();
    Ok(weave_artist_wave(own_vec, other_vec, 22, tick))
}

/// Вплетает избранные треки пользователя в поток «Моей волны» по алгоритму Яндекс Музыки:
/// - Обычная волна: ~25% (1 любимый трек каждые 4 трека — на позициях 3, 7, 11, 15, 19)
/// - При выбранном жанре / настроении / занятии (если не «Любимое»): максимум 2 трека (не перебивают фильтр!)
/// - Фильтр «Любимое»: ~50% (каждый 2-й трек из избранного)
/// - Фильтры «Незнакомое» / «Новинки» / «Без слов»: 0% (не подмешиваем избранное)
/// Все подмешанные треки проходят проверку языка (включая отсев русских на латинице), Анти-ИИ, дизлайков и повторов.
pub fn blend_favorites_into_wave(
    wave: Vec<TrackItem>,
    favorites: Vec<TrackItem>,
    mood: Option<&str>,
    activity: Option<&str>,
    character: Option<&str>,
    genre: Option<&str>,
    language: Option<&str>,
    exclude_ids: &HashSet<String>,
) -> Vec<TrackItem> {
    if wave.is_empty() || favorites.is_empty() {
        return wave;
    }
    let char_low = character.unwrap_or("").trim().to_lowercase();
    let lang_low = language.unwrap_or("").trim().to_lowercase();
    let prefer_familiar = char_low.contains("любим");
    let has_targeted_style = genre.is_some() || mood.is_some() || activity.is_some();
    let is_eng = lang_low.contains("англ") || lang_low == "english" || lang_low == "en";
    let is_foreign = lang_low.contains("иностр") || lang_low == "foreign";
    // При активном жанре/настроении/занятии (или «Незнакомое»/«Новинки»/«Без слов»/иностранный без «Любимое»)
    // НЕ вплетаем неразмеченные избранные из SQLite, чтобы они не загрязняли целевую волну!
    let skip_favorites = char_low.contains("незнак")
        || char_low.contains("новин")
        || lang_low.contains("без слов")
        || lang_low.contains("инструм")
        || lang_low == "instrumental"
        || has_targeted_style
        || ((is_eng || is_foreign) && !prefer_familiar);
    if skip_favorites {
        return wave;
    }

    let hide_ai = get_hide_ai_tracks();
    let mut wave_keys: HashSet<String> = HashSet::new();
    for t in &wave {
        wave_keys.insert(t.id.clone());
        let k = providers::canonical_wave_meta_key(&t.artist, &t.title);
        if !k.is_empty() {
            wave_keys.insert(k);
        }
    }

    let mut usable_favs: Vec<TrackItem> = Vec::new();
    let mut fav_seen_keys: HashSet<String> = HashSet::new();
    for tr in favorites {
        if hide_ai && is_ai_track_item(&tr) {
            continue;
        }
        if providers::is_wave_track_disliked(&tr.id, &tr.artist, &tr.title) {
            continue;
        }
        if exclude_ids.contains(&tr.id)
            || providers::is_wave_track_seen(&tr.id, &tr.artist, &tr.title)
        {
            continue;
        }
        if !matches_wave_language_filter(&tr.title, &tr.artist, language, false) {
            continue;
        }
        let canon = providers::canonical_wave_meta_key(&tr.artist, &tr.title);
        if wave_keys.contains(&tr.id) || (!canon.is_empty() && wave_keys.contains(&canon)) {
            continue;
        }
        let dedup = if canon.is_empty() { tr.id.clone() } else { canon };
        if fav_seen_keys.insert(dedup) {
            usable_favs.push(tr);
        }
    }

    if usable_favs.is_empty() {
        return wave;
    }

    let (stride, max_favs) = if prefer_familiar {
        (2usize, 10usize)
    } else {
        (4usize, 5usize)
    };
    let target_len = wave.len().max(26);
    let mut fav_iter = usable_favs.into_iter().take(max_favs);
    let mut out: Vec<TrackItem> = Vec::with_capacity(wave.len() + max_favs);

    for (idx, tr) in wave.into_iter().enumerate() {
        out.push(tr);
        if (idx + 1) % stride == stride - 1 {
            if let Some(fav) = fav_iter.next() {
                out.push(fav);
            }
        }
    }

    // НЕ вызываем повторно diversify_wave_list и НЕ обрезаем ниже wave.len().max(26),
    // чтобы не отсекать вплетённые треки из общего режима "all"!
    out.truncate(target_len);
    out
}

#[cfg(test)]
mod wave_importer_tests {
    use super::*;
    use serde_json::json;

    fn make_track(id: &str, artist: &str, title: &str) -> TrackItem {
        TrackItem {
            id: id.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: "Test Album".to_string(),
            duration_seconds: 180,
            source_type: "deezer".to_string(),
            audio_url: format!("dz://track/{}", id),
            cover_url: None,
            is_favorite: false,
            favorited_at: None,
            artist_id: None,
            origin_source: Some("spotify".to_string()),
            is_explicit: false,
        }
    }

    #[test]
    fn test_deezer_genre_id_for_wave_all_genres() {
        assert_eq!(deezer_genre_id_for_wave(Some("R'n'B")), Some(165));
        assert_eq!(deezer_genre_id_for_wave(Some("rnb")), Some(165));
        assert_eq!(deezer_genre_id_for_wave(Some("РнБ")), Some(165));
        assert_eq!(deezer_genre_id_for_wave(Some("Соул")), Some(165));
        assert_eq!(deezer_genre_id_for_wave(Some("Джаз")), Some(129));
        assert_eq!(deezer_genre_id_for_wave(Some("Jazz")), Some(129));
        assert_eq!(deezer_genre_id_for_wave(Some("Бибоп")), Some(129));
        assert_eq!(deezer_genre_id_for_wave(Some("Bebop")), Some(129));
        assert_eq!(deezer_genre_id_for_wave(Some("Поп")), Some(132));
        assert_eq!(deezer_genre_id_for_wave(Some("Pop")), Some(132));
        assert_eq!(deezer_genre_id_for_wave(Some("Акустика")), Some(466));
        assert_eq!(deezer_genre_id_for_wave(Some("Acoustic")), Some(466));
        assert_eq!(deezer_genre_id_for_wave(Some("Фолк")), Some(466));
        assert_eq!(deezer_genre_id_for_wave(Some("Фонк")), Some(116));
        assert_eq!(deezer_genre_id_for_wave(Some("Phonk")), Some(116));
        assert_eq!(deezer_genre_id_for_wave(Some("Биг-бит")), Some(106));
        assert_eq!(deezer_genre_id_for_wave(Some("Big-beat")), Some(106));
        assert_eq!(deezer_genre_id_for_wave(Some("Битпоп")), Some(106));
        assert_eq!(deezer_genre_id_for_wave(Some("Bitpop")), Some(106));
        assert_eq!(deezer_genre_id_for_wave(Some("Синтвейв")), Some(106));
        assert_eq!(deezer_genre_id_for_wave(Some("Ночной вайб")), Some(106));
        assert_eq!(deezer_genre_id_for_wave(Some("Synthwave")), Some(106));
        assert_eq!(deezer_genre_id_for_wave(Some("Метал")), Some(464));
        assert_eq!(deezer_genre_id_for_wave(Some("Metal")), Some(464));
        assert_eq!(deezer_genre_id_for_wave(Some("Классика")), Some(98));
        assert_eq!(deezer_genre_id_for_wave(Some("Classical")), Some(98));
        assert_eq!(deezer_genre_id_for_wave(Some("Рок")), Some(152));
        assert_eq!(deezer_genre_id_for_wave(Some("Хип-хоп")), Some(116));
        assert_eq!(deezer_genre_id_for_wave(Some("Электроника")), Some(106));
        assert_eq!(deezer_genre_id_for_wave(Some("Инди")), Some(85));
        assert_eq!(deezer_genre_id_for_wave(Some("Лоу-фай")), None);
        assert_eq!(deezer_genre_id_for_wave(None), None);
    }

    #[test]
    fn test_build_wave_playlist_queries_all_genres_and_catchall() {
        let genres = [
            "R'n'B",
            "Джаз",
            "Поп",
            "Фонк",
            "Биг-бит",
            "Бибоп",
            "Битпоп",
            "Синтвейв",
            "Ночной вайб",
            "Метал",
            "Классика",
            "Шансон",
            "Рок",
            "Хип-хоп",
            "Электроника",
            "Инди",
            "Лоу-фай",
            "Акустика",
            "Босса-нова", // catch-all unknown genre
        ];
        for g in genres {
            let q_default = build_wave_playlist_queries(None, None, None, Some(g), None);
            assert!(!q_default.is_empty(), "empty queries for genre {}", g);
            assert!(
                !q_default.iter().any(|(q, _)| q.eq_ignore_ascii_case("top hits")),
                "genre {} fell through to 'top hits': {:?}",
                g,
                q_default
            );

            let q_rus = build_wave_playlist_queries(None, None, None, Some(g), Some("Русский"));
            assert!(!q_rus.is_empty(), "empty ru queries for genre {}", g);
            assert!(
                !q_rus.iter().any(|(q, _)| q.eq_ignore_ascii_case("русские хиты")),
                "ru genre {} fell through to generic hits: {:?}",
                g,
                q_rus
            );

            let q_inst = build_wave_playlist_queries(None, None, None, Some(g), Some("Без слов"));
            assert!(
                q_inst.len() >= 2,
                "instrumental genre {} missing dedicated query: {:?}",
                g,
                q_inst
            );
            assert!(
                !q_inst[0].0.eq_ignore_ascii_case("lofi instrumental beats")
                    || g == "Лоу-фай",
                "instrumental genre {} fell through to generic lofi: {:?}",
                g,
                q_inst
            );
        }
    }

    #[test]
    fn test_focus_russian_no_english_leak_and_road_no_contradiction() {
        let q_focus_ru = build_wave_playlist_queries(None, Some("Для фокуса"), None, None, Some("Русский"));
        assert!(!q_focus_ru.is_empty());
        for (q, _) in &q_focus_ru {
            assert!(
                !q.to_lowercase().contains("deep focus") && !q.to_lowercase().contains("lofi"),
                "Russian focus leaked English lofi query: {:?}",
                q_focus_ru
            );
        }

        let q_road_ru = build_wave_playlist_queries(None, Some("В дорогу"), None, None, Some("Русский"));
        assert!(!q_road_ru.is_empty());
        for (q, _) in &q_road_ru {
            assert!(
                !q.to_lowercase().contains("музыка в машину"),
                "Russian road query contains SC-rejected 'музыка в машину': {:?}",
                q_road_ru
            );
        }

        let q_energetic_ru = build_wave_playlist_queries(Some("Бодрое"), None, None, None, Some("Русский"));
        for (q, _) in &q_energetic_ru {
            assert!(
                !q.to_lowercase().contains("рэп"),
                "Russian energetic has rap bias: {:?}",
                q_energetic_ru
            );
        }

        let q_sad_ru = build_wave_playlist_queries(Some("Грустное"), None, None, None, Some("Русский"));
        for (q, _) in &q_sad_ru {
            assert!(
                !q.to_lowercase().contains("рэп"),
                "Russian sad has rap bias: {:?}",
                q_sad_ru
            );
        }

        let q_unfam = build_wave_playlist_queries(None, None, Some("Незнакомое"), None, None);
        assert!(
            q_unfam.iter().any(|(q, _)| q.contains("underground") || q.contains("hidden gems")),
            "Unfamiliar missing discovery queries: {:?}",
            q_unfam
        );
    }

    #[test]
    fn test_combined_queries_concise() {
        let q = build_wave_playlist_queries(
            Some("Грустное"),
            Some("В дорогу"),
            None,
            Some("Рок"),
            Some("Английский"),
        );
        assert!(!q.is_empty());
        assert!(
            q[0].0.split_whitespace().count() <= 3,
            "combined query too long: '{}'",
            q[0].0
        );
    }

    #[test]
    fn test_language_filters_russian_english_foreign_instrumental() {
        // Русский
        assert!(matches_wave_language_filter("Привет", "Макс Корж", Some("Русский"), false));
        assert!(matches_wave_language_filter("Hoodtrapstar", "ICEGERGERT", Some("Русский"), false));
        assert!(!matches_wave_language_filter("Blinding Lights", "The Weeknd", Some("Русский"), false));

        // Английский (строгий)
        assert!(matches_wave_language_filter("Blinding Lights", "The Weeknd", Some("Английский"), false));
        assert!(!matches_wave_language_filter("Привет", "Макс Корж", Some("Английский"), false));
        assert!(!matches_wave_language_filter("Hoodtrapstar", "ICEGERGERT", Some("Английский"), false));
        assert!(!matches_wave_language_filter("Dernière danse", "Indila", Some("Английский"), false));
        assert!(!matches_wave_language_filter("夜に駆ける", "YOASOBI", Some("Английский"), false));

        // Иностранный (отсекает ТОЛЬКО русские/СНГ и кириллицу, пропускает французский/испанский/японский/английский!)
        assert!(matches_wave_language_filter("Blinding Lights", "The Weeknd", Some("Иностранный"), false));
        assert!(matches_wave_language_filter("Dernière danse", "Indila", Some("Иностранный"), false));
        assert!(matches_wave_language_filter("Despacito", "Luis Fonsi", Some("Иностранный"), false));
        assert!(matches_wave_language_filter("夜に駆ける", "YOASOBI", Some("Иностранный"), false));
        assert!(!matches_wave_language_filter("Привет", "Макс Корж", Some("Иностранный"), false));
        assert!(!matches_wave_language_filter("Hoodtrapstar", "ICEGERGERT", Some("Иностранный"), false));

        // Без слов
        assert!(matches_wave_language_filter("Rainy Lofi Beats", "ChilledCow", Some("Без слов"), false));
        assert!(!matches_wave_language_filter("Track (feat. Drake)", "Artist", Some("Без слов"), true));
        assert!(playlist_title_is_instrumental_valid("Lofi Beats to Study to"));
        assert!(playlist_title_is_instrumental_valid("Sad Piano Instrumental"));
        assert!(!playlist_title_is_instrumental_valid("Top Acoustic Songs 2025"));
        assert!(!playlist_title_is_instrumental_valid("Chill Lofi Vocal Hits"));
        assert!(!playlist_title_is_instrumental_valid("Лучшие русские песни"));
        assert!(!playlist_title_is_instrumental_valid("Sing Along Piano"));

        // ISRC non-CIS vs CIS
        assert!(isrc_is_clearly_non_cis_country("USUG12000123"));
        assert!(isrc_is_clearly_non_cis_country("GBUM71505904"));
        assert!(isrc_is_clearly_non_cis_country("FRUM72000011"));
        assert!(!isrc_is_clearly_non_cis_country("RUA1D2200001"));
        assert!(!isrc_is_clearly_non_cis_country("KZA112300005"));
    }

    #[test]
    fn test_playlist_is_genuinely_russian_inspects_entire_slice() {
        // 24 русских + 26 английских = 48% кириллицы (< 75%), старый .take(24) ошибочно давал true!
        let mut items: Vec<Value> = Vec::new();
        for i in 0..24 {
            items.push(json!({"title": format!("Песня {}", i), "artist": {"name": "Артист"}}));
        }
        for i in 0..26 {
            items.push(json!({"title": format!("English Song {}", i), "artist": {"name": "Artist"}}));
        }
        assert!(!playlist_is_genuinely_russian(&items));
    }

    #[test]
    fn test_sc_item_metadata_and_remix_tags() {
        // ISRC check
        assert!(sc_item_fails_english_metadata(&json!({
            "publisher_metadata": {"isrc": "RUA1D2200001"}
        })));
        assert!(sc_item_fails_english_metadata(&json!({
            "publisher_metadata": {"isrc": "FRUM72000011"}
        })));
        // Foreign allows French ISRC, blocks Russian ISRC
        assert!(!sc_item_fails_foreign_metadata(&json!({
            "publisher_metadata": {"isrc": "FRUM72000011"}
        })));
        assert!(sc_item_fails_foreign_metadata(&json!({
            "publisher_metadata": {"isrc": "RUA1D2200001"}
        })));
        // Uploader check (Cyrillic & Russian Latin artist)
        assert!(sc_item_fails_english_metadata(&json!({
            "user": {"username": "Макс Корж"}
        })));
        assert!(sc_item_fails_english_metadata(&json!({
            "user": {"username": "ICEGERGERT"}
        })));
        // Non-English script in tags
        assert!(sc_item_fails_english_metadata(&json!({
            "tag_list": "日本の音楽 jpop"
        })));

        // Remix tags with punctuation
        assert!(sc_item_is_remix_by_tags(&json!({"tag_list": "\"sped up\" pop"})));
        assert!(sc_item_is_remix_by_tags(&json!({"tag_list": "#remix electronic"})));
        assert!(sc_item_is_remix_by_tags(&json!({"tag_list": "(slowed) reverb"})));
        assert!(sc_item_is_remix_by_tags(&json!({"tag_list": "[nightcore],edm"})));
        assert!(sc_item_is_remix_by_tags(&json!({"tag_list": "house/bootleg"})));
        assert!(sc_item_is_remix_by_tags(&json!({"genre": "Mashup"})));
        assert!(!sc_item_is_remix_by_tags(&json!({"tag_list": "indie rock alternative", "genre": "Rock"})));
    }

    #[test]
    fn test_has_unwanted_wave_variant() {
        // Разрешённые названия
        assert!(!has_unwanted_wave_variant("Live Forever", false, false));
        assert!(!has_unwanted_wave_variant("Under Cover of Darkness", false, false));
        assert!(!has_unwanted_wave_variant("Blinding Lights (Radio Edit)", false, false));
        assert!(!has_unwanted_wave_variant("Blinding Lights - Radio Edit", false, false));
        assert!(!has_unwanted_wave_variant("Edit Your Mind", false, false));

        // Запрещённые варианты в скобках или после " - "
        assert!(has_unwanted_wave_variant("Wonderwall (Live)", false, false));
        assert!(has_unwanted_wave_variant("Wonderwall [Live at Wembley]", false, false));
        assert!(has_unwanted_wave_variant("Wonderwall - Live", false, false));
        assert!(has_unwanted_wave_variant("Creep (Piano Cover)", false, false));
        assert!(has_unwanted_wave_variant("Creep - Acoustic Cover", false, true));
        assert!(has_unwanted_wave_variant("Track (TikTok Edit)", false, false));
        assert!(has_unwanted_wave_variant("Track - Club Edit", false, false));
        assert!(has_unwanted_wave_variant("Track (Slowed + Reverb)", false, false));
        assert!(has_unwanted_wave_variant("Track (Remix)", false, false));

        // Instrumental / Acoustic flags
        assert!(has_unwanted_wave_variant("Track (Instrumental)", false, false));
        assert!(!has_unwanted_wave_variant("Track (Instrumental)", true, false));
        assert!(has_unwanted_wave_variant("Track (Acoustic)", false, false));
        assert!(!has_unwanted_wave_variant("Track (Acoustic)", false, true));
    }

    #[test]
    fn test_ai_detection_and_dz_year_and_multi_artist_split() {
        // Compound AI usernames & publisher_metadata/artist
        assert!(is_ai_sc_track_json(&json!({"user": {"username": "SunoBeats99"}})));
        assert!(is_ai_sc_track_json(&json!({"user": {"username": "MyUdioTracks"}})));
        assert!(is_ai_sc_track_json(&json!({"user": {"username": "aimusic_official"}})));
        assert!(is_ai_sc_track_json(&json!({"user": {"username": "aigenerated_lofi"}})));
        assert!(is_ai_sc_track_json(&json!({
            "user": {"username": "uploader123"},
            "publisher_metadata": {"artist": "The Velvet Sundown"}
        })));
        // Benign usernames containing "udio" inside normal words
        assert!(!is_ai_sc_track_json(&json!({"user": {"username": "AudioSlave"}})));
        assert!(!is_ai_sc_track_json(&json!({"user": {"username": "StudioOne"}})));
        assert!(!is_ai_sc_track_json(&json!({"user": {"username": "Claudio"}})));

        // extract_dz_track_year with time_add fallback
        assert_eq!(extract_dz_track_year(&json!({"time_add": 1767225600u64})), Some(2026));
        assert_eq!(extract_dz_track_year(&json!({"release_date": "2024-05-10"})), Some(2024));
        assert_eq!(extract_dz_track_year(&json!({"isrc": "USUG12500001"})), Some(2025));

        // Multi-artist splitting for "Незнакомое"
        let parts = extract_all_artist_keys("Miyagi & Andy Panda feat. TumaniYO x Скриптонит; Kasta");
        assert!(parts.contains(&"miyagi".to_string()));
        assert!(parts.contains(&"andy panda".to_string()));
        assert!(parts.contains(&"tumaniyo".to_string()));
        assert!(parts.contains(&"скриптонит".to_string()));
        assert!(parts.contains(&"kasta".to_string()));

        // Artist translit matching for dedicated artist wave
        assert!(artist_wave_match_score("Скриптонит", "Scriptonite") >= 0.72);
        assert!(artist_wave_match_score("Макс Корж", "Max Korzh") >= 0.72);
    }

    #[test]
    fn test_blend_favorites_skips_targeted_waves_and_preserves_length() {
        let wave: Vec<TrackItem> = (0..30)
            .map(|i| make_track(&format!("w{}", i), &format!("WaveArt{}", i), &format!("WaveTrack{}", i)))
            .collect();
        let favs: Vec<TrackItem> = (0..6)
            .map(|i| make_track(&format!("f{}", i), &format!("FavArt{}", i), &format!("FavTrack{}", i)))
            .collect();
        let excl = HashSet::new();

        // Targeted genre / mood / activity -> MUST NOT inject favorites!
        let res_genre = blend_favorites_into_wave(
            wave.clone(),
            favs.clone(),
            None,
            None,
            None,
            Some("Джаз"),
            None,
            &excl,
        );
        assert_eq!(res_genre.len(), 30);
        assert!(!res_genre.iter().any(|t| t.id.starts_with('f')));

        let res_mood = blend_favorites_into_wave(
            wave.clone(),
            favs.clone(),
            Some("Грустное"),
            None,
            None,
            None,
            None,
            &excl,
        );
        assert!(!res_mood.iter().any(|t| t.id.starts_with('f')));

        let res_act = blend_favorites_into_wave(
            wave.clone(),
            favs.clone(),
            None,
            Some("Для фокуса"),
            None,
            None,
            None,
            &excl,
        );
        assert!(!res_act.iter().any(|t| t.id.starts_with('f')));

        // Untargeted wave -> blends favorites AND does NOT truncate below wave.len().max(26) (30)!
        let res_all = blend_favorites_into_wave(
            wave,
            favs,
            None,
            None,
            None,
            None,
            None,
            &excl,
        );
        assert!(res_all.iter().any(|t| t.id.starts_with('f')));
        assert!(
            res_all.len() >= 30,
            "blend_favorites_into_wave truncated wave below wave.len().max(26): len={}",
            res_all.len()
        );
    }

    fn make_artist_profile(
        id: &str,
        name: &str,
        likes: u64,
        listeners: u64,
        track_titles: &[&str],
    ) -> providers::ArtistProfile {
        let tracks: Vec<TrackItem> = track_titles
            .iter()
            .enumerate()
            .map(|(i, title)| make_track(&format!("{}-t{}", id, i), name, title))
            .collect();
        providers::ArtistProfile {
            id: id.to_string(),
            name: name.to_string(),
            cover_url: None,
            genres: Vec::new(),
            tracks_count: tracks.len() as u64,
            albums_count: 1,
            likes_count: likes,
            monthly_listeners: listeners,
            popular_tracks: tracks.iter().take(5).cloned().collect(),
            all_tracks: tracks,
            albums: Vec::new(),
            similar_artists: Vec::new(),
            listening_sec: 0,
            platform_catalogs: providers::ArtistPlatformCatalogs::default(),
        }
    }

    #[test]
    fn test_unify_preserves_full_per_platform_catalogs_while_deduping_all_with_spotify_priority() {
        let mut sp = make_artist_profile(
            "sp-artist:100",
            "FACE",
            80_000,
            80_000,
            &["Юморист", "Бургер", "Spotify Only"],
        );
        for tr in sp.all_tracks.iter_mut().chain(sp.popular_tracks.iter_mut()) {
            tr.source_type = "spotify".to_string();
            tr.origin_source = Some("spotify".to_string());
        }
        let mut ym = make_artist_profile(
            "41052",
            "FACE",
            90_000,
            90_000,
            &["Юморист", "Бургер", "Yandex Only"],
        );
        for tr in ym.all_tracks.iter_mut().chain(ym.popular_tracks.iter_mut()) {
            tr.source_type = "yandex".to_string();
            tr.origin_source = Some("yandex".to_string());
        }
        let mut sc = make_artist_profile(
            "sc-artist-77",
            "FACE",
            50_000,
            50_000,
            &["Юморист", "SoundCloud Exclusive"],
        );
        for tr in sc.all_tracks.iter_mut().chain(sc.popular_tracks.iter_mut()) {
            tr.source_type = "soundcloud".to_string();
            tr.origin_source = Some("soundcloud".to_string());
        }

        let unified = unify_three_platform_profiles_with_pref(
            Ok(ym),
            Ok(sp),
            Ok(sc),
            "Face",
            None,
        )
        .expect("should unify all 3 matching profiles");

        // "Все": дедуплицированы по названию, приоритет треков у Spotify
        let humorist = unified
            .all_tracks
            .iter()
            .find(|t| t.title == "Юморист")
            .expect("Юморист present in Все");
        assert_eq!(humorist.source_type, "spotify");
        assert_eq!(unified.all_tracks.len(), 5);

        // Вкладки отдельных площадок сохраняют ВСЕ свои треки без вырезания дубликатов!
        assert_eq!(unified.platform_catalogs.spotify.tracks.len(), 3);
        assert_eq!(unified.platform_catalogs.yandex.tracks.len(), 3);
        assert_eq!(unified.platform_catalogs.soundcloud.tracks.len(), 2);
    }

    #[test]
    fn test_exact_solo_artist_match_rejects_duos_and_matches_aliases() {
        assert!(!exact_solo_artist_match("Dora", "Dora & Findan"));
        assert!(!exact_solo_artist_match("Flesh", "Flesh & Bones"));
        assert!(exact_solo_artist_match("Face", "FACE"));
        assert!(exact_solo_artist_match("Basta", "Баста"));
        assert!(exact_solo_artist_match("Scriptonite", "Скриптонит"));
        assert!(exact_solo_artist_match("LSP", "ЛСП"));
        assert!(exact_solo_artist_match("Dora", "дора"));
    }

    #[test]
    fn test_profiles_likely_same_artist_rejects_eurodance_face_stub() {
        let ru_face = make_artist_profile(
            "sp-artist:65517932",
            "FACE",
            97_600,
            97_600,
            &["Юморист", "Бургер", "Салам", "Мой Калашников", "Гоша Рубчинский"],
        );
        let eurodance_face = make_artist_profile(
            "99999",
            "Face",
            120,
            500,
            &["Let's Dance Tonight", "Summer Rhythm"],
        );
        assert!(!profiles_likely_same_artist(&ru_face, &eurodance_face));
        assert!(!profiles_likely_same_artist(&eurodance_face, &ru_face));
    }

    #[test]
    fn test_unify_three_platform_profiles_with_pref_discards_outlier_and_picks_sc_face() {
        // 1. YM + SC agree on Russian ROCKET, while Deezer returned an unrelated English rock band
        let ym_rocket = make_artist_profile(
            "41114",
            "ROCKET",
            80_000,
            250_000,
            &["Инкассатор", "Свег", "Город", "Километры", "Ночь"],
        );
        let sc_rocket = make_artist_profile(
            "sc-artist:777",
            "ROCKET",
            45_000,
            45_000,
            &["Инкассатор", "Эксклюзив", "Демо", "Трап"],
        );
        let foreign_sp_rocket = make_artist_profile(
            "sp-artist:12345",
            "Rocket",
            60_000,
            60_000,
            &["Highway Star", "Electric Sky", "Neon Road", "Midnight Run"],
        );
        let unified_rocket = unify_three_platform_profiles_with_pref(
            Ok(ym_rocket),
            Ok(foreign_sp_rocket),
            Ok(sc_rocket),
            "ROCKET",
            None,
        )
        .expect("should unify YM+SC and drop foreign Deezer outlier");
        assert_eq!(unified_rocket.id, "41114");
        assert!(!unified_rocket.all_tracks.iter().any(|t| t.title == "Highway Star"));
        assert!(unified_rocket.all_tracks.iter().any(|t| t.title == "Эксклюзив"));

        // 2. YM = None (banned), SC has Russian FACE (398k), Deezer returned German Face (1.8k)
        let sc_ru_face = make_artist_profile(
            "sc-artist:65517932",
            "FACE",
            398_000,
            398_000,
            &["Юморист", "Бургер", "Салам", "Забирай всё", "Лабиринт"],
        );
        let sp_de_face = make_artist_profile(
            "sp-artist:14619893",
            "Face",
            1_800,
            1_800,
            &["Alles Gut", "Nachtlicht", "Berlin Straße", "Kein Zurück"],
        );
        let unified_face = unify_three_platform_profiles_with_pref(
            Err("not found".to_string()),
            Ok(sp_de_face),
            Ok(sc_ru_face),
            "FACE",
            None,
        )
        .expect("should pick SC Russian FACE over German Deezer namesake");
        assert_eq!(unified_face.id, "sc-artist:65517932");
        assert!(unified_face.all_tracks.iter().any(|t| t.title == "Юморист"));
    }
}
