#[derive(Debug, Clone)]
pub struct LyricToken {
    pub text: String,
    pub space_after: String,
    pub start_sec: f64,
    pub end_sec: f64,
}

#[derive(Debug, Clone)]
pub struct LyricLine {
    pub time_ms: u64,
    pub time_sec: f64,
    pub end_sec: f64,
    pub text: String,
    pub tokens: Vec<LyricToken>,
    pub has_exact_word_timing: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedLyrics {
    pub lines: Vec<LyricLine>,
    pub plain_lines: Vec<String>,
    pub is_synced: bool,
    pub is_instrumental: bool,
    pub is_estimated: bool,
    pub vocal_aligned: bool,
}

impl ParsedLyrics {
    pub fn from_raw(synced: Option<&str>, plain: Option<&str>, instrumental: bool) -> Self {
        Self::from_raw_with_duration(synced, plain, instrumental, 0)
    }

    pub fn from_raw_with_duration(
        synced: Option<&str>,
        plain: Option<&str>,
        instrumental: bool,
        duration_seconds: u64,
    ) -> Self {
        if instrumental {
            return Self {
                lines: Vec::new(),
                plain_lines: Vec::new(),
                is_synced: false,
                is_instrumental: true,
                is_estimated: false,
                vocal_aligned: false,
            };
        }

        if let Some(raw) = synced {
            if !raw.trim().is_empty() {
                let parsed = parse_synced_lrc(raw, duration_seconds as f64);
                if !parsed.is_empty() {
                    return Self {
                        lines: parsed,
                        plain_lines: Vec::new(),
                        is_synced: true,
                        is_instrumental: false,
                        is_estimated: false,
                        vocal_aligned: false,
                    };
                }
            }
        }

        let fallback_plain = plain
            .filter(|s| !s.trim().is_empty())
            .or_else(|| synced.filter(|s| !s.trim().is_empty()));

        if let Some(raw_plain) = fallback_plain {
            let mut plain_lines: Vec<String> = raw_plain
                .lines()
                .map(|l| strip_lyric_watermarks(l.trim()))
                .filter(|l| !is_section_marker_line(l))
                .collect();

            if plain_lines.is_empty() {
                plain_lines = raw_plain
                    .lines()
                    .map(|l| strip_lyric_watermarks(l.trim()))
                    .filter(|l| !l.is_empty())
                    .collect();
            }

            if duration_seconds >= 20 {
                let synthesized =
                    synthesize_timed_lyrics_from_plain(raw_plain, duration_seconds as f64);
                if !synthesized.is_empty() {
                    return Self {
                        lines: synthesized,
                        plain_lines,
                        is_synced: true,
                        is_instrumental: false,
                        is_estimated: true,
                        vocal_aligned: false,
                    };
                }
            }

            if !plain_lines.is_empty() {
                return Self {
                    lines: Vec::new(),
                    plain_lines,
                    is_synced: false,
                    is_instrumental: false,
                    is_estimated: false,
                    vocal_aligned: false,
                };
            }
        }

        Self::default()
    }

    pub fn active_line_index(&self, position_ms: u64) -> Option<usize> {
        if !self.is_synced || self.lines.is_empty() {
            return None;
        }
        let target = position_ms.saturating_add(120);
        if target < self.lines[0].time_ms {
            return None;
        }

        let mut lo = 0usize;
        let mut hi = self.lines.len() - 1;
        let mut ans = None;
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            if self.lines[mid].time_ms <= target {
                ans = Some(mid);
                lo = mid + 1;
            } else {
                if mid == 0 {
                    break;
                }
                hi = mid - 1;
            }
        }
        if let Some(mut idx) = ans {
            let matched_ms = self.lines[idx].time_ms;
            while idx > 0 && matched_ms.saturating_sub(self.lines[idx - 1].time_ms) <= 10 {
                idx -= 1;
            }
            return Some(idx);
        }
        None
    }

    pub fn is_empty(&self) -> bool {
        !self.is_instrumental && self.lines.is_empty() && self.plain_lines.is_empty()
    }

