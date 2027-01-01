use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::backend::importer;
use crate::backend::models::TrackItem;
use crate::backend::providers;

/// Real-time behavioral reactions feeding the session taste engine (ARGUS/Sona-inspired).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveReaction {
    Like,
    Complete,
    Repeat,
    SlowSkip,
    FastSkip,
    Dislike,
}

impl WaveReaction {
    /// Reaction weight `w` for session vector update:
    /// v_new = v_old + alpha * w * (t - v_old)
    pub fn weight(self) -> f32 {
        match self {
            WaveReaction::Like => 1.0,
            WaveReaction::Repeat => 0.80,
            WaveReaction::Complete => 0.45,
            WaveReaction::SlowSkip => -0.30,
            WaveReaction::FastSkip => -0.85,
            WaveReaction::Dislike => -1.50,
        }
    }
}

/// Compact 6-dimensional interpretable audio/metadata feature vector per track:
/// [0] cyrillic_ratio   (0.0 = EN/global, 1.0 = RU/Cyrillic)
/// [1] explicit_energy  (0.0 = clean/calm, 1.0 = explicit/edgy)
/// [2] duration_norm    (0.0 = short <2m, 1.0 = long >5m)
/// [3] familiarity      (0.0 = unknown discovery, 1.0 = in favorites/recent)
/// [4] underground_bias (0.0 = mainstream YM/Spotify, 1.0 = SoundCloud/remix)
/// [5] night_vibe       (0.0 = daytime upbeat, 1.0 = chill/night/sad/lofi)
pub type TasteVec = [f32; 6];

#[derive(Debug, Clone)]
pub struct WaveContext {
    pub mood: Option<String>,
    pub activity: Option<String>,
    pub character: Option<String>,
    pub genre: Option<String>,
    pub language: Option<String>,
    pub source: String,
    pub hide_ai: bool,
    pub hour_of_day: u8,
}

struct SessionTasteEngine {
    /// Long-term artist affinity from favorites & listening history
    long_term_artists: HashMap<String, f32>,
    /// Long-term taste vector
    long_term_vec: TasteVec,
    /// Real-time session taste vector (aggressively adapts on every like/complete/skip)
    session_vec: TasteVec,
    /// Real-time artist score deltas within the current session (negative after skips!)
    session_artist_delta: HashMap<String, f32>,
    /// Recently played primary artists (for recency penalty & MMR diversification)
    recent_artists: VecDeque<String>,
    /// Recently played canonical track keys
    recent_canonical: VecDeque<String>,
    /// Disliked artists in this session (strong suppression)
    suppressed_artists: HashSet<String>,
    suppressed_order: VecDeque<String>,
    initialized: bool,
}

const MAX_SESSION_ARTIST_ENTRIES: usize = 256;

