#[derive(Debug, Clone)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Default)]
pub struct ParsedLyrics {
    pub lines: Vec<LyricLine>,
    pub plain_lines: Vec<String>,
    pub is_synced: bool,
    pub is_instrumental: bool,
}

impl ParsedLyrics {
    pub fn from_raw(synced: Option<&str>, plain: Option<&str>, instrumental: bool) -> Self {
        if instrumental {
            return Self {
                lines: vec![],
                plain_lines: vec![],
                is_synced: false,
                is_instrumental: true,
            };
        }

        if let Some(raw) = synced {
            let parsed = parse_lrc(raw);
            if !parsed.is_empty() {
                return Self {
                    lines: parsed,
                    plain_lines: vec![],
                    is_synced: true,
                    is_instrumental: false,
                };
            }
        }

        if let Some(raw) = plain {
            let plain_lines: Vec<String> = raw
                .lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect();
            if !plain_lines.is_empty() {
                return Self {
                    lines: vec![],
                    plain_lines,
                    is_synced: false,
                    is_instrumental: false,
                };
            }
        }

        Self::default()
    }

    pub fn active_line_index(&self, position_ms: u64) -> Option<usize> {
        if !self.is_synced || self.lines.is_empty() {
            return None;
        }
        // Slight lookahead (180ms) for silky karaoke feel
        let target = position_ms.saturating_add(180);
        let mut active = None;
        for (i, line) in self.lines.iter().enumerate() {
            if line.time_ms <= target {
                active = Some(i);
            } else {
                break;
            }
        }
        active
    }

    pub fn is_empty(&self) -> bool {
        !self.is_instrumental && self.lines.is_empty() && self.plain_lines.is_empty()
    }
}

pub fn parse_lrc(raw: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut rest = trimmed;
        let mut timestamps = Vec::new();

        while rest.starts_with('[') {
            if let Some(end_idx) = rest.find(']') {
                let tag = &rest[1..end_idx];
                if let Some(ms) = parse_lrc_timestamp(tag) {
                    timestamps.push(ms);
                    rest = &rest[end_idx + 1..];
                    continue;
                }
            }
            break;
        }

        if timestamps.is_empty() {
            continue;
        }

        let text = rest.trim().to_string();
        for ts in timestamps {
            out.push(LyricLine {
                time_ms: ts,
                text: text.clone(),
            });
        }
    }

    out.sort_by_key(|l| l.time_ms);
    out
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (min_str, sec_part) = tag.split_once(':')?;
    let mins: u64 = min_str.trim().parse().ok()?;
    let (sec_str, frac_ms) = if let Some((s, f)) = sec_part.split_once('.') {
        let frac = match f.len() {
            0 => 0,
            1 => f.parse::<u64>().ok()? * 100,
            2 => f.parse::<u64>().ok()? * 10,
            _ => f[..3].parse::<u64>().ok()?,
        };
        (s, frac)
    } else if let Some((s, f)) = sec_part.split_once(':') {
        let frac = f.parse::<u64>().ok()? * 10;
        (s, frac)
    } else {
        (sec_part, 0)
    };
    let secs: u64 = sec_str.trim().parse().ok()?;
    Some(mins * 60_000 + secs * 1_000 + frac_ms)
}