    /// Exact 1:1 port of `alignLyricsWithVocalEnvelope` from `lyrics_engine.ts`:
    /// 1) Global soft onset calibration in `[-1.5s, +3.0s]` around the first lyric line,
    /// 2) Leading instrumental pause trim (up to `+0.45s`) & trailing pause trim (`+2` frames),
    /// 3) Monotonic vocal-energy CDF (`0.65 * voiced + 0.35`) mapped to prosodic word weights.
    pub fn align_with_vocal_envelope(&mut self, frames: &[u8], frame_ms: u32) {
        if self.vocal_aligned || self.is_estimated || self.lines.is_empty() || frames.len() < 10 {
            return;
        }

        let eff_frame_ms = if frame_ms == 0 { 50 } else { frame_ms };
        let frame_sec = eff_frame_ms as f64 / 1000.0;
        let n_frames = frames.len();
        let envelope_duration_sec = n_frames as f64 * frame_sec;
        let has_any_exact = self.lines.iter().any(|l| l.has_exact_word_timing);

        // Global soft onset shift calibration
        let mut global_offset_sec = 0.0_f64;
        let first_time_sec = self.lines[0].time_sec;
        if !has_any_exact && (0.4..=28.0).contains(&first_time_sec) {
            let search_from = ((first_time_sec - 1.5) / frame_sec).floor().max(0.0) as usize;
            let search_to = (((first_time_sec + 3.0) / frame_sec).ceil().max(0.0) as usize)
                .min(n_frames.saturating_sub(4));
            if search_to > search_from + 6 {
                let mut win_vals = frames[search_from..search_to].to_vec();
                win_vals.sort_unstable();
                let p25 = win_vals[(win_vals.len() as f64 * 0.25).floor() as usize] as f64;
                let p85 = win_vals[(win_vals.len() as f64 * 0.85).floor() as usize] as f64;
                let v_thresh = (p25 + (p85 - p25) * 0.38).max(24.0);

                let f_orig =
                    ((first_time_sec / frame_sec).floor().max(0.0) as usize).min(n_frames - 1);
                if (frames[f_orig] as f64) < v_thresh * 0.72 {
                    let mut best_frame: Option<usize> = None;
                    for f in search_from..search_to.saturating_sub(2) {
                        if (frames[f] as f64) >= v_thresh
                            && (frames[f + 1] as f64) >= v_thresh
                            && (frames[f + 2] as f64) >= v_thresh
                        {
                            best_frame = Some(f);
                            break;
                        }
                    }
                    if let Some(bf) = best_frame {
                        let delta = bf as f64 * frame_sec - first_time_sec;
                        if delta.abs() >= 0.25 && (-1.4..=2.8).contains(&delta) {
                            global_offset_sec = delta;
                        }
                    }
                }
            }
        }

        if global_offset_sec != 0.0 {
            for line in &mut self.lines {
                let old_start = line.time_sec;
                line.time_sec = (line.time_sec + global_offset_sec).max(0.0);
                line.time_ms = sec_to_ms(line.time_sec);
                line.end_sec = (line.end_sec + global_offset_sec).max(0.2);
                let applied = line.time_sec - old_start;
                for tok in &mut line.tokens {
                    tok.start_sec = (tok.start_sec + applied).max(0.0);
                    tok.end_sec = (tok.end_sec + applied).max(tok.start_sec + 0.08);
                }
            }
        }

        let next_times: Vec<f64> = (0..self.lines.len())
            .map(|i| {
                let cur_time = self.lines[i].time_sec;
                self.lines[i + 1..]
                    .iter()
                    .find(|nxt| nxt.time_sec > cur_time + 0.01)
                    .map(|nxt| nxt.time_sec)
                    .unwrap_or_else(|| self.lines[i].end_sec.max(envelope_duration_sec))
            })
            .collect();

        for (i, line) in self.lines.iter_mut().enumerate() {
            if line.has_exact_word_timing {
                continue;
            }
            let words: Vec<&str> = line.text.split_whitespace().collect();
            if words.is_empty() {
                continue;
            }

            let next_time = next_times[i];
            let window_start = line.time_sec.max(0.0);
            let window_end = (next_time - 0.04)
                .min(window_start + 14.0)
                .max(window_start + 0.4);

            let f_start =
                ((window_start / frame_sec).floor().max(0.0) as usize).min(n_frames - 1);
            let f_end = ((window_end / frame_sec).ceil().max(0.0) as usize)
                .min(n_frames)
                .max(f_start + 1);
            if f_end <= f_start || f_end - f_start < 4 {
                continue;
            }
            let slice_len = f_end - f_start;

            let mut local_vals = frames[f_start..f_end].to_vec();
            local_vals.sort_unstable();
            let p20 = local_vals[(local_vals.len() as f64 * 0.2).floor() as usize] as f64;
            let p85 = local_vals[(local_vals.len() as f64 * 0.85).floor() as usize] as f64;
            let threshold = (p20 + (p85 - p20) * 0.25).max(20.0);

            let (speak_weights, pause_weights) = word_prosody_weights(&words);
            let total_syllables: usize = words.iter().map(|w| count_syllables(w)).sum();
            let min_vocal_dur = ((total_syllables as f64) * 0.135)
                .min(window_end - window_start)
                .max(0.55);
            let max_vocal_dur = ((total_syllables as f64) * 0.56 + 1.25).max(min_vocal_dur + 0.6);

            // 1. Trim leading silence up to +0.45s
            let max_onset_frames =
                ((0.45 / frame_sec).ceil() as usize).min(slice_len.saturating_sub(2));
            let mut onset_frame = f_start;
            for off in 0..max_onset_frames {
                if (frames[f_start + off] as f64) >= threshold {
                    onset_frame = f_start + off;
                    break;
                }
            }

            // 2. Trim trailing instrumental gap (+2 frames tail)
            let max_end_frame =
                f_end.min(onset_frame + (max_vocal_dur / frame_sec).ceil() as usize);
            let min_end_frame =
                max_end_frame.min(onset_frame + (min_vocal_dur / frame_sec).ceil() as usize);
            let mut tail_frame = max_end_frame;
            if max_end_frame > min_end_frame {
                for f in (min_end_frame..max_end_frame).rev() {
                    if (frames[f] as f64) >= threshold {
                        tail_frame = f_end.min(f + 2);
                        break;
                    }
                }
            }
            if tail_frame < min_end_frame {
                tail_frame = min_end_frame;
            }

            // 3. Monotonic cumulative vocal-energy curve (65% vocal energy + 35% steady base)
            let active_frames = tail_frame
                .saturating_sub(onset_frame)
                .max(2)
                .min(n_frames.saturating_sub(onset_frame));
            if active_frames < 2 {
                continue;
            }

            let mut cdf = Vec::with_capacity(active_frames + 1);
            cdf.push(0.0_f64);
            for k in 0..active_frames {
                let e_val = frames[onset_frame + k] as f64;
                let voiced = if e_val >= threshold {
                    (e_val / p85.max(1.0)).max(0.35)
                } else {
                    0.14
                };
                let weight = 0.65 * voiced + 0.35;
                let prev = cdf[k];
                cdf.push(prev + weight);
            }
            let total_energy_mass = if cdf[active_frames] > 0.0 {
                cdf[active_frames]
            } else {
                active_frames as f64
            };

            let map_unit_to_sec = |norm_pos: f64| -> f64 {
                let target = norm_pos.clamp(0.0, 1.0) * total_energy_mass;
                let mut lo = 0usize;
                let mut hi = active_frames;
                while lo < hi {
                    let mid = (lo + hi) >> 1;
                    if cdf[mid] < target {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                let idx = lo.clamp(1, active_frames);
                let prev_c = cdf[idx - 1];
                let next_c = cdf[idx];
                let frac = if next_c > prev_c {
                    (target - prev_c) / (next_c - prev_c)
                } else {
                    0.0
                };
                (onset_frame as f64 + (idx - 1) as f64 + frac) * frame_sec
            };

            let sum_prosody: f64 =
                speak_weights.iter().sum::<f64>() + pause_weights.iter().sum::<f64>();
            let total_prosody = if sum_prosody > 0.0 {
                sum_prosody
            } else {
                words.len() as f64
            };

            let mut acc_unit = 0.0_f64;
            let last_w = words.len() - 1;
            let mut tokens = Vec::with_capacity(words.len());
            for (idx, word) in words.iter().enumerate() {
                let start_norm = acc_unit / total_prosody;
                acc_unit += speak_weights[idx];
                let end_norm = acc_unit / total_prosody;
                acc_unit += pause_weights[idx];

                let mapped_start = map_unit_to_sec(start_norm);
                let w_start = if idx == 0 {
                    line.time_sec.max(mapped_start)
                } else {
                    mapped_start
                };
                let w_end = map_unit_to_sec(end_norm).max(w_start + 0.08);
                tokens.push(LyricToken {
                    text: (*word).to_string(),
                    space_after: if idx < last_w {
                        " ".to_string()
                    } else {
                        String::new()
                    },
                    start_sec: w_start,
                    end_sec: w_end,
                });
            }

            if let Some(last_tok) = tokens.last() {
                line.end_sec = last_tok.end_sec;
            }
            line.tokens = tokens;
        }
        self.vocal_aligned = true;
    }
}

#[inline]
fn sec_to_ms(sec: f64) -> u64 {
    (sec.max(0.0) * 1000.0).round() as u64
}

pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    parse_synced_lrc(raw, 0.0)
}

/// Syllable counter for Cyrillic (`[аеёиоуыэюя]`) and Latin (`[aeiouy]{1,2}` + silent `-e/-es/-ed` & initial `y`).
pub fn count_syllables(word: &str) -> usize {
    const RU_VOWELS: [char; 10] = ['а', 'е', 'ё', 'и', 'о', 'у', 'ы', 'э', 'ю', 'я'];

    let clean: String = word
        .chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(|c| c.to_lowercase())
        .collect();
    if clean.is_empty() {
        return 1;
    }

    let ru_count = clean.chars().filter(|c| RU_VOWELS.contains(c)).count();
    if ru_count > 0 {
        return ru_count;
    }

    let chars: Vec<char> = clean.chars().collect();
    let is_laeiouy = |c: char| matches!(c, 'l' | 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
    let end = chars.len();
    let trimmed_end = if end >= 3
        && chars[end - 2] == 'e'
        && chars[end - 1] == 's'
        && !is_laeiouy(chars[end - 3])
    {
        end - 3
    } else if end >= 2 && chars[end - 2] == 'e' && chars[end - 1] == 'd' {
        end - 2
    } else if end >= 2 && chars[end - 1] == 'e' && !is_laeiouy(chars[end - 2]) {
        end - 2
    } else {
        end
    };

    let start = if trimmed_end > 0 && chars[0] == 'y' {
        1
    } else {
        0
    };

    let is_en_vowel = |c: char| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
    let mut clusters = 0usize;
    let mut idx = start;
    while idx < trimmed_end {
        if is_en_vowel(chars[idx]) {
            clusters += 1;
            while idx < trimmed_end && is_en_vowel(chars[idx]) {
                idx += 1;
            }
        } else {
            idx += 1;
        }
    }

    clusters.max(1)
}

fn word_prosody_weights(words: &[&str]) -> (Vec<f64>, Vec<f64>) {
    let mut speak_weights = Vec::with_capacity(words.len());
    let mut pause_weights = Vec::with_capacity(words.len());

    for (i, w) in words.iter().enumerate() {
        let syl = count_syllables(w) as f64;
        let clean_len = w
            .chars()
            .filter(|c| c.is_alphabetic() || c.is_numeric())
            .count() as f64;
        let speak = (syl * 1.15 + clean_len * 0.14).max(0.85);
        let mut pause = 0.0;
        if i + 1 < words.len() {
            if w.ends_with(&['.', '!', '?', '…'][..]) {
                pause = 0.72;
            } else if w.ends_with(&[',', ';', ':'][..]) {
                pause = 0.42;
            } else if w.ends_with(&['—', '–', '-'][..]) || *w == "—" || *w == "-" {
                pause = 0.35;
            }
        }
        speak_weights.push(speak);
        pause_weights.push(pause);
    }

    (speak_weights, pause_weights)
}

fn distribute_tokens_across_window(text: &str, start_sec: f64, end_sec: f64) -> Vec<LyricToken> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }

    let total_span = (end_sec - start_sec).max(0.35);
    let (speak_weights, pause_weights) = word_prosody_weights(&words);
    let sum_units: f64 = speak_weights.iter().sum::<f64>() + pause_weights.iter().sum::<f64>();
    let total_units = if sum_units > 0.0 {
        sum_units
    } else {
        words.len() as f64
    };

    let mut cursor = start_sec;
    let last_idx = words.len() - 1;
    words
        .iter()
        .enumerate()
        .map(|(idx, word)| {
            let speak_dur = (speak_weights[idx] / total_units) * total_span;
            let pause_dur = (pause_weights[idx] / total_units) * total_span;
            let w_start = cursor;
            let w_end = if idx == last_idx {
                start_sec + total_span
            } else {
                (cursor + speak_dur).max(w_start + 0.08)
            };
            cursor = if idx == last_idx {
                start_sec + total_span
            } else {
                w_end + pause_dur
            };
            LyricToken {
                text: (*word).to_string(),
                space_after: if idx < last_idx {
                    " ".to_string()
                } else {
                    String::new()
                },
                start_sec: w_start,
                end_sec: w_end,
            }
        })
        .collect()
}

/// Parses `(\d{1,3}):(\d{2})(?:[:.](\d{1,3}))?` into seconds (`f64`).
fn parse_time_tag_inner(inner: &str) -> Option<f64> {
    let (min_str, rest) = inner.split_once(':')?;
    if !(1..=3).contains(&min_str.len()) || !min_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let min: u64 = min_str.parse().ok()?;

    let (sec_str, ms) = if let Some(sep_idx) = rest.find(|c| c == '.' || c == ':') {
        let s = &rest[..sep_idx];
        let f = &rest[sep_idx + 1..];
        if s.len() != 2
            || !s.bytes().all(|b| b.is_ascii_digit())
            || !(1..=3).contains(&f.len())
            || !f.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let frac: u64 = f.parse().ok()?;
        let frac_ms = match f.len() {
            1 => frac * 100,
            2 => frac * 10,
            _ => frac,
        };
        (s, frac_ms)
    } else {
        if rest.len() != 2 || !rest.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        (rest, 0)
    };

    let sec: u64 = sec_str.parse().ok()?;
    Some(min as f64 * 60.0 + sec as f64 + ms as f64 / 1000.0)
}