impl SessionTasteEngine {
    fn new() -> Self {
        Self {
            long_term_artists: HashMap::new(),
            long_term_vec: [0.5, 0.35, 0.45, 0.5, 0.25, 0.45],
            session_vec: [0.5, 0.35, 0.45, 0.5, 0.25, 0.45],
            session_artist_delta: HashMap::new(),
            recent_artists: VecDeque::with_capacity(24),
            recent_canonical: VecDeque::with_capacity(80),
            suppressed_artists: HashSet::new(),
            suppressed_order: VecDeque::new(),
            initialized: false,
        }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    fn hydrate(&mut self, favorites: &[TrackItem], recent: &[TrackItem]) {
        self.long_term_artists.clear();
        let mut acc = [0.0f32; 6];
        let mut w_sum = 0.0f32;

        for (idx, t) in favorites.iter().take(150).enumerate() {
            // Mild exponential time decay for older favorites
            let decay = (-0.006 * idx as f32).exp();
            let w = 1.0 * decay;
            let pa = primary_artist_key(&t.artist);
            if !pa.is_empty() {
                *self.long_term_artists.entry(pa).or_insert(0.0) += w;
            }
            let tv = extract_track_features(t, true);
            for k in 0..6 {
                acc[k] += tv[k] * w;
            }
            w_sum += w;
        }

        for (idx, t) in recent.iter().take(40).enumerate() {
            let decay = (-0.03 * idx as f32).exp();
            let w = 0.55 * decay;
            let pa = primary_artist_key(&t.artist);
            if !pa.is_empty() {
                *self.long_term_artists.entry(pa).or_insert(0.0) += w;
            }
            let tv = extract_track_features(t, true);
            for k in 0..6 {
                acc[k] += tv[k] * w;
            }
            w_sum += w;
        }

        if w_sum > 0.01 {
            for k in 0..6 {
                self.long_term_vec[k] = (acc[k] / w_sum).clamp(0.0, 1.0);
            }
            // Keep desired familiarity balanced (0.55 instead of 1.0) so fresh non-favorite
            // discoveries aren't penalized against favorites!
            self.long_term_vec[3] = 0.55;
            if !self.initialized {
                self.session_vec = self.long_term_vec;
                self.initialized = true;
            }
        }
    }

    fn record_reaction(&mut self, track: &TrackItem, reaction: WaveReaction, is_favorite: bool) {
        let w = reaction.weight();
        let alpha: f32 = match reaction {
            WaveReaction::Dislike => 0.34,
            WaveReaction::FastSkip => 0.28,
            WaveReaction::Like | WaveReaction::Repeat => 0.26,
            WaveReaction::Complete => 0.16,
            WaveReaction::SlowSkip => 0.14,
        };

        let tv = extract_track_features(track, is_favorite);
        for k in 0..6 {
            let next = self.session_vec[k] + alpha * w * (tv[k] - self.session_vec[k]);
            self.session_vec[k] = next.clamp(0.0, 1.0);
        }

        let pa = primary_artist_key(&track.artist);
        if !pa.is_empty() {
            if !self.session_artist_delta.contains_key(&pa)
                && self.session_artist_delta.len() >= MAX_SESSION_ARTIST_ENTRIES
            {
                if let Some(weakest) = self
                    .session_artist_delta
                    .iter()
                    .min_by(|a, b| {
                        a.1.abs()
                            .partial_cmp(&b.1.abs())
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|(k, _)| k.clone())
                {
                    self.session_artist_delta.remove(&weakest);
                }
            }
            let delta = self.session_artist_delta.entry(pa.clone()).or_insert(0.0);
            *delta = (*delta + w * 0.45).clamp(-2.5, 2.5);
            if matches!(reaction, WaveReaction::Dislike) && *delta <= -1.2 {
                if self.suppressed_artists.insert(pa.clone()) {
                    self.suppressed_order.push_back(pa.clone());
                    while self.suppressed_artists.len() > MAX_SESSION_ARTIST_ENTRIES {
                        if let Some(oldest) = self.suppressed_order.pop_front() {
                            self.suppressed_artists.remove(&oldest);
                        } else {
                            break;
                        }
                    }
                }
            } else if matches!(reaction, WaveReaction::Like | WaveReaction::Complete) {
                if self.suppressed_artists.remove(&pa) {
                    self.suppressed_order.retain(|x| x != &pa);
                }
            }

            if self.recent_artists.len() >= 20 {
                self.recent_artists.pop_front();
            }
            self.recent_artists.push_back(pa);
        }

        let ck = canonical_track_key(&track.artist, &track.title);
        if !ck.is_empty() {
            if self.recent_canonical.len() >= 80 {
                self.recent_canonical.pop_front();
            }
            self.recent_canonical.push_back(ck);
        }
    }

    /// Gently blend session vector back toward long-term taste + current time-of-day hypercontext.
    fn effective_target_vec(&self, ctx: &WaveContext) -> TasteVec {
        let has_targeted_style = ctx
            .genre
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_some()
            || ctx
                .mood
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some()
            || ctx
                .activity
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .is_some();

        let (sess_w, lt_w) = if has_targeted_style {
            (0.88_f32, 0.12_f32)
        } else {
            (0.72_f32, 0.28_f32)
        };
        let mut target = [0.0f32; 6];
        for k in 0..6 {
            target[k] = (self.session_vec[k] * sess_w + self.long_term_vec[k] * lt_w).clamp(0.0, 1.0);
        }
        // When user requests a targeted genre/mood/activity, don't let long-term familiarity bias
        // overpower fresh genre-accurate candidates (overridden below if character == "Любимое").
        if has_targeted_style {
            target[3] = 0.25;
        }

        // Hyper-context: Time of day (subtle shift unless user explicitly picks genre/mood/activity)
        if !has_targeted_style {
            let night_shift = match ctx.hour_of_day {
                23 | 0..=5 => 0.16,
                19..=22 => 0.06,
                7..=11 => -0.10,
                _ => 0.0,
            };
            target[5] = (target[5] + night_shift).clamp(0.0, 1.0);
        }

        // Explicit Wave settings override target vector dimensions
        if let Some(ref g) = ctx.genre {
            let gl = g.trim().to_lowercase();
            if gl.contains("фонк") || gl.contains("phonk") {
                target[1] = 0.72;
                target[4] = 0.75;
                target[5] = 0.70;
            } else if gl.contains("хип-хоп") || gl.contains("хип") || gl.contains("рэп") {
                target[1] = 0.78;
                target[4] = 0.35;
                target[5] = 0.45;
            } else if gl.contains("метал") {
                target[1] = 0.72;
                target[2] = 0.65;
                target[4] = 0.30;
                target[5] = 0.28;
            } else if gl.contains("рок") {
                target[1] = 0.52;
                target[2] = 0.58;
                target[4] = 0.28;
                target[5] = 0.34;
            } else if gl.contains("синтвейв") || gl.contains("ночной вайб") {
                target[1] = 0.20;
                target[4] = 0.45;
                target[5] = 0.86;
            } else if gl.contains("электрон") || gl.contains("биг-бит") || gl.contains("битпоп") {
                target[1] = 0.34;
                target[4] = 0.55;
                target[5] = 0.48;
            } else if gl.contains("лоу-фай") || gl.contains("lofi") || gl.contains("lo-fi") {
                target[1] = 0.12;
                target[4] = 0.60;
                target[5] = 0.92;
            } else if gl.contains("инди") {
                target[1] = 0.26;
                target[4] = 0.45;
                target[5] = 0.62;
            } else if gl.contains("акуст") {
                target[1] = 0.14;
                target[4] = 0.22;
                target[5] = 0.78;
            } else if gl.contains("r'n'b") || gl.contains("rnb") || gl.contains("r&b") {
                target[1] = 0.38;
                target[4] = 0.25;
                target[5] = 0.68;
            } else if gl.contains("джаз") || gl.contains("бибоп") {
                target[1] = 0.14;
                target[2] = 0.70;
                target[4] = 0.25;
                target[5] = 0.72;
            } else if gl.contains("классик") {
                target[1] = 0.08;
                target[2] = 0.82;
                target[4] = 0.12;
                target[5] = 0.75;
            } else if gl.contains("шансон") {
                target[0] = 0.92;
                target[1] = 0.28;
                target[4] = 0.18;
                target[5] = 0.55;
            } else if gl.contains("поп") {
                target[1] = 0.28;
                target[4] = 0.15;
                target[5] = 0.30;
            }
        }
        if let Some(ref m) = ctx.mood {
            let ml = m.trim().to_lowercase();
            if ml.contains("бодр") || ml.contains("весёл") || ml.contains("весел") {
                target[5] = 0.15;
            } else if ml.contains("романт") {
                target[5] = 0.72;
                target[1] = 0.20;
            } else if ml.contains("спокой") || ml.contains("груст") {
                target[5] = 0.85;
                target[1] = 0.18;
            } else if ml.contains("мрач") {
                target[5] = 0.85;
            }
        }
        if let Some(ref act) = ctx.activity {
            let al = act.trim().to_lowercase();
            if al.contains("трен") {
                target[5] = 0.12;
                target[1] = (target[1] + 0.18).min(1.0);
            } else if al.contains("код") {
                target[5] = 0.80;
                target[1] = 0.15;
            } else if al.contains("дорог") {
                target[5] = 0.32;
                target[1] = 0.55;
            } else if al.contains("ноч") || al.contains("чилл") || al.contains("фокус") {
                target[5] = 0.82;
                target[1] = 0.18;
            }
        }
        if let Some(ref ch) = ctx.character {
            let c = ch.trim().to_lowercase();
            if c.contains("любим") {
                target[3] = 0.90;
            } else if c.contains("незнаком") || c.contains("новин") {
                target[3] = 0.08;
            }
        }
        if let Some(ref lang) = ctx.language {
            let l = lang.trim().to_lowercase();
            if l.contains("рус") || l == "ru" || l == "russian" {
                target[0] = 0.95;
            } else if l.contains("англ")
                || l.contains("иностр")
                || l.contains("english")
                || l == "en"
            {
                target[0] = 0.05;
            } else if l.contains("без слов") || l.contains("инструм") || l.contains("instrumental")
            {
                target[1] = 0.08;
            }
        }

        target
    }
}

static ENGINE: OnceLock<Mutex<SessionTasteEngine>> = OnceLock::new();

fn engine() -> &'static Mutex<SessionTasteEngine> {
    ENGINE.get_or_init(|| Mutex::new(SessionTasteEngine::new()))
}

pub fn reset_taste_engine() {
    if let Ok(mut g) = engine().lock() {
        g.reset();
    }
}

pub fn hydrate_taste_profile(favorites: &[TrackItem], recent: &[TrackItem]) {
    if let Ok(mut g) = engine().lock() {
        g.hydrate(favorites, recent);
    }
}

pub fn record_wave_reaction(track: &TrackItem, reaction: WaveReaction, is_favorite: bool) {
    if let Ok(mut g) = engine().lock() {
        g.record_reaction(track, reaction, is_favorite);
    }
}

pub fn current_local_hour() -> u8 {
    // UTC+3 approximate fallback if OS offset unavailable; sufficient for day/night hypercontext
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    (((secs / 3600) + 3) % 24) as u8
}

pub fn primary_artist_key(artist: &str) -> String {
    let lower = artist.to_lowercase();
    let first = lower
        .split(&[',', ';', '&'][..])
        .next()
        .unwrap_or(&lower);
    let first = first
        .split(" feat.")
        .next()
        .unwrap_or(first);
    let first = first
        .split(" ft.")
        .next()
        .unwrap_or(first);
    importer::normalize_artist_search_key(first)
}

/// Canonical deduplication key stripping `(Official Audio)`, `[Remastered]`, `(feat. ...)`, etc.
pub fn canonical_track_key(artist: &str, title: &str) -> String {
    let clean_title = strip_title_noise(title);
    providers::canonical_wave_meta_key(artist, &clean_title)
}

fn strip_title_noise(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth_paren = 0usize;
    let mut depth_brack = 0usize;
    let mut open_delim = '(';
    let mut buf = String::new();

    for ch in raw.chars() {
        match ch {
            '(' => {
                if depth_paren == 0 && depth_brack == 0 {
                    buf.clear();
                    open_delim = '(';
                }
                depth_paren += 1;
            }
            ')' if depth_paren > 0 => {
                depth_paren -= 1;
                if depth_paren == 0 && depth_brack == 0 && !is_noise_bracket(&buf) {
                    out.push('(');
                    out.push_str(&buf);
                    out.push(')');
                }
            }
            '[' => {
                if depth_paren == 0 && depth_brack == 0 {
                    buf.clear();
                    open_delim = '[';
                }
                depth_brack += 1;
            }
            ']' if depth_brack > 0 => {
                depth_brack -= 1;
                if depth_paren == 0 && depth_brack == 0 && !is_noise_bracket(&buf) {
                    out.push('[');
                    out.push_str(&buf);
                    out.push(']');
                }
            }
            _ => {
                if depth_paren > 0 || depth_brack > 0 {
                    buf.push(ch);
                } else {
                    out.push(ch);
                }
            }
        }
    }
    if (depth_paren > 0 || depth_brack > 0) && !is_noise_bracket(&buf) {
        out.push(open_delim);
        out.push_str(&buf);
    }
    out.trim().to_string()
}

fn is_noise_bracket(inner: &str) -> bool {
    let low = inner.trim().to_lowercase();
    low.contains("official")
        || low.contains("audio")
        || low.contains("video")
        || low.contains("lyric")
        || low.contains("remaster")
        || low.contains("feat.")
        || low.contains("ft.")
        || low.contains("prod.")
        || low.contains("explicit")
        || low.contains("clean")
        || low.contains("hd")
        || low.contains("hq")
}

fn source_priority(track: &TrackItem) -> u8 {
    if track.source_type == "local" || track.id.starts_with("local-") {
        4
    } else if track.source_type == "spotify" || track.audio_url.starts_with("sp://") {
        3
    } else if track.source_type == "yandex" || track.audio_url.starts_with("ym://") {
        2
    } else {
        1
    }
}

fn extract_track_features(track: &TrackItem, is_familiar: bool) -> TasteVec {
    let combined = format!("{} {}", track.artist, track.title);
    let mut cyr = 0usize;
    let mut alpha = 0usize;
    for ch in combined.chars() {
        if ch.is_alphabetic() {
            alpha += 1;
            if ('\u{0400}'..='\u{04FF}').contains(&ch) {
                cyr += 1;
            }
        }
    }
    let cyr_ratio = if alpha > 0 {
        cyr as f32 / alpha as f32
    } else {
        0.5
    };

    let explicit_energy = if track.is_explicit { 0.85 } else { 0.30 };
    let dur_norm = ((track.duration_seconds as f32 - 110.0) / 210.0).clamp(0.0, 1.0);
    let familiarity = if is_familiar { 1.0 } else { 0.12 };
    let is_sc = track.source_type == "soundcloud"
        || track.audio_url.starts_with("sc://")
        || track.title.to_lowercase().contains("remix")
        || track.title.to_lowercase().contains("slowed");
    let underground_bias = if is_sc { 0.85 } else { 0.20 };

    let low = combined.to_lowercase();
    let night_hit = low.contains("night")
        || low.contains("ноч")
        || low.contains("slowed")
        || low.contains("lofi")
        || low.contains("lo-fi")
        || low.contains("chill")
        || low.contains("sad")
        || low.contains("rain")
        || low.contains("дожд")
        || low.contains("acoustic");
    let night_vibe = if night_hit { 0.85 } else { 0.42 };

    [
        cyr_ratio,
        explicit_energy,
        dur_norm,
        familiarity,
        underground_bias,
        night_vibe,
    ]
}

fn cosine_similarity(a: &TasteVec, b: &TasteVec) -> f32 {
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for i in 0..6 {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    let denom = (na.sqrt() * nb.sqrt()).max(1e-6);
    (dot / denom).clamp(0.0, 1.0)
}

/// Full Canonical Deduplication + Behavioral Taste Re-Ranking + MMR Diversification pipeline.
/// Runs in <1ms on the candidate pool from YM + Spotify + SoundCloud.
pub fn rerank_and_diversify_candidates(
    raw_candidates: Vec<TrackItem>,
    favorite_ids: &HashSet<String>,
    disliked_ids: &HashSet<String>,
    disliked_meta: &HashSet<String>,
    ctx: &WaveContext,
    prev_artist: Option<&str>,
) -> Vec<TrackItem> {
    if raw_candidates.is_empty() {
        return Vec::new();
    }

    // 1. Canonical Track Layer deduplication (keep best-priority playable source per song)
    let mut best_by_canonical: HashMap<String, TrackItem> = HashMap::new();
    let mut order_keys: Vec<String> = Vec::new();

    for t in raw_candidates {
        if t.id.trim().is_empty() || t.audio_url.trim().is_empty() {
            continue;
        }
        if ctx.hide_ai && importer::is_ai_track_item(&t) {
            continue;
        }
        let ck = canonical_track_key(&t.artist, &t.title);
        if disliked_ids.contains(&t.id) || (!ck.is_empty() && disliked_meta.contains(&ck)) {
            continue;
        }
        let key = if ck.is_empty() { t.id.clone() } else { ck };
        match best_by_canonical.get(&key) {
            Some(existing) => {
                // Keep higher priority source (local > yandex > spotify > sc) or track with cover_url
                let new_better = source_priority(&t) > source_priority(existing)
                    || (source_priority(&t) == source_priority(existing)
                        && t.cover_url.is_some()
                        && existing.cover_url.is_none());
                if new_better {
                    best_by_canonical.insert(key, t);
                }
            }
            None => {
                order_keys.push(key.clone());
                best_by_canonical.insert(key, t);
            }
        }
    }

    let deduped: Vec<TrackItem> = order_keys
        .into_iter()
        .filter_map(|k| best_by_canonical.remove(&k))
        .collect();

    // Hard language filter (falls back to pre-filtered candidates only if 0 tracks survive)
    let active_lang = ctx
        .language
        .as_deref()
        .map(str::trim)
        .filter(|l| {
            !l.is_empty()
                && !l.eq_ignore_ascii_case("любой")
                && !l.eq_ignore_ascii_case("any")
        });
    let deduped = if let Some(lang) = active_lang {
        let lang_low = lang.to_lowercase();
        let is_instrumental = lang_low.contains("без слов")
            || lang_low.contains("инструм")
            || lang_low.contains("instrumental");
        let lang_filtered: Vec<TrackItem> = deduped
            .iter()
            .filter(|t| {
                if is_instrumental && t.is_explicit {
                    return false;
                }
                importer::matches_wave_language_filter(&t.title, &t.artist, Some(lang), false)
            })
            .cloned()
            .collect();
        if !lang_filtered.is_empty() {
            lang_filtered
        } else {
            deduped
        }
    } else {
        deduped
    };

    let char_low = ctx
        .character
        .as_deref()
        .map(|c| c.trim().to_lowercase())
        .unwrap_or_default();
    let is_strict_unfamiliar = char_low.contains("незнаком");
    let is_new_releases = char_low.contains("новин");
    let want_unfamiliar = is_strict_unfamiliar || is_new_releases;
    let want_familiar = char_low.contains("любим");
    let want_popular = char_low.contains("популярн");

    // Hard-exclude all favorites when user explicitly selected «Незнакомое»
    // (fallback to pre-filtered candidates only if 0 non-favorite tracks remain)
    let deduped = if is_strict_unfamiliar {
        let non_favs: Vec<TrackItem> = deduped
            .iter()
            .filter(|t| !favorite_ids.contains(&t.id) && !t.is_favorite)
            .cloned()
            .collect();
        if !non_favs.is_empty() {
            non_favs
        } else {
            deduped
        }
    } else {
        deduped
    };

    if deduped.len() <= 1 {
        return deduped;
    }

    // 2. Behavioral Scoring (Long-term + Session Vector + Recency Penalty + Exploration/Exploitation)
    let (target_vec, lt_artists, sess_delta, recent_artists, suppressed) = {
        let g = engine().lock().unwrap_or_else(|e| e.into_inner());
        (
            g.effective_target_vec(ctx),
            g.long_term_artists.clone(),
            g.session_artist_delta.clone(),
            g.recent_artists.clone(),
            g.suppressed_artists.clone(),
        )
    };

    let has_targeted_style = ctx
        .genre
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .is_some()
        || ctx
            .mood
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_some()
        || ctx
            .activity
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .is_some();

    struct ScoredTrack {
        track: TrackItem,
        features: TasteVec,
        artist_key: String,
        provider_key: &'static str,
        base_score: f32,
        is_favorite: bool,
        is_familiar: bool,
    }

    let provider_of = |t: &TrackItem| -> &'static str {
        let origin = t.origin_source.as_deref().unwrap_or(t.source_type.as_str());
        if origin == "spotify" || t.audio_url.starts_with("sp://") || t.id.starts_with("sp-") {
            "spotify"
        } else if origin == "soundcloud"
            || t.audio_url.starts_with("sc://")
            || t.id.starts_with("sc-")
        {
            "soundcloud"
        } else if origin == "local" || t.id.starts_with("local-") {
            "local"
        } else {
            "yandex"
        }
    };

    let mut scored: Vec<ScoredTrack> = deduped
        .into_iter()
        .enumerate()
        .map(|(orig_idx, track)| {
            let ak = primary_artist_key(&track.artist);
            let pk = provider_of(&track);
            let is_fav = favorite_ids.contains(&track.id) || track.is_favorite;
            let lt_aff = lt_artists.get(&ak).copied().unwrap_or(0.0);
            let is_familiar = is_fav || lt_aff >= 0.8;
            let features = extract_track_features(&track, is_familiar);

            // Base cosine similarity with session+long-term+hypercontext target
            let mut score = cosine_similarity(&features, &target_vec) * 1.25;

            // Preserve upstream order relevance (strongest for «Популярное» & targeted genre/mood/activity)
            let order_score = 1.0 - (orig_idx as f32 / 40.0).min(1.0);
            let order_weight = if want_popular {
                0.55
            } else if has_targeted_style {
                0.42
            } else {
                0.22
            };
            score += order_weight * order_score;

            // Long-term artist affinity (strongly penalized for «Незнакомое», dampened for targeted styles)
            let lt_weight = if is_strict_unfamiliar {
                -0.55
            } else if is_new_releases {
                -0.25
            } else if has_targeted_style {
                0.06
            } else {
                0.30
            };
            score += (lt_aff.min(3.0) / 3.0) * lt_weight;

            // Real-time session feedback delta (immediate reaction to skips & likes!)
            if let Some(&d) = sess_delta.get(&ak) {
                score += d * 0.55;
            }
            if suppressed.contains(&ak) {
                score -= 1.2;
            }

            // Exploitation / Exploration shaping
            if want_familiar {
                if is_fav {
                    score += 0.85;
                } else if is_familiar {
                    score += 0.45;
                }
            } else if want_unfamiliar && !is_fav {
                score += 0.65;
            }

            // Artist recency penalty across last 10 played tracks
            if let Some(rev_pos) = recent_artists.iter().rev().position(|a| a == &ak) {
                if rev_pos < 10 {
                    score -= (10 - rev_pos) as f32 * 0.14;
                }
            }

            // Prefer tracks that actually have cover art
            if track.cover_url.is_some() {
                score += 0.08;
            }

            ScoredTrack {
                track,
                features,
                artist_key: ak,
                provider_key: pk,
                base_score: score,
                is_favorite: is_fav,
                is_familiar,
            }
        })
        .collect();

    // 3. Maximal Marginal Relevance (MMR) greedy selection + Guaranteed Exploration + Multi-Provider Mix
    let mut remaining = std::mem::take(&mut scored);
    let mut result: Vec<TrackItem> = Vec::with_capacity(remaining.len());
    let mut picked_features: Vec<TasteVec> = Vec::with_capacity(remaining.len());
    let mut picked_artists: Vec<String> = Vec::with_capacity(remaining.len());
    let mut picked_providers: Vec<&'static str> = Vec::with_capacity(remaining.len());
    let mut provider_counts: HashMap<&'static str, usize> = HashMap::new();
    let mut last_artist = prev_artist.map(primary_artist_key).unwrap_or_default();
    let is_all_mode = ctx.source == "all" || ctx.source.is_empty();
    let lambda = 0.72_f32; // Relevance vs diversity balance

    while !remaining.is_empty() {
        let slot_idx = result.len();
        // Guarantee at least 3 fresh non-favorite tracks out of every 10 (slots 1, 4, 7)
        // in standard Wave so favorites never monopolize the stream!
        let force_non_fav_slot = !want_familiar && matches!(slot_idx % 10, 1 | 4 | 7);
        let has_non_fav_available = remaining.iter().any(|c| !c.is_favorite);
        let favs_in_last_10 = result
            .iter()
            .rev()
            .take(9)
            .filter(|t| favorite_ids.contains(&t.id) || t.is_favorite)
            .count();
        let fav_cap_hit = !want_familiar && has_non_fav_available && favs_in_last_10 >= 6;
        let must_pick_non_fav =
            (force_non_fav_slot || fav_cap_hit) && !want_familiar && has_non_fav_available;

        // Track minimum provider count among eligible candidates for fair YM/SP/SC mixing
        let min_prov_cnt = if is_all_mode {
            remaining
                .iter()
                .filter(|c| !(must_pick_non_fav && c.is_favorite))
                .map(|c| provider_counts.get(c.provider_key).copied().unwrap_or(0))
                .min()
                .unwrap_or(0)
        } else {
            0
        };

        let mut best_i = 0usize;
        let mut best_mmr = f32::NEG_INFINITY;

        for (i, cand) in remaining.iter().enumerate() {
            // Hard discovery slot enforcement: favorites can NEVER override a discovery slot
            if must_pick_non_fav && cand.is_favorite {
                continue;
            }

            let max_sim = picked_features
                .iter()
                .rev()
                .take(4)
                .map(|pf| cosine_similarity(&cand.features, pf))
                .fold(0.0_f32, f32::max);

            let mut mmr = lambda * cand.base_score - (1.0 - lambda) * max_sim;

            // Hard separation of consecutive artists
            if !last_artist.is_empty() && cand.artist_key == last_artist {
                mmr -= 2.5;
            } else if picked_artists
                .iter()
                .rev()
                .take(5)
                .any(|a| a == &cand.artist_key)
            {
                mmr -= 0.65;
            }

            // Additional gentle boost for unfamiliar tracks on non-forced slots
            if !want_familiar && !cand.is_familiar && (slot_idx % 3 == 2) {
                mmr += 0.40;
            }

            // Multi-provider balancing in "all" mode so YM, Spotify & SoundCloud truly interleave!
            if is_all_mode {
                let last1 = picked_providers.last().copied();
                let last2 = picked_providers.iter().rev().nth(1).copied();
                if last1 == Some(cand.provider_key) && last2 == Some(cand.provider_key) {
                    mmr -= 1.8; // strongly avoid 3 from same provider in a row
                } else if last1 == Some(cand.provider_key) {
                    mmr -= 0.65; // gently rotate provider every track
                }
                let p_cnt = provider_counts.get(cand.provider_key).copied().unwrap_or(0);
                if p_cnt == min_prov_cnt {
                    mmr += 0.60;
                } else if p_cnt > min_prov_cnt + 2 {
                    mmr -= 0.45;
                }
            }

            if mmr > best_mmr {
                best_mmr = mmr;
                best_i = i;
            }
        }

        let chosen = remaining.remove(best_i);
        last_artist = chosen.artist_key.clone();
        *provider_counts.entry(chosen.provider_key).or_insert(0) += 1;
        picked_providers.push(chosen.provider_key);
        picked_artists.push(chosen.artist_key);
        picked_features.push(chosen.features);
        result.push(chosen.track);
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn mk_track(id: &str, artist: &str, title: &str, src: &str) -> TrackItem {
        TrackItem {
            id: id.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: String::new(),
            duration_seconds: 185,
            source_type: src.to_string(),
            audio_url: format!("{}://{}", src, id),
            cover_url: Some("https://example.com/c.jpg".to_string()),
            is_favorite: false,
            favorited_at: None,
            artist_id: None,
            origin_source: Some(src.to_string()),
            is_explicit: false,
        }
    }

    #[test]
    fn canonical_dedup_prefers_better_source_and_strips_noise() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_taste_engine();
        let ctx = WaveContext {
            mood: None,
            activity: None,
            character: None,
            genre: None,
            language: None,
            source: "all".to_string(),
            hide_ai: true,
            hour_of_day: 20,
        };
        let list = vec![
            mk_track("sc-1", "Face", "Лабиринт (Official Audio)", "soundcloud"),
            mk_track("ym-1", "Face", "Лабиринт", "yandex"),
            mk_track("sp-1", "Face", "Лабиринт", "spotify"),
            mk_track("ym-2", "PHARAOH", "Дико, например", "yandex"),
        ];
        let out = rerank_and_diversify_candidates(
            list,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &ctx,
            None,
        );
        assert_eq!(out.len(), 2);
        assert!(out.iter().any(|t| t.id == "sp-1"));
        assert!(!out.iter().any(|t| t.id == "ym-1"));
        assert!(!out.iter().any(|t| t.id == "sc-1"));
    }

    #[test]
    fn mmr_separates_consecutive_same_artist() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_taste_engine();
        let ctx = WaveContext {
            mood: None,
            activity: None,
            character: None,
            genre: None,
            language: None,
            source: "all".to_string(),
            hide_ai: true,
            hour_of_day: 14,
        };
        let list = vec![
            mk_track("1", "Artist A", "Song 1", "yandex"),
            mk_track("2", "Artist A", "Song 2", "yandex"),
            mk_track("3", "Artist B", "Song 3", "yandex"),
        ];
        let out = rerank_and_diversify_candidates(
            list,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &ctx,
            Some("Artist A"),
        );
        assert_eq!(out[0].artist, "Artist B");
    }