fn find_delimited_time_tags(s: &str, open_byte: u8, close_byte: u8) -> Vec<(usize, usize, f64)> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < bytes.len() {
        if bytes[pos] == open_byte {
            let mut end = pos + 1;
            while end < bytes.len() && bytes[end] != close_byte && bytes[end] != open_byte {
                end += 1;
            }
            if end < bytes.len() && bytes[end] == close_byte {
                if let Some(ts) = parse_time_tag_inner(&s[pos + 1..end]) {
                    out.push((pos, end + 1, ts));
                    pos = end + 1;
                    continue;
                }
            }
        }
        pos += 1;
    }
    out
}

fn parse_offset_tag(trimmed: &str) -> Option<i64> {
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return None;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    if inner.len() < 7 || !inner.is_char_boundary(7) || !inner[..7].eq_ignore_ascii_case("offset:")
    {
        return None;
    }
    let num_str = inner[7..].trim();
    if num_str.is_empty() {
        return None;
    }
    let digits = num_str
        .strip_prefix('+')
        .or_else(|| num_str.strip_prefix('-'))
        .unwrap_or(num_str);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    num_str.parse::<i64>().ok()
}

fn is_meta_tag_line(trimmed: &str) -> bool {
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return false;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    if inner.contains(']') {
        return false;
    }
    let Some((key, _)) = inner.split_once(':') else {
        return false;
    };
    matches!(
        key.to_ascii_lowercase().as_str(),
        "ti" | "ar" | "al" | "au" | "lr" | "by" | "length" | "re" | "ve" | "tool" | "id"
    )
}

fn strip_angle_time_tags(s: &str) -> String {
    let tags = find_delimited_time_tags(s, b'<', b'>');
    if tags.is_empty() {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut cursor = 0usize;
    for (start, end, _) in tags {
        if start > cursor {
            out.push_str(&s[cursor..start]);
        }
        cursor = end;
    }
    if cursor < s.len() {
        out.push_str(&s[cursor..]);
    }
    out
}

/// Removes watermark domains matching `\[?\(?\s*(?:www\.)?[\w-]+\.(?:ru|net|me|com|org|fm)\s*\)?\]?`
/// when the host contains `muzmo|drivemusic|uzden|mp3cut|zaycev|lyrsense|text-?pesni|amalgama|genius`.
fn strip_lyric_watermarks(text: &str) -> String {
    const TLDS: [&str; 6] = ["com", "net", "org", "ru", "me", "fm"];
    const WATERMARKS: [&str; 10] = [
        "muzmo",
        "drivemusic",
        "uzden",
        "mp3cut",
        "zaycev",
        "lyrsense",
        "text-pesni",
        "textpesni",
        "amalgama",
        "genius",
    ];

    let bytes = text.as_bytes();
    let mut removals: Vec<(usize, usize)> = Vec::new();
    let is_host_byte = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';

    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'.' {
            let after_dot = &text[i + 1..];
            let mut matched_tld_len = None;
            for tld in TLDS {
                if after_dot.len() >= tld.len()
                    && after_dot.is_char_boundary(tld.len())
                    && after_dot[..tld.len()].eq_ignore_ascii_case(tld)
                {
                    let boundary_ok = if after_dot.len() == tld.len() {
                        true
                    } else {
                        !is_host_byte(after_dot.as_bytes()[tld.len()])
                    };
                    if boundary_ok {
                        matched_tld_len = Some(tld.len());
                        break;
                    }
                }
            }

            if let Some(tld_len) = matched_tld_len {
                let mut host_start = i;
                while host_start > 0 && is_host_byte(bytes[host_start - 1]) {
                    host_start -= 1;
                }

                if host_start < i {
                    let host_lower = text[host_start..i].to_ascii_lowercase();
                    if WATERMARKS.iter().any(|wm| host_lower.contains(wm)) {
                        let domain_start = if host_start >= 4
                            && text.is_char_boundary(host_start - 4)
                            && text[host_start - 4..host_start].eq_ignore_ascii_case("www.")
                        {
                            host_start - 4
                        } else {
                            host_start
                        };

                        let mut span_start = domain_start;
                        while span_start > 0 && bytes[span_start - 1].is_ascii_whitespace() {
                            span_start -= 1;
                        }
                        if span_start > 0 && bytes[span_start - 1] == b'(' {
                            span_start -= 1;
                        }
                        while span_start > 0 && bytes[span_start - 1].is_ascii_whitespace() {
                            span_start -= 1;
                        }
                        if span_start > 0 && bytes[span_start - 1] == b'[' {
                            span_start -= 1;
                        }

                        let mut span_end = i + 1 + tld_len;
                        while span_end < bytes.len() && bytes[span_end].is_ascii_whitespace() {
                            span_end += 1;
                        }
                        if span_end < bytes.len() && bytes[span_end] == b')' {
                            span_end += 1;
                        }
                        while span_end < bytes.len() && bytes[span_end].is_ascii_whitespace() {
                            span_end += 1;
                        }
                        if span_end < bytes.len() && bytes[span_end] == b']' {
                            span_end += 1;
                        }

                        if removals.last().map(|&(_, pe)| span_start >= pe).unwrap_or(true) {
                            removals.push((span_start, span_end));
                            i = span_end;
                            continue;
                        }
                    }
                }
            }
        }
        i += 1;
    }

    if removals.is_empty() {
        return text.trim().to_string();
    }

    let mut out = String::with_capacity(text.len());
    let mut cursor = 0usize;
    for (s, e) in removals {
        if s > cursor {
            out.push_str(&text[cursor..s]);
        }
        cursor = e;
    }
    if cursor < text.len() {
        out.push_str(&text[cursor..]);
    }
    out.trim().to_string()
}