    #[test]
    fn unfamiliar_character_hard_excludes_all_favorites() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_taste_engine();

        let mut fav_tracks = Vec::new();
        let mut fav_ids = HashSet::new();
        for i in 0..5 {
            let mut t = mk_track(
                &format!("fav-{}", i),
                &format!("FavArtist {}", i),
                &format!("Hit Song {}", i),
                "yandex",
            );
            if i >= 3 {
                t.is_favorite = true; // test TrackItem.is_favorite flag even without favorite_ids
            } else {
                fav_ids.insert(t.id.clone());
            }
            fav_tracks.push(t);
        }
        hydrate_taste_profile(&fav_tracks, &[]);

        let mut candidates = fav_tracks;
        for i in 0..10 {
            candidates.push(mk_track(
                &format!("new-{}", i),
                &format!("FreshArtist {}", i),
                &format!("Discovery {}", i),
                "spotify",
            ));
        }

        let ctx = WaveContext {
            mood: None,
            activity: None,
            character: Some("Незнакомое".to_string()),
            genre: None,
            language: None,
            source: "all".to_string(),
            hide_ai: true,
            hour_of_day: 16,
        };
        let out = rerank_and_diversify_candidates(
            candidates,
            &fav_ids,
            &HashSet::new(),
            &HashSet::new(),
            &ctx,
            None,
        );

        assert_eq!(out.len(), 10);
        assert!(
            out.iter()
                .all(|t| !fav_ids.contains(&t.id) && !t.is_favorite),
            "Expected 0 favorites in «Незнакомое» output"
        );
    }

    #[test]
    fn standard_wave_guarantees_at_least_three_discovery_tracks_per_ten() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_taste_engine();

        let mut fav_ids = HashSet::new();
        let mut fav_tracks = Vec::new();
        for i in 0..10 {
            let t = mk_track(
                &format!("fav-{}", i),
                &format!("TopFavArtist {}", i),
                &format!("Beloved {}", i),
                "yandex",
            );
            fav_ids.insert(t.id.clone());
            fav_tracks.push(t);
        }
        // Hydrate heavily so favorites have much higher affinity than discovery tracks
        let mut repeated_favs = Vec::new();
        for _ in 0..3 {
            repeated_favs.extend(fav_tracks.clone());
        }
        hydrate_taste_profile(&repeated_favs, &fav_tracks);

        let mut candidates = fav_tracks;
        for i in 0..4 {
            let mut disc = mk_track(
                &format!("disc-{}", i),
                "SameDiscoveryArtist",
                &format!("Unknown Track {}", i),
                "yandex",
            );
            disc.cover_url = None; // lower base score to verify hard-skip enforcement
            candidates.push(disc);
        }

        let ctx = WaveContext {
            mood: None,
            activity: None,
            character: None,
            genre: None,
            language: None,
            source: "yandex".to_string(),
            hide_ai: true,
            hour_of_day: 15,
        };
        let out = rerank_and_diversify_candidates(
            candidates,
            &fav_ids,
            &HashSet::new(),
            &HashSet::new(),
            &ctx,
            None,
        );

        assert!(out.len() >= 10);
        let non_favs_in_first_10 = out
            .iter()
            .take(10)
            .filter(|t| !fav_ids.contains(&t.id) && !t.is_favorite)
            .count();
        assert!(
            non_favs_in_first_10 >= 3,
            "Expected at least 3 discovery tracks in first 10, got {}",
            non_favs_in_first_10
        );
    }

    #[test]
    fn language_filter_enforces_russian_english_and_instrumental() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_taste_engine();

        let mut explicit_inst = mk_track("sc-inst-exp", "PhonkLab", "Dark Phonk Beat", "soundcloud");
        explicit_inst.is_explicit = true;

        let pool = vec![
            mk_track("ym-ru-1", "Кино", "Группа крови", "yandex"),
            mk_track("ym-ru-2", "Скриптонит", "Положение", "yandex"),
            mk_track("sp-en-1", "The Weeknd", "Blinding Lights", "spotify"),
            mk_track("sp-en-2", "Radiohead", "Creep", "spotify"),
            mk_track("sp-inst-1", "Ludovico Einaudi", "Nuvole Bianche Piano", "spotify"),
            mk_track("sc-inst-2", "Chillhop", "Midnight Lofi Beat", "soundcloud"),
            explicit_inst,
        ];

        // 1) Russian filter
        let ru_ctx = WaveContext {
            mood: None,
            activity: None,
            character: None,
            genre: None,
            language: Some("Русский".to_string()),
            source: "all".to_string(),
            hide_ai: true,
            hour_of_day: 14,
        };
        let ru_out = rerank_and_diversify_candidates(
            pool.clone(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &ru_ctx,
            None,
        );
        assert_eq!(ru_out.len(), 2);
        assert!(ru_out.iter().all(|t| t.id.starts_with("ym-ru-")));

        // 2) English filter
        let en_ctx = WaveContext {
            language: Some("Английский".to_string()),
            ..ru_ctx.clone()
        };
        let en_out = rerank_and_diversify_candidates(
            pool.clone(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &en_ctx,
            None,
        );
        assert!(!en_out.is_empty());
        assert!(en_out.iter().all(|t| !t.id.starts_with("ym-ru-")));
        assert!(en_out.iter().any(|t| t.id == "sp-en-1"));
        assert!(en_out.iter().any(|t| t.id == "sp-en-2"));

        // 3) Instrumental ("Без слов") filter — excludes vocal tracks and explicit tracks
        let inst_ctx = WaveContext {
            language: Some("Без слов".to_string()),
            ..ru_ctx
        };
        let inst_out = rerank_and_diversify_candidates(
            pool,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &inst_ctx,
            None,
        );
        assert_eq!(inst_out.len(), 2);
        assert!(inst_out.iter().all(|t| !t.is_explicit));
        assert!(inst_out.iter().any(|t| t.id == "sp-inst-1"));
        assert!(inst_out.iter().any(|t| t.id == "sc-inst-2"));
    }

    #[test]
    fn targeted_genre_wave_preserves_upstream_genre_order_over_global_favorites() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        reset_taste_engine();

        // Hydrate global taste profile heavily with explicit Russian rap favorites
        let mut rap_favs = Vec::new();
        let mut fav_ids = HashSet::new();
        for (id, artist, title) in [
            ("rap-1", "PHARAOH", "Дико, например"),
            ("rap-2", "KIZARU", "Дежавю"),
            ("rap-3", "Big Baby Tape", "Гимме зе лут"),
        ] {
            let mut t = mk_track(id, artist, title, "yandex");
            t.is_explicit = true;
            t.duration_seconds = 140;
            fav_ids.insert(t.id.clone());
            rap_favs.push(t);
        }
        let mut heavy_history = Vec::new();
        for _ in 0..4 {
            heavy_history.extend(rap_favs.clone());
        }
        hydrate_taste_profile(&heavy_history, &rap_favs);

        // Upstream classical candidates first, followed by global rap favorites
        let mut classical_tracks = Vec::new();
        for (id, artist, title) in [
            ("cls-1", "Ludwig van Beethoven", "Moonlight Sonata Acoustic"),
            ("cls-2", "Wolfgang Amadeus Mozart", "Requiem"),
            ("cls-3", "Frederic Chopin", "Nocturne Op 9"),
            ("cls-4", "Antonio Vivaldi", "Four Seasons"),
        ] {
            let mut t = mk_track(id, artist, title, "yandex");
            t.is_explicit = false;
            t.duration_seconds = 320;
            classical_tracks.push(t);
        }

        let mut candidates = classical_tracks;
        candidates.extend(rap_favs);

        let ctx = WaveContext {
            mood: None,
            activity: None,
            character: None,
            genre: Some("Классика".to_string()),
            language: None,
            source: "yandex".to_string(),
            hide_ai: true,
            hour_of_day: 14,
        };
        let out = rerank_and_diversify_candidates(
            candidates,
            &fav_ids,
            &HashSet::new(),
            &HashSet::new(),
            &ctx,
            None,
        );

        assert_eq!(out.len(), 7);
        assert!(
            out.iter().take(4).all(|t| t.id.starts_with("cls-")),
            "Expected top 4 tracks to be classical genre tracks over global rap favorites, got {:?}",
            out.iter().map(|t| t.id.as_str()).collect::<Vec<_>>()
        );
        assert_eq!(out[0].id, "cls-1");
    }
}