#[derive(Debug, Clone)]
struct RawInlineToken {
    text: String,
    space_after: bool,
    start_sec: f64,
}

fn parse_inline_word_tokens(
    raw_body: &str,
    raw_line_start_sec: f64,
) -> Option<(String, Vec<RawInlineToken>)> {
    let matches = find_delimited_time_tags(raw_body, b'<', b'>');
    if matches.is_empty() {
        return None;
    }

    let mut raw_tokens: Vec<RawInlineToken> = Vec::new();
    let prefix = &raw_body[..matches[0].0];
    let prefix_clean = strip_lyric_watermarks(prefix.trim());
    if !prefix_clean.is_empty() {
        let next_seg_leading_ws = raw_body[matches[0].1..].starts_with(char::is_whitespace);
        raw_tokens.push(RawInlineToken {
            text: prefix_clean,
            space_after: prefix.ends_with(char::is_whitespace) || next_seg_leading_ws,
            start_sec: raw_line_start_sec,
        });
    }

    for i in 0..matches.len() {
        let seg_start = matches[i].1;
        let seg_end = if i + 1 < matches.len() {
            matches[i + 1].0
        } else {
            raw_body.len()
        };
        let seg = &raw_body[seg_start..seg_end];
        let trimmed = strip_lyric_watermarks(seg.trim());
        if trimmed.is_empty() {
            continue;
        }

        let ts = matches[i].2.max(raw_line_start_sec);
        let next_leading_ws = if i + 1 < matches.len() {
            raw_body[matches[i + 1].1..].starts_with(char::is_whitespace)
        } else {
            false
        };
        let has_trailing_space = seg.ends_with(char::is_whitespace) || next_leading_ws;

        let sub_words: Vec<&str> = trimmed.split_whitespace().collect();
        if sub_words.len() <= 1 {
            raw_tokens.push(RawInlineToken {
                text: trimmed,
                space_after: has_trailing_space,
                start_sec: ts,
            });
        } else {
            let next_ts = if i + 1 < matches.len() {
                matches[i + 1].2.max(ts + 0.15)
            } else {
                ts + (sub_words.len() as f64 * 0.28).max(0.45)
            };
            let seg_duration = (next_ts - ts).max(0.15);
            let total_chars: usize = sub_words.iter().map(|sw| sw.chars().count().max(1)).sum();
            let mut acc_chars = 0usize;
            for (sub_idx, sw) in sub_words.iter().enumerate() {
                let word_start = ts + (acc_chars as f64 / total_chars as f64) * seg_duration;
                acc_chars += sw.chars().count().max(1);
                raw_tokens.push(RawInlineToken {
                    text: (*sw).to_string(),
                    space_after: if sub_idx + 1 < sub_words.len() {
                        true
                    } else {
                        has_trailing_space
                    },
                    start_sec: word_start,
                });
            }
        }
    }

    if raw_tokens.is_empty() {
        return None;
    }

    let mut plain_text = String::new();
    let last_idx = raw_tokens.len() - 1;
    for (idx, t) in raw_tokens.iter().enumerate() {
        plain_text.push_str(&t.text);
        if t.space_after && idx < last_idx {
            plain_text.push(' ');
        }
    }
    Some((plain_text.trim().to_string(), raw_tokens))
}

pub fn parse_synced_lrc(lrc: &str, duration_sec: f64) -> Vec<LyricLine> {
    #[derive(Clone)]
    struct RawParsedLine {
        time_sec: f64,
        text: String,
        inline_tokens: Option<Vec<RawInlineToken>>,
    }

    let all_lines: Vec<&str> = lrc.lines().collect();
    let mut offset_sec = 0.0_f64;

    // Pre-scan [offset: +/-ms] even if placed at the bottom of the LRC file
    for raw_line in &all_lines {
        if let Some(ms) = parse_offset_tag(raw_line.trim()) {
            offset_sec = ms as f64 / 1000.0;
        }
    }

    let mut raw_lines: Vec<RawParsedLine> = Vec::new();

    for raw_line in &all_lines {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if parse_offset_tag(trimmed).is_some() || is_meta_tag_line(trimmed) {
            continue;
        }

        let tags = find_delimited_time_tags(trimmed, b'[', b']');
        if tags.is_empty() {
            continue;
        }

        let text_start = tags.last().map(|t| t.1).unwrap_or(0);
        let raw_body = &trimmed[text_start..];
        let without_inline = strip_angle_time_tags(raw_body);
        if without_inline.trim().is_empty() {
            // Empty timestamped line = end-of-phrase / instrumental gap boundary
            for &(_, _, raw_ts) in &tags {
                let t = (raw_ts - offset_sec).max(0.0);
                raw_lines.push(RawParsedLine {
                    time_sec: t,
                    text: String::new(),
                    inline_tokens: None,
                });
            }
            continue;
        }

        let plain_check = strip_lyric_watermarks(&without_inline);
        if plain_check.is_empty() {
            // Pure watermark spam line — discard completely
            continue;
        }

        let base_inline = parse_inline_word_tokens(raw_body, tags[0].2);

        for &(_, _, raw_ts) in &tags {
            let shift = raw_ts - tags[0].2;
            let time_sec = (raw_ts - offset_sec).max(0.0);
            let (text, shifted_tokens) = match &base_inline {
                Some((p_text, toks)) => {
                    let shifted = toks
                        .iter()
                        .map(|tok| RawInlineToken {
                            text: tok.text.clone(),
                            space_after: tok.space_after,
                            start_sec: (tok.start_sec + shift - offset_sec).max(time_sec),
                        })
                        .collect();
                    (p_text.clone(), Some(shifted))
                }
                None => (plain_check.clone(), None),
            };
            raw_lines.push(RawParsedLine {
                time_sec,
                text,
                inline_tokens: shifted_tokens,
            });
        }
    }

    raw_lines.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));

    let mut out = Vec::with_capacity(raw_lines.len());
    for (i, line) in raw_lines.iter().enumerate() {
        if line.text.is_empty() {
            continue;
        }

        let next_time = raw_lines[i + 1..]
            .iter()
            .find(|nxt| nxt.time_sec > line.time_sec + 0.01)
            .map(|nxt| nxt.time_sec)
            .unwrap_or_else(|| {
                let fallback = if duration_sec > line.time_sec {
                    duration_sec
                } else {
                    line.time_sec + 4.5
                };
                fallback.max(line.time_sec + 4.5)
            });
        let raw_gap = (next_time - line.time_sec).max(0.45);
        let time_ms = sec_to_ms(line.time_sec);

        if let Some(ref inline_arr) = line.inline_tokens {
            if !inline_arr.is_empty() {
                let last_start = inline_arr.last().map(|t| t.start_sec).unwrap_or(line.time_sec);
                let phrase_end = if raw_gap > 7.0 {
                    (next_time - 0.15).min((last_start + 0.65).max(line.time_sec + 4.5))
                } else {
                    next_time
                };

                let last_t_idx = inline_arr.len() - 1;
                let tokens: Vec<LyricToken> = inline_arr
                    .iter()
                    .enumerate()
                    .map(|(t_idx, tok)| {
                        let next_tok_start = if t_idx < last_t_idx {
                            inline_arr[t_idx + 1].start_sec
                        } else {
                            phrase_end
                        };
                        let clean_len = tok
                            .text
                            .chars()
                            .filter(|c| c.is_alphabetic() || c.is_numeric())
                            .count() as f64;
                        let est_word_dur = (clean_len * 0.085 + 0.16).max(0.22);
                        let w_end = if t_idx < last_t_idx {
                            (tok.start_sec + 0.1).max(next_tok_start)
                        } else {
                            (tok.start_sec + 0.18)
                                .max(next_tok_start)
                                .min(tok.start_sec + est_word_dur + 0.45)
                        };
                        let has_space = t_idx < last_t_idx && tok.space_after;
                        LyricToken {
                            text: tok.text.clone(),
                            space_after: if has_space {
                                " ".to_string()
                            } else {
                                String::new()
                            },
                            start_sec: tok.start_sec,
                            end_sec: w_end,
                        }
                    })
                    .collect();

                let end_sec = tokens
                    .last()
                    .map(|t| t.end_sec)
                    .unwrap_or(line.time_sec + raw_gap);

                out.push(LyricLine {
                    time_ms,
                    time_sec: line.time_sec,
                    end_sec,
                    text: line.text.clone(),
                    tokens,
                    has_exact_word_timing: true,
                });
                continue;
            }
        }

        let non_space_chars = line.text.chars().filter(|c| !c.is_whitespace()).count() as f64;
        let word_count = line.text.split_whitespace().count() as f64;
        let estimated_phrase_dur = (non_space_chars * 0.075 + word_count * 0.14).max(1.6);
        let active_end = if raw_gap > 6.5 {
            line.time_sec + (raw_gap - 0.25).min(estimated_phrase_dur)
        } else {
            line.time_sec + (raw_gap - 0.08).max(0.45)
        };

        let tokens = distribute_tokens_across_window(&line.text, line.time_sec, active_end);
        out.push(LyricLine {
            time_ms,
            time_sec: line.time_sec,
            end_sec: active_end,
            text: line.text.clone(),
            tokens,
            has_exact_word_timing: false,
        });
    }

    out
}

fn is_section_marker_line(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return true;
    }
    if t.starts_with('[') && t.ends_with(']') {
        let inner = &t[1..t.len() - 1];
        let char_len = inner.chars().count();
        if (1..=40).contains(&char_len) && !inner.contains(']') {
            return true;
        }
    }
    false
}

pub fn synthesize_timed_lyrics_from_plain(plain: &str, duration_sec: f64) -> Vec<LyricLine> {
    let clean_lines: Vec<String> = plain
        .lines()
        .map(|l| strip_lyric_watermarks(l.trim()))
        .filter(|l| !is_section_marker_line(l))
        .collect();

    if clean_lines.is_empty() {
        return Vec::new();
    }

    let total_dur = if duration_sec > 10.0 {
        duration_sec
    } else {
        (clean_lines.len() as f64 * 3.2).max(40.0)
    };
    let intro_offset = (total_dur * 0.05).min(6.0);
    let outro_end = (total_dur - (total_dur * 0.06).min(5.0)).max(intro_offset + 8.0);
    let usable_span = (outro_end - intro_offset).max(6.0);

    let weights: Vec<f64> = clean_lines
        .iter()
        .map(|l| {
            let chars = l.chars().filter(|c| !c.is_whitespace()).count();
            (chars + 4).max(6) as f64
        })
        .collect();
    let sum_w: f64 = weights.iter().sum();
    let total_weight = if sum_w > 0.0 {
        sum_w
    } else {
        clean_lines.len() as f64
    };

    let mut cursor = intro_offset;
    clean_lines
        .into_iter()
        .enumerate()
        .map(|(idx, text)| {
            let span = (weights[idx] / total_weight) * usable_span;
            let start_sec = cursor;
            let end_sec = start_sec + (span * 0.92).max(0.9);
            cursor += span;
            let tokens = distribute_tokens_across_window(&text, start_sec, end_sec);
            LyricLine {
                time_ms: sec_to_ms(start_sec),
                time_sec: start_sec,
                end_sec,
                text,
                tokens,
                has_exact_word_timing: false,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_lrc_offsets_boundaries_and_watermarks() {
        let raw = "\
[ti:Test Song]
[ar:Abyss Artist]
[offset:+500]
[00:01.00] (www.muzmo.ru)
[00:02.50][00:12.50] Ночь и тишина [zaycev.net]
[00:05.00]
[00:10:20] You're a genius";

        let parsed = ParsedLyrics::from_raw_with_duration(Some(raw), None, false, 30);
        assert!(parsed.is_synced);
        assert!(!parsed.is_estimated);
        assert_eq!(parsed.lines.len(), 3);

        // [00:02.50] minus +500ms offset => 2.00s (2000ms), watermark stripped, [00:05.00] empty boundary => next_time = 4.5s
        assert_eq!(parsed.lines[0].time_ms, 2000);
        assert_eq!(parsed.lines[0].text, "Ночь и тишина");
        assert!(parsed.lines[0].end_sec <= 4.5);

        // [00:10:20] => 10.20s minus 0.50s => 9.70s; "genius" without domain TLD is preserved!
        assert_eq!(parsed.lines[1].time_ms, 9700);
        assert_eq!(parsed.lines[1].text, "You're a genius");

        // Second multi-timestamp [00:12.50] minus 0.50s => 12.00s
        assert_eq!(parsed.lines[2].time_ms, 12000);
        assert_eq!(parsed.lines[2].text, "Ночь и тишина");
        assert_eq!(parsed.active_line_index(1950), Some(0)); // 1950 + 120ms lookahead >= 2000
    }

    #[test]
    fn parses_enhanced_lrc_inline_word_timings() {
        let raw = "\
[00:10.00][00:30.00] <00:10.10>Сияет <00:10.80>далёкий луч <00:12.00>света
[00:22.00] Конец";

        let lines = parse_synced_lrc(raw, 45.0);
        assert_eq!(lines.len(), 3);
        let first = &lines[0];
        assert!(first.has_exact_word_timing);
        assert_eq!(first.text, "Сияет далёкий луч света");
        assert_eq!(first.tokens.len(), 4);
        assert!((first.tokens[0].start_sec - 10.10).abs() < 1e-6);
        assert_eq!(first.tokens[0].space_after, " ");
        assert_eq!(first.tokens[3].space_after, "");
        // Long gap (12s > 7s) caps final word duration instead of stretching to 22s
        assert!(first.tokens[3].end_sec < 14.0);

        // Multi-timestamp repetition at 30.00s shifts inline tokens by +20.0s
        let rep = &lines[2];
        assert!((rep.tokens[0].start_sec - 30.10).abs() < 1e-6);
        assert!(rep.tokens[2].start_sec > rep.tokens[1].start_sec);
    }

    #[test]
    fn counts_cyrillic_and_latin_prosodic_syllables_and_pauses() {
        assert_eq!(count_syllables("тишина"), 3);
        assert_eq!(count_syllables("красивая"), 4);
        assert_eq!(count_syllables("make"), 1);
        assert_eq!(count_syllables("table"), 2);
        assert_eq!(count_syllables("baked"), 1);
        assert_eq!(count_syllables("beautiful"), 3);

        let raw = "[00:05.00] Стой. Не спеши, дыши";
        let lines = parse_synced_lrc(raw, 12.0);
        assert_eq!(lines.len(), 1);
        let toks = &lines[0].tokens;
        assert_eq!(toks.len(), 4);
        // Punctuation pause after "Стой." creates a longer gap than comma after "спеши,", and no gap after "Не"
        let pause_after_period = toks[1].start_sec - toks[0].end_sec;
        let pause_after_plain = toks[2].start_sec - toks[1].end_sec;
        let pause_after_comma = toks[3].start_sec - toks[2].end_sec;
        assert!(pause_after_period > 0.10);
        assert!(pause_after_period > pause_after_comma);
        assert!(pause_after_comma > 0.05);
        assert!(pause_after_plain.abs() < 1e-6);
    }

    #[test]
    fn synthesizes_estimated_lyrics_and_aligns_vocal_envelope() {
        let plain = "[Verse 1]\nПервая строка в темноте\n[Chorus]\nВторая строка звучит громче";
        let parsed = ParsedLyrics::from_raw_with_duration(None, Some(plain), false, 60);
        assert!(parsed.is_synced);
        assert!(parsed.is_estimated);
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.plain_lines.len(), 2);
        assert!((parsed.lines[0].time_sec - 3.0).abs() < 1e-6);

        // Vocal envelope test: LRC line tagged at 2.00s, actual vocal onset starts at 2.60s (frame 52 @ 50ms)
        let mut env_lyrics =
            ParsedLyrics::from_raw_with_duration(Some("[00:02.00] Голос в ночи звучит"), None, false, 10);
        let mut frames = vec![4u8; 200]; // 10.0s @ 50ms
        for f in &mut frames[52..96] {
            *f = 180;
        }
        env_lyrics.align_with_vocal_envelope(&frames, 50);
        assert!(env_lyrics.vocal_aligned);
        assert!((env_lyrics.lines[0].time_sec - 2.60).abs() < 0.06);
        assert!(env_lyrics.lines[0].end_sec <= 5.0);
        assert!(env_lyrics.lines[0].tokens[0].start_sec >= 2.59);
    }

    #[test]
    fn vocal_alignment_is_idempotent_and_skips_estimated_lyrics() {
        // 1. Estimated lyrics must not be aligned
        let plain = "Первая строка\nВторая строка";
        let mut estimated = ParsedLyrics::from_raw_with_duration(None, Some(plain), false, 60);
        assert!(estimated.is_estimated);
        assert!(!estimated.vocal_aligned);
        let before_est = estimated.lines[0].time_sec;
        let mut frames = vec![4u8; 200];
        for f in &mut frames[60..120] {
            *f = 190;
        }
        estimated.align_with_vocal_envelope(&frames, 50);
        assert!(!estimated.vocal_aligned);
        assert!((estimated.lines[0].time_sec - before_est).abs() < 1e-9);

        // 2. Synced lyrics align once, and a second call with a shifted envelope is a no-op
        let mut synced = ParsedLyrics::from_raw_with_duration(
            Some("[00:02.00] Голос в ночи звучит"),
            None,
            false,
            10,
        );
        assert!(!synced.vocal_aligned);
        let mut frames1 = vec![4u8; 200];
        for f in &mut frames1[52..96] {
            *f = 180;
        }
        synced.align_with_vocal_envelope(&frames1, 50);
        assert!(synced.vocal_aligned);
        let aligned_time = synced.lines[0].time_sec;
        let aligned_end = synced.lines[0].end_sec;
        let aligned_tok_starts: Vec<f64> =
            synced.lines[0].tokens.iter().map(|t| t.start_sec).collect();

        // Second envelope has vocal onset shifted much later (frame 80 = 4.0s)
        let mut frames2 = vec![4u8; 200];
        for f in &mut frames2[80..130] {
            *f = 200;
        }
        synced.align_with_vocal_envelope(&frames2, 50);
        assert!(synced.vocal_aligned);
        assert!((synced.lines[0].time_sec - aligned_time).abs() < 1e-9);
        assert!((synced.lines[0].end_sec - aligned_end).abs() < 1e-9);
        let after_tok_starts: Vec<f64> =
            synced.lines[0].tokens.iter().map(|t| t.start_sec).collect();
        assert_eq!(aligned_tok_starts, after_tok_starts);
    }

    #[test]
    fn offset_multi_timestamp_inline_words_use_unclamped_raw_shift() {
        // [offset:+5000] causes the first tag [00:02.00] to clamp to 0.0s,
        // but the second tag [00:22.00] (17.0s after offset) must still shift inline words
        // by raw_ts - tags[0].2 = +20.0s, landing at 17.50s and 18.50s.
        let raw = "\
[offset:+5000]
[00:02.00][00:22.00] <00:02.50>Привет <00:03.50>мир
[00:30.00] Финал";

        let lines = parse_synced_lrc(raw, 40.0);
        assert_eq!(lines.len(), 3);

        // First occurrence clamped to 0.0s
        assert!((lines[0].time_sec - 0.0).abs() < 1e-6);
        assert!((lines[0].tokens[0].start_sec - 0.0).abs() < 1e-6);

        // Second occurrence at 22.0 - 5.0 = 17.0s, words at 17.5s and 18.5s
        assert!((lines[1].time_sec - 17.0).abs() < 1e-6);
        assert!((lines[1].tokens[0].start_sec - 17.5).abs() < 1e-6);
        assert!((lines[1].tokens[1].start_sec - 18.5).abs() < 1e-6);
    }

    #[test]
    fn dual_language_same_timestamp_lines_preserve_duration_and_stable_active_index() {
        let raw = "\
[00:10.00] Hello world from the sky
[00:10.00] Привет мир с небес
[00:14.00] Next line";

        let parsed = ParsedLyrics::from_raw_with_duration(Some(raw), None, false, 30);
        assert_eq!(parsed.lines.len(), 3);
        // Neither line in the dual-language pair should be compressed to 0.45s
        assert!(parsed.lines[0].end_sec > 13.0);
        assert!(parsed.lines[1].end_sec > 13.0);

        // active_line_index stays stably on the primary (first) line of the same-timestamp group
        assert_eq!(parsed.active_line_index(10_000), Some(0));
        assert_eq!(parsed.active_line_index(12_000), Some(0));
        assert_eq!(parsed.active_line_index(14_000), Some(2));
    }
}
