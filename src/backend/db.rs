use std::fs;
use std::path::Path;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use crate::models::{PlaylistItem, TrackItem};

pub fn contains_explicit_text(text: &str) -> bool {
    let lower = text.to_lowercase().replace('ё', "е");
    if lower.is_empty() {
        return false;
    }

    // Embedded Russian stems that rarely/never appear in clean words (handles CamelCase/joined titles like "БытьРомантикомАхуено")
    const RU_EMBEDDED: &[&str] = &[
        "ахуе", "охуе", "хуйн", "хуев", "хуя", "пизд", "блят", "бляд",
        "ебан", "ебну", "ебат", "еблан", "нахуй", "похуй", "залуп",
        "гандон", "гондон", "пидор", "пидар", "долбоеб", "уебищ", "уебк",
    ];
    if RU_EMBEDDED.iter().any(|stem| lower.contains(stem)) {
        return true;
    }

    // Token-level check for Russian & English profanity
    for token in lower.split(|c: char| !c.is_alphanumeric()) {
        if token.is_empty() {
            continue;
        }
        const RU_EXACT: &[&str] = &[
            "хуй", "хуи", "бля", "сука", "суки", "сучке", "сучку", "сучка",
            "епт", "епта", "пох", "нах", "мудак", "мудил", "шлюх", "шлюха",
            "шлюхи", "поебать", "заеба", "выеба", "доеба", "разьеб", "разъеб",
            "отъеб", "съеб", "наеб", "pox", "epta", "nahui", "pohui",
            "pizd", "pizdec", "blyat", "blyad", "ebat", "eblan", "suka",
            "huy", "hui", "ahuen", "ohuen",
        ];
        if RU_EXACT.contains(&token)
            || token.starts_with("ебал")
            || token.starts_with("ебут")
            || token.starts_with("ебем")
            || token.starts_with("ебеш")
            || token.starts_with("заеб")
            || token.starts_with("выеб")
            || token.starts_with("доеб")
            || token.starts_with("поеб")
            || token.starts_with("наеб")
            || token.starts_with("хуй")
            || token.starts_with("сучк")
            || token.starts_with("мудак")
            || token.starts_with("мудил")
        {
            return true;
        }

        const EN_PREFIXES: &[&str] = &[
            "fuck", "shit", "bitch", "nigg", "cunt", "asshole", "motherfuck",
            "dickhead", "bullshit", "faggot", "whore", "bastard", "cocksuck",
        ];
        const EN_EXACT: &[&str] = &["pussy", "pussies", "slut", "sluts", "dick", "dicks"];
        if EN_EXACT.contains(&token) || EN_PREFIXES.iter().any(|p| token.starts_with(p)) {
            return true;
        }
    }

    false
}

pub fn mark_track_explicit(conn: &Connection, track_id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE tracks SET is_explicit = 1 WHERE id = ?1 AND is_explicit = 0",
        params![track_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn backfill_explicit_from_local_data(conn: &Connection) -> Result<(), String> {
    let mut to_mark: Vec<String> = Vec::new();
    if let Ok(mut stmt) = conn.prepare("SELECT id, title FROM tracks WHERE is_explicit = 0") {
        if let Ok(rows) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for item in rows.flatten() {
                if contains_explicit_text(&item.1) {
                    to_mark.push(item.0);
                }
            }
        }
    }
    if let Ok(mut stmt) = conn.prepare(
        "SELECT t.id, lc.synced_lyrics, lc.plain_lyrics
         FROM tracks t
         JOIN lyrics_cache lc ON lc.track_key = ('v2:id:' || t.id)
         WHERE t.is_explicit = 0",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        }) {
            for (id, synced, plain) in rows.flatten() {
                let is_exp = synced.as_deref().map(contains_explicit_text).unwrap_or(false)
                    || plain.as_deref().map(contains_explicit_text).unwrap_or(false);
                if is_exp {
                    to_mark.push(id);
                }
            }
        }
    }
    if !to_mark.is_empty() && conn.execute_batch("SAVEPOINT backfill_exp_sp").is_ok() {
        for id in to_mark {
            let _ = mark_track_explicit(conn, &id);
        }
        let _ = conn.execute_batch("RELEASE SAVEPOINT backfill_exp_sp");
    }
    Ok(())
}

pub fn mark_tracks_explicit_checked(conn: &Connection, track_ids: &[String]) -> Result<(), String> {
    if track_ids.is_empty() {
        return Ok(());
    }
    conn.execute_batch("SAVEPOINT mark_exp_checked_sp")
        .map_err(|e| e.to_string())?;
    let mut stmt = match conn.prepare_cached("UPDATE tracks SET explicit_checked = 1 WHERE id = ?1") {
        Ok(s) => s,
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK TO SAVEPOINT mark_exp_checked_sp; RELEASE SAVEPOINT mark_exp_checked_sp");
            return Err(e.to_string());
        }
    };
    for id in track_ids {
        let _ = stmt.execute(params![id]);
    }
    drop(stmt);
    conn.execute_batch("RELEASE SAVEPOINT mark_exp_checked_sp")
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn get_unchecked_yandex_raw_ids(conn: &Connection, limit: usize) -> Result<Vec<(String, String)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, audio_url FROM tracks
             WHERE source_type = 'yandex' AND is_explicit = 0 AND explicit_checked = 0
             LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![limit as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows.flatten() {
        let raw_id = row
            .1
            .strip_prefix("ym://")
            .or_else(|| row.0.strip_prefix("ym-"))
            .unwrap_or("")
            .trim()
            .to_string();
        if !raw_id.is_empty() && raw_id.chars().all(|c| c.is_ascii_digit()) {
            out.push((row.0, raw_id));
        }
    }
    Ok(out)
}

pub fn get_explicit_track_ids(conn: &Connection) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare("SELECT id FROM tracks WHERE is_explicit = 1")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows.flatten() {
        out.push(r);
    }
    Ok(out)
}

pub fn now_unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn map_track_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TrackItem> {
    let is_fav = row.get::<_, i64>(8)? != 0;
    let fav_at: Option<i64> = row.get(9)?;
    let artist_id: Option<String> = row.get(10)?;
    let origin_source: Option<String> = row.get(11)?;
    let is_explicit: bool = row.get::<_, i64>(12).unwrap_or(0) != 0;
    Ok(TrackItem {
        id: row.get(0)?,
        title: row.get(1)?,
        artist: row.get(2)?,
        album: row.get(3)?,
        duration_seconds: row.get::<_, i64>(4)?.max(0) as u64,
        source_type: row.get(5)?,
        audio_url: row.get(6)?,
        cover_url: row.get(7)?,
        is_favorite: is_fav,
        favorited_at: if is_fav { fav_at } else { None },
        artist_id,
        origin_source,
        is_explicit,
    })
}

pub fn init_database_at(app_dir: &Path) -> Result<Connection, String> {
    fs::create_dir_all(app_dir).map_err(|e| e.to_string())?;
    let db_path = app_dir.join("abyss_music.db");
    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;

    conn.busy_timeout(std::time::Duration::from_secs(5))
        .map_err(|e| e.to_string())?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA temp_store = MEMORY;
        PRAGMA foreign_keys = ON;
        CREATE TABLE IF NOT EXISTS tracks (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            artist TEXT NOT NULL,
            album TEXT NOT NULL,
            duration_seconds INTEGER NOT NULL,
            source_type TEXT NOT NULL,
            audio_url TEXT NOT NULL UNIQUE,
            cover_url TEXT,
            is_favorite INTEGER NOT NULL DEFAULT 0,
            play_count INTEGER NOT NULL DEFAULT 0,
            favorited_at INTEGER,
            artist_id TEXT
        );
        CREATE TABLE IF NOT EXISTS playlists (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            cover_url TEXT
        );
        CREATE TABLE IF NOT EXISTS playlist_tracks (
            playlist_id TEXT NOT NULL,
            track_id TEXT NOT NULL,
            PRIMARY KEY (playlist_id, track_id)
        );
        CREATE TABLE IF NOT EXISTS app_settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS play_history (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            track_id TEXT NOT NULL,
            played_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_tracks_source_type ON tracks(source_type);
        CREATE INDEX IF NOT EXISTS idx_tracks_is_favorite ON tracks(is_favorite);
        CREATE INDEX IF NOT EXISTS idx_tracks_play_count ON tracks(play_count DESC);
        CREATE INDEX IF NOT EXISTS idx_playlist_tracks_track_id ON playlist_tracks(track_id);
        CREATE INDEX IF NOT EXISTS idx_play_history_played_at ON play_history(played_at DESC);
        CREATE INDEX IF NOT EXISTS idx_play_history_track_played ON play_history(track_id, played_at);
        DELETE FROM playlist_tracks
        WHERE playlist_id NOT IN (SELECT id FROM playlists)
           OR track_id NOT IN (SELECT id FROM tracks);
        CREATE TABLE IF NOT EXISTS queue_state (
            id INTEGER PRIMARY KEY CHECK(id=1),
            track_ids TEXT NOT NULL DEFAULT '[]',
            current_track_id TEXT,
            position_sec INTEGER NOT NULL DEFAULT 0,
            queue_json TEXT NOT NULL DEFAULT '[]'
        );
        CREATE TABLE IF NOT EXISTS artist_stats (
            artist_name TEXT PRIMARY KEY,
            total_seconds INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS lyrics_cache (
            track_key TEXT PRIMARY KEY,
            synced_lyrics TEXT,
            plain_lyrics TEXT,
            instrumental INTEGER NOT NULL DEFAULT 0,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS disliked_tracks (
            track_id TEXT PRIMARY KEY,
            meta_key TEXT NOT NULL,
            artist TEXT NOT NULL,
            title TEXT NOT NULL,
            created_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_disliked_tracks_meta ON disliked_tracks(meta_key);
        CREATE TABLE IF NOT EXISTS wave_seen_history (
            meta_key TEXT PRIMARY KEY,
            track_id TEXT NOT NULL,
            seen_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_wave_seen_at ON wave_seen_history(seen_at DESC);
        CREATE INDEX IF NOT EXISTS idx_wave_seen_track_id ON wave_seen_history(track_id);
        CREATE TABLE IF NOT EXISTS yearly_listening_totals (
            year INTEGER PRIMARY KEY,
            total_seconds INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS artist_yearly_stats (
            year INTEGER NOT NULL,
            artist_name TEXT NOT NULL,
            display_name TEXT NOT NULL DEFAULT '',
            artist_id TEXT,
            total_seconds INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (year, artist_name)
        );
        CREATE TABLE IF NOT EXISTS track_yearly_stats (
            year INTEGER NOT NULL,
            track_id TEXT NOT NULL,
            title TEXT NOT NULL,
            artist TEXT NOT NULL,
            album TEXT NOT NULL DEFAULT '',
            duration_seconds INTEGER NOT NULL DEFAULT 0,
            source_type TEXT NOT NULL DEFAULT 'yandex',
            audio_url TEXT NOT NULL DEFAULT '',
            cover_url TEXT,
            artist_id TEXT,
            total_seconds INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY (year, track_id)
        );
        CREATE INDEX IF NOT EXISTS idx_artist_yearly_sec ON artist_yearly_stats(year, total_seconds DESC);
        CREATE INDEX IF NOT EXISTS idx_track_yearly_sec ON track_yearly_stats(year, total_seconds DESC);"
    )
    .map_err(|e| e.to_string())?;

    let _ = conn.execute(
        "ALTER TABLE queue_state ADD COLUMN queue_json TEXT NOT NULL DEFAULT '[]'",
        [],
    );
    let _ = conn.execute("ALTER TABLE tracks ADD COLUMN favorited_at INTEGER", []);
    let _ = conn.execute("ALTER TABLE tracks ADD COLUMN artist_id TEXT", []);
    let _ = conn.execute("ALTER TABLE tracks ADD COLUMN origin_source TEXT", []);
    let _ = conn.execute("ALTER TABLE tracks ADD COLUMN is_explicit INTEGER NOT NULL DEFAULT 0", []);
    let _ = conn.execute("ALTER TABLE tracks ADD COLUMN explicit_checked INTEGER NOT NULL DEFAULT 0", []);
    let _ = conn.execute("ALTER TABLE track_yearly_stats ADD COLUMN origin_source TEXT", []);
    let _ = conn.execute("ALTER TABLE track_yearly_stats ADD COLUMN is_explicit INTEGER NOT NULL DEFAULT 0", []);
    let _ = conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_tracks_fav_added ON tracks(is_favorite, favorited_at DESC)",
        [],
    );
    if get_setting(&conn, "db_startup_backfill_v1")?.as_deref() != Some("1") {
        // Бэкфилл старых избранных треков: сохраняем их относительный порядок по rowid в прошлом,
        // чтобы новые лайки гарантированно вставали выше старых
        let _ = conn.execute(
            "UPDATE tracks
             SET favorited_at = ((CAST(strftime('%s','now') AS INTEGER) - 86400) * 1000) + rowid
             WHERE is_favorite = 1 AND (favorited_at IS NULL OR favorited_at <= 0)",
            [],
        );

        // Бэкфилл artist_id для ранее импортированных треков SoundCloud/Spotify
        let _ = conn.execute(
            "UPDATE tracks
             SET artist_id = 'sc-artist-name:' || trim(CASE WHEN instr(artist, ',') > 0 THEN substr(artist, 1, instr(artist, ',') - 1) ELSE artist END)
             WHERE audio_url LIKE 'sc://%' AND (artist_id IS NULL OR trim(artist_id) = '') AND trim(artist) != ''",
            [],
        );
        let _ = set_setting(&conn, "db_startup_backfill_v1", "1");
    }

    // Одноразовый сброс старого кэша текстов для перехода на приоритет Яндекс Музыки и обновления пустых записей
    if get_setting(&conn, "lyrics_cache_v2_migrated")?.as_deref() != Some("1") {
        let _ = conn.execute("DELETE FROM lyrics_cache", []);
        let _ = set_setting(&conn, "lyrics_cache_v2_migrated", "1");
    }

    // Одноразовый сброс кэша текстов v3: удаляет возможные ошибочные совпадения LRCLIB и подтягивает подписанные LRC Яндекса
    if get_setting(&conn, "lyrics_cache_v3_migrated")?.as_deref() != Some("1") {
        let _ = conn.execute("DELETE FROM lyrics_cache", []);
        let _ = set_setting(&conn, "lyrics_cache_v3_migrated", "1");
    }

    // Одноразовый сброс только несинхронизированного кэша, чтобы подтянуть LRC/YRC из LRCLIB и NetEase
    if get_setting(&conn, "lyrics_cache_v4_migrated")?.as_deref() != Some("1") {
        let _ = conn.execute("DELETE FROM lyrics_cache WHERE synced_lyrics IS NULL", []);
        let _ = set_setting(&conn, "lyrics_cache_v4_migrated", "1");
    }

    // Одноразовый сброс кэша текстов v5: очищает ошибочные совпадения чужих треков по подстроке (например FaceOFF вместо FACE)
    if get_setting(&conn, "lyrics_cache_v5_migrated")?.as_deref() != Some("1") {
        let _ = conn.execute("DELETE FROM lyrics_cache", []);
        let _ = set_setting(&conn, "lyrics_cache_v5_migrated", "1");
    }
    if get_setting(&conn, "db_startup_backfill_v2")?.as_deref() != Some("1") {
        let _ = conn.execute(
            "UPDATE track_yearly_stats
             SET artist_id = 'sc-artist-name:' || trim(CASE WHEN instr(artist, ',') > 0 THEN substr(artist, 1, instr(artist, ',') - 1) ELSE artist END)
             WHERE audio_url LIKE 'sc://%' AND (artist_id IS NULL OR trim(artist_id) = '') AND trim(artist) != ''",
            [],
        );
        let _ = conn.execute(
            "UPDATE artist_yearly_stats
             SET artist_id = 'sc-artist-name:' || display_name
             WHERE (artist_id IS NULL OR trim(artist_id) = '')
               AND EXISTS (
                   SELECT 1 FROM tracks t
                   WHERE t.audio_url LIKE 'sc://%'
                     AND lower(trim(CASE WHEN instr(t.artist, ',') > 0 THEN substr(t.artist, 1, instr(t.artist, ',') - 1) ELSE t.artist END)) = artist_yearly_stats.artist_name
               )
               AND NOT EXISTS (
                   SELECT 1 FROM tracks t
                   WHERE t.audio_url LIKE 'ym://%'
                     AND lower(trim(CASE WHEN instr(t.artist, ',') > 0 THEN substr(t.artist, 1, instr(t.artist, ',') - 1) ELSE t.artist END)) = artist_yearly_stats.artist_name
               )",
            [],
        );
        let _ = set_setting(&conn, "db_startup_backfill_v2", "1");
    }

    // Одноразовый перенос накопленной статистики артистов в годовую статистику текущего года
    if get_setting(&conn, "yearly_stats_v1_migrated")?.as_deref() != Some("1") {
        let cur_year = current_local_year(&conn);
        let _ = conn.execute(
            "INSERT OR IGNORE INTO artist_yearly_stats (year, artist_name, display_name, total_seconds)
             SELECT ?1, artist_name, artist_name, total_seconds FROM artist_stats WHERE total_seconds > 0",
            params![cur_year],
        );
        let _ = conn.execute(
            "INSERT OR IGNORE INTO yearly_listening_totals (year, total_seconds)
             SELECT ?1, COALESCE(SUM(total_seconds), 0) FROM artist_stats WHERE total_seconds > 0",
            params![cur_year],
        );
        let _ = set_setting(&conn, "yearly_stats_v1_migrated", "1");
    }

    Ok(conn)
}

/// Сохраняет дизлайк трека навсегда (по ID и нормализованному ключу «трек|артист»),
/// чтобы этот трек больше не появлялся в Моей волне ни на одной из площадок.
pub fn add_disliked_track(
    conn: &Connection,
    track_id: &str,
    meta_key: &str,
    artist: &str,
    title: &str,
) -> Result<(), String> {
    let tid = track_id.trim();
    if tid.is_empty() && meta_key.trim().is_empty() {
        return Ok(());
    }
    let pk = if tid.is_empty() { meta_key.trim() } else { tid };
    conn.execute(
        "INSERT OR REPLACE INTO disliked_tracks (track_id, meta_key, artist, title, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![pk, meta_key.trim(), artist.trim(), title.trim(), now_unix_ms()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Загружает все дизлайкнутые треки (множество ID и множество нормализованных ключей `meta_key`).
pub fn load_disliked_tracks(
    conn: &Connection,
) -> (std::collections::HashSet<String>, std::collections::HashSet<String>) {
    let mut ids = std::collections::HashSet::new();
    let mut metas = std::collections::HashSet::new();
    let Ok(mut stmt) = conn.prepare("SELECT track_id, meta_key FROM disliked_tracks") else {
        return (ids, metas);
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    }) else {
        return (ids, metas);
    };
    for row in rows.flatten() {
        let tid = row.0.trim().to_string();
        if !tid.is_empty() {
            let stripped = tid
                .trim_start_matches("ym-")
                .trim_start_matches("ym://")
                .to_string();
            ids.insert(tid);
            if !stripped.is_empty() {
                ids.insert(stripped);
            }
        }
        let mk = row.1.trim().to_string();
        if !mk.is_empty() {
            metas.insert(mk);
        }
    }
    (ids, metas)
}

/// Записывает пачку треков, уже выданных/сыгранных в Моей волне, чтобы они не повторялись
/// при смене фильтров, перезапуске волны и перезапуске приложения (храним последние 2500 треков).
pub fn record_wave_seen_batch(conn: &Connection, items: &[(String, String)]) {
    if items.is_empty() {
        return;
    }
    let now = now_unix_ms();
    let _ = conn.execute_batch("SAVEPOINT wave_seen_sp");
    let res = (|| -> rusqlite::Result<()> {
        let mut stmt = conn.prepare(
            "INSERT OR REPLACE INTO wave_seen_history (meta_key, track_id, seen_at)
             VALUES (?1, ?2, ?3)",
        )?;
        for (idx, (tid, mk)) in items.iter().enumerate() {
            let key = if !mk.trim().is_empty() {
                mk.trim()
            } else if !tid.trim().is_empty() {
                tid.trim()
            } else {
                continue;
            };
            stmt.execute(params![key, tid.trim(), now + idx as i64])?;
        }
        conn.execute(
            "DELETE FROM wave_seen_history
             WHERE meta_key NOT IN (
                 SELECT meta_key FROM wave_seen_history ORDER BY seen_at DESC LIMIT 2500
             )",
            [],
        )?;
        Ok(())
    })();
    if res.is_ok() {
        let _ = conn.execute_batch("RELEASE SAVEPOINT wave_seen_sp");
    } else {
        let _ = conn.execute_batch("ROLLBACK TO SAVEPOINT wave_seen_sp; RELEASE SAVEPOINT wave_seen_sp");
    }
}

/// Загружает постоянную историю показанных треков Моей волны (последние 2500 записей)
/// в хронологическом порядке (от самых старых к самым новым), чтобы сохранять 60-трековое окно неповтора.
pub fn load_wave_seen_history(conn: &Connection) -> (Vec<String>, Vec<String>) {
    let mut ids = Vec::new();
    let mut metas = Vec::new();
    let Ok(mut stmt) = conn.prepare(
        "SELECT track_id, meta_key FROM wave_seen_history ORDER BY seen_at DESC LIMIT 2500",
    ) else {
        return (ids, metas);
    };
    let Ok(rows) = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    }) else {
        return (ids, metas);
    };
    for row in rows.flatten() {
        let tid = row.0.trim().to_string();
        if !tid.is_empty() {
            ids.push(tid);
        }
        let mk = row.1.trim().to_string();
        if !mk.is_empty() {
            metas.push(mk);
        }
    }
    ids.reverse();
    metas.reverse();
    (ids, metas)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncDislikedRow {
    pub track_id: String,
    pub meta_key: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub disliked_at: i64,
}

pub fn get_disliked_track_rows(conn: &Connection) -> Result<Vec<SyncDislikedRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT track_id, meta_key, COALESCE(artist, ''), COALESCE(title, ''), COALESCE(created_at, 0)
             FROM disliked_tracks
             ORDER BY created_at DESC
             LIMIT 1000",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SyncDislikedRow {
                track_id: row.get(0)?,
                meta_key: row.get(1)?,
                artist: row.get(2)?,
                title: row.get(3)?,
                disliked_at: row.get(4)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// Возвращает true, если в локальной базе у этого артиста есть только треки из SoundCloud/Spotify (`sc://`) и нет треков из Яндекс Музыки (`ym://`).
#[allow(dead_code)]
pub fn has_only_sc_tracks_for_artist(conn: &Connection, artist_name: &str) -> bool {
    let key = artist_name
        .split(',')
        .next()
        .unwrap_or(artist_name)
        .trim()
        .to_lowercase();
    if key.is_empty() {
        return false;
    }
    let sc_count: i64 = conn
        .query_row(
            "SELECT COUNT(1) FROM tracks
             WHERE audio_url LIKE 'sc://%'
               AND lower(trim(CASE WHEN instr(artist, ',') > 0 THEN substr(artist, 1, instr(artist, ',') - 1) ELSE artist END)) = ?1",
            params![&key],
            |row| row.get(0),
        )
        .unwrap_or(0);
    if sc_count == 0 {
        return false;
    }
    let ym_count: i64 = conn
        .query_row(
            "SELECT COUNT(1) FROM tracks
             WHERE audio_url LIKE 'ym://%'
               AND lower(trim(CASE WHEN instr(artist, ',') > 0 THEN substr(artist, 1, instr(artist, ',') - 1) ELSE artist END)) = ?1",
            params![&key],
            |row| row.get(0),
        )
        .unwrap_or(0);
    ym_count == 0
}

/// Возвращает сиды для персонализации Волны по SoundCloud / Spotify:
/// `(любимые/недавние артисты, (sc_track_id, title, artist) из медиатеки)`.
pub fn get_wave_seed_context(conn: &Connection) -> (Vec<String>, Vec<(String, String, String)>) {
    let mut artists: Vec<String> = Vec::new();
    let mut seen_art = std::collections::HashSet::new();

    // 1. Топ артистов из статистики (с суммированием по всем годам, без дублей одного артиста)
    if let Ok(mut stmt) = conn.prepare(
        "SELECT display_name FROM artist_yearly_stats WHERE total_seconds > 0 GROUP BY artist_name ORDER BY SUM(total_seconds) DESC LIMIT 24",
    ) {
        if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
            for r in rows.flatten() {
                let t = r.trim();
                let k = t.to_lowercase();
                if !t.is_empty() && k != "неизвестный исполнитель" && seen_art.insert(k) {
                    artists.push(t.to_string());
                }
            }
        }
    }

    // 2. Артисты из избранных треков (до 40 уникальных артистов)
    if artists.len() < 40 {
        if let Ok(mut stmt) = conn.prepare(
            "SELECT artist FROM tracks WHERE is_favorite = 1 ORDER BY COALESCE(favorited_at, 0) DESC LIMIT 100",
        ) {
            if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Some((k, disp)) = primary_artist_for_stats(&r) {
                        if seen_art.insert(k) {
                            artists.push(disp);
                            if artists.len() >= 40 {
                                break;
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. SoundCloud track IDs + метаданные из медиатеки (для /tracks/{id}/related с проверкой языка!)
    let mut sc_seeds: Vec<(String, String, String)> = Vec::new();
    let mut seen_sc = std::collections::HashSet::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT audio_url, title, artist FROM tracks WHERE audio_url LIKE 'sc://%' ORDER BY is_favorite DESC, COALESCE(favorited_at, 0) DESC LIMIT 20",
    ) {
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        }) {
            for (url, title, artist) in rows.flatten() {
                let rest = url
                    .strip_prefix("sc://track/")
                    .or_else(|| url.strip_prefix("sc://"))
                    .unwrap_or("");
                let id = rest.split(['|', '?', '#', '/']).next().unwrap_or("").trim();
                if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) && seen_sc.insert(id.to_string()) {
                    sc_seeds.push((id.to_string(), title, artist));
                }
            }
        }
    }

    (artists, sc_seeds)
}

/// Возвращает случайную выборку избранных онлайн-треков для подмешивания в «Мою волну»
/// (в ритме Яндекс Музыки: ~25% в обычной волне, ~50% при фильтре «Любимое»).
/// Строго уважает выбранный источник (`spotify`/`soundcloud`), исключает дизлайкнутые и уже показанные треки в SQL.
pub fn get_wave_favorite_candidates(
    conn: &Connection,
    source_mode: &str,
    limit: usize,
) -> Vec<TrackItem> {
    let lim = limit.clamp(6, 60) as i64;
    let query_for = |sql: &str| -> Vec<TrackItem> {
        let Ok(mut stmt) = conn.prepare(sql) else {
            return Vec::new();
        };
        stmt.query_map(params![lim], map_track_row)
            .ok()
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
    };

    let base_select = "SELECT id, title, artist, album, duration_seconds, source_type, audio_url, cover_url, is_favorite, favorited_at, artist_id, origin_source, is_explicit \
        FROM tracks \
        WHERE is_favorite = 1 \
          AND source_type != 'local' \
          AND id NOT IN (SELECT track_id FROM disliked_tracks) \
          AND id NOT IN (SELECT track_id FROM wave_seen_history)";

    match source_mode {
        "spotify" => query_for(&format!(
            "{} AND (source_type = 'spotify' OR origin_source = 'spotify') ORDER BY RANDOM() LIMIT ?1",
            base_select
        )),
        "soundcloud" => query_for(&format!(
            "{} AND (source_type = 'soundcloud' OR origin_source = 'soundcloud') ORDER BY RANDOM() LIMIT ?1",
            base_select
        )),
        _ => query_for(&format!("{} ORDER BY RANDOM() LIMIT ?1", base_select)),
    }
}

pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT value FROM app_settings WHERE key = ?1",
        params![key],
        |row| row.get(0),
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete_setting(conn: &Connection, key: &str) -> Result<(), String> {
    conn.execute("DELETE FROM app_settings WHERE key = ?1", params![key])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn reset_account_data(
    conn: &mut Connection,
    clear_library_and_history: bool,
    reset_preferences: bool,
    logout_yandex: bool,
) -> Result<(), String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    if clear_library_and_history {
        tx.execute("DELETE FROM play_history", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM artist_stats", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM yearly_listening_totals", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM artist_yearly_stats", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM track_yearly_stats", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM playlist_tracks", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM playlists", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM queue_state", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM lyrics_cache", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM disliked_tracks", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM wave_seen_history", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM app_settings WHERE key = 'yandex_migrated_uid'", [])
            .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM tracks WHERE source_type != 'local'", [])
            .map_err(|e| e.to_string())?;
        tx.execute(
            "UPDATE tracks SET is_favorite = 0, favorited_at = NULL, play_count = 0 WHERE source_type = 'local'",
            [],
        )
        .map_err(|e| e.to_string())?;
    }

    if reset_preferences {
        tx.execute(
            "DELETE FROM app_settings WHERE key IN ('eq_gains', 'crossfade_ms', 'audio_cache_limit_mb', 'loudness_norm', 'hide_ai_tracks')",
            [],
        )
        .map_err(|e| e.to_string())?;
    }

    if logout_yandex {
        tx.execute(
            "DELETE FROM app_settings WHERE key IN ('yandex_token', 'yandex_account_name')",
            [],
        )
        .map_err(|e| e.to_string())?;
    }

    tx.commit().map_err(|e| e.to_string())
}

pub fn get_cached_lyrics(
    conn: &Connection,
    track_key: &str,
) -> Result<Option<(Option<String>, Option<String>, bool, i64)>, String> {
    conn.query_row(
        "SELECT synced_lyrics, plain_lyrics, instrumental, updated_at FROM lyrics_cache WHERE track_key = ?1",
        params![track_key],
        |row| {
            let synced: Option<String> = row.get(0)?;
            let plain: Option<String> = row.get(1)?;
            let inst: i64 = row.get(2)?;
            let updated_at: i64 = row.get(3)?;
            Ok((synced, plain, inst != 0, updated_at))
        },
    )
    .optional()
    .map_err(|e| e.to_string())
}

pub fn save_cached_lyrics(
    conn: &Connection,
    track_key: &str,
    synced_lyrics: Option<&str>,
    plain_lyrics: Option<&str>,
    instrumental: bool,
) -> Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    conn.execute(
        "INSERT INTO lyrics_cache (track_key, synced_lyrics, plain_lyrics, instrumental, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(track_key) DO UPDATE SET
           synced_lyrics = excluded.synced_lyrics,
           plain_lyrics = excluded.plain_lyrics,
           instrumental = excluded.instrumental,
           updated_at = excluded.updated_at",
        params![
            track_key,
            synced_lyrics,
            plain_lyrics,
            if instrumental { 1 } else { 0 },
            now
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn get_all_tracks(conn: &Connection) -> Result<Vec<TrackItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, artist, album, duration_seconds, source_type, audio_url, cover_url, is_favorite, favorited_at, artist_id, origin_source, is_explicit
             FROM tracks WHERE source_type = 'local' ORDER BY title ASC",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], map_track_row)
        .map_err(|e| e.to_string())?;

    let mut tracks = Vec::new();
    for track in rows {
        tracks.push(track.map_err(|e| e.to_string())?);
    }
    Ok(tracks)
}

pub fn get_track_by_audio_url(conn: &Connection, audio_url: &str) -> Result<Option<TrackItem>, String> {
    conn.query_row(
        "SELECT id, title, artist, album, duration_seconds, source_type, audio_url, cover_url, is_favorite, favorited_at, artist_id, origin_source, is_explicit
         FROM tracks WHERE audio_url = ?1 LIMIT 1",
        params![audio_url],
        map_track_row,
    )
    .optional()
    .map_err(|e| e.to_string())
}

fn upsert_track_inner(conn: &Connection, t: &TrackItem, play_count: Option<u64>, overwrite_fav: bool) -> Result<String, String> {
    let fav_int = if t.is_favorite { 1i64 } else { 0i64 };
    let exp_int = if t.is_explicit { 1i64 } else { 0i64 };
    let fav_ts: Option<i64> = if t.is_favorite {
        Some(t.favorited_at.filter(|&v| v > 0).unwrap_or_else(now_unix_ms))
    } else {
        None
    };
    let pc = play_count.unwrap_or(0) as i64;

    // Если существует запись с таким же PRIMARY KEY (id), но иным audio_url — обновляем её безопасно без ошибки PK
    let existing_by_id: Option<String> = conn
        .query_row("SELECT audio_url FROM tracks WHERE id = ?1", params![t.id], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;

    if let Some(ref prev_url) = existing_by_id {
        if prev_url != &t.audio_url {
            let url_taken: Option<String> = conn
                .query_row("SELECT id FROM tracks WHERE audio_url = ?1", params![t.audio_url], |r| r.get(0))
                .optional()
                .map_err(|e| e.to_string())?;
            if let Some(existing_owner_id) = url_taken {
                // audio_url уже занят другой строкой: обновляем её напрямую без конфликта PRIMARY KEY (id)
                if overwrite_fav {
                    conn.execute(
                        "UPDATE tracks SET
                            title = ?2,
                            artist = ?3,
                            album = ?4,
                            duration_seconds = CASE WHEN ?5 > 0 THEN ?5 ELSE duration_seconds END,
                            cover_url = COALESCE(?6, cover_url),
                            is_favorite = ?7,
                            play_count = MAX(play_count, ?8),
                            favorited_at = CASE WHEN ?7 = 1 THEN COALESCE(?9, favorited_at) ELSE NULL END,
                            artist_id = COALESCE(?10, artist_id),
                            origin_source = COALESCE(?11, origin_source),
                            is_explicit = MAX(is_explicit, ?12)
                         WHERE id = ?1",
                        params![
                            existing_owner_id,
                            t.title,
                            t.artist,
                            t.album,
                            t.duration_seconds as i64,
                            t.cover_url,
                            fav_int,
                            pc,
                            fav_ts,
                            t.artist_id,
                            t.origin_source,
                            exp_int,
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                } else {
                    conn.execute(
                        "UPDATE tracks SET
                            title = ?2,
                            artist = ?3,
                            album = ?4,
                            duration_seconds = CASE WHEN ?5 > 0 THEN ?5 ELSE duration_seconds END,
                            cover_url = COALESCE(?6, cover_url),
                            is_favorite = MAX(is_favorite, ?7),
                            play_count = MAX(play_count, ?8),
                            favorited_at = CASE
                              WHEN ?7 = 1 THEN COALESCE(favorited_at, ?9)
                              ELSE favorited_at
                            END,
                            artist_id = COALESCE(?10, artist_id),
                            origin_source = COALESCE(?11, origin_source),
                            is_explicit = MAX(is_explicit, ?12)
                         WHERE id = ?1",
                        params![
                            existing_owner_id,
                            t.title,
                            t.artist,
                            t.album,
                            t.duration_seconds as i64,
                            t.cover_url,
                            fav_int,
                            pc,
                            fav_ts,
                            t.artist_id,
                            t.origin_source,
                            exp_int,
                        ],
                    )
                    .map_err(|e| e.to_string())?;
                }
                return Ok(existing_owner_id);
            } else {
                conn.execute(
                    "UPDATE tracks SET audio_url = ?2 WHERE id = ?1",
                    params![t.id, t.audio_url],
                )
                .map_err(|e| e.to_string())?;
            }
        }
    }

    if overwrite_fav {
        let mut stmt = conn
            .prepare_cached(
                "INSERT INTO tracks (id, title, artist, album, duration_seconds, source_type, audio_url, cover_url, is_favorite, play_count, favorited_at, artist_id, origin_source, is_explicit)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT(audio_url) DO UPDATE SET
                   title = excluded.title,
                   artist = excluded.artist,
                   album = excluded.album,
                   duration_seconds = CASE WHEN excluded.duration_seconds > 0 THEN excluded.duration_seconds ELSE tracks.duration_seconds END,
                   cover_url = COALESCE(excluded.cover_url, tracks.cover_url),
                   is_favorite = excluded.is_favorite,
                   play_count = MAX(tracks.play_count, excluded.play_count),
                   favorited_at = CASE
                     WHEN excluded.is_favorite = 1 THEN COALESCE(excluded.favorited_at, tracks.favorited_at)
                     ELSE NULL
                   END,
                   artist_id = COALESCE(excluded.artist_id, tracks.artist_id),
                   origin_source = COALESCE(excluded.origin_source, tracks.origin_source),
                   is_explicit = MAX(tracks.is_explicit, excluded.is_explicit)",
            )
            .map_err(|e| e.to_string())?;
        stmt.execute(params![
            t.id,
            t.title,
            t.artist,
            t.album,
            t.duration_seconds as i64,
            t.source_type,
            t.audio_url,
            t.cover_url,
            fav_int,
            pc,
            fav_ts,
            t.artist_id,
            t.origin_source,
            exp_int,
        ])
        .map_err(|e| e.to_string())?;
    } else {
        let mut stmt = conn
            .prepare_cached(
                "INSERT INTO tracks (id, title, artist, album, duration_seconds, source_type, audio_url, cover_url, is_favorite, play_count, favorited_at, artist_id, origin_source, is_explicit)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT(audio_url) DO UPDATE SET
                   title = excluded.title,
                   artist = excluded.artist,
                   album = excluded.album,
                   duration_seconds = CASE WHEN excluded.duration_seconds > 0 THEN excluded.duration_seconds ELSE tracks.duration_seconds END,
                   cover_url = COALESCE(excluded.cover_url, tracks.cover_url),
                   is_favorite = CASE WHEN excluded.is_favorite = 1 THEN 1 ELSE tracks.is_favorite END,
                   play_count = MAX(tracks.play_count, excluded.play_count),
                   favorited_at = CASE
                     WHEN excluded.is_favorite = 1 THEN COALESCE(tracks.favorited_at, excluded.favorited_at)
                     WHEN tracks.is_favorite = 1 THEN tracks.favorited_at
                     ELSE NULL
                   END,
                   artist_id = COALESCE(excluded.artist_id, tracks.artist_id),
                   origin_source = COALESCE(excluded.origin_source, tracks.origin_source),
                   is_explicit = MAX(tracks.is_explicit, excluded.is_explicit)",
            )
            .map_err(|e| e.to_string())?;
        stmt.execute(params![
            t.id,
            t.title,
            t.artist,
            t.album,
            t.duration_seconds as i64,
            t.source_type,
            t.audio_url,
            t.cover_url,
            fav_int,
            pc,
            fav_ts,
            t.artist_id,
            t.origin_source,
            exp_int,
        ])
        .map_err(|e| e.to_string())?;
    }

    let actual_id: String = conn
        .query_row(
            "SELECT id FROM tracks WHERE audio_url = ?1",
            params![t.audio_url],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| t.id.clone());
    Ok(actual_id)
}

pub fn upsert_single_track(conn: &Connection, t: &TrackItem) -> Result<String, String> {
    upsert_track_inner(conn, t, None, false)
}

pub fn upsert_tracks(conn: &mut Connection, tracks: &[TrackItem]) -> Result<Vec<String>, String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let mut actual_ids = Vec::with_capacity(tracks.len());
    for t in tracks {
        actual_ids.push(upsert_track_inner(&tx, t, None, false)?);
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(actual_ids)
}

pub fn playlist_exists(conn: &Connection, playlist_id: &str) -> Result<bool, String> {
    let found: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM playlists WHERE id = ?1 LIMIT 1",
            params![playlist_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(found.is_some())
}

pub fn record_play_with_url(
    conn: &Connection,
    track_id: &str,
    audio_url: Option<&str>,
) -> Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    conn.execute_batch("SAVEPOINT record_play_sp")
        .map_err(|e| e.to_string())?;
    let res = (|| -> Result<(), String> {
        let mut resolved_id = track_id.to_string();
        let updated = conn
            .execute(
                "UPDATE tracks SET play_count = play_count + 1 WHERE id = ?1",
                params![track_id],
            )
            .map_err(|e| e.to_string())?;

        if updated == 0 {
            if let Some(url) = audio_url {
                let _ = conn.execute(
                    "UPDATE tracks SET play_count = play_count + 1 WHERE audio_url = ?1",
                    params![url],
                );
                if let Ok(Some(real_id)) = conn
                    .query_row(
                        "SELECT id FROM tracks WHERE audio_url = ?1 LIMIT 1",
                        params![url],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()
                {
                    resolved_id = real_id;
                }
            }
        }

        conn.execute(
            "INSERT INTO play_history (track_id, played_at) VALUES (?1, ?2)",
            params![resolved_id, now],
        )
        .map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM play_history WHERE id NOT IN (SELECT id FROM play_history ORDER BY played_at DESC LIMIT 500)",
            [],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    })();

    match res {
        Ok(()) => {
            conn.execute_batch("RELEASE SAVEPOINT record_play_sp")
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK TO SAVEPOINT record_play_sp; RELEASE SAVEPOINT record_play_sp");
            Err(e)
        }
    }
}

pub fn set_track_favorite(
    conn: &Connection,
    track_id: &str,
    is_favorite: bool,
    favorited_at: Option<i64>,
    track: Option<&TrackItem>,
) -> Result<(), String> {
    let ts: Option<i64> = if is_favorite {
        Some(favorited_at.filter(|&v| v > 0).unwrap_or_else(now_unix_ms))
    } else {
        None
    };

    if let Some(tr) = track {
        let mut copy = tr.clone();
        copy.is_favorite = is_favorite;
        copy.favorited_at = ts;
        let _ = upsert_track_inner(conn, &copy, None, true)?;
        return Ok(());
    }

    conn.execute(
        "UPDATE tracks SET is_favorite = ?2, favorited_at = ?3 WHERE id = ?1",
        params![track_id, if is_favorite { 1 } else { 0 }, ts],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn mark_tracks_favorite_ordered(
    conn: &mut Connection,
    liked_entries: &[(String, Option<i64>)],
) -> Result<(), String> {
    let base_ms = now_unix_ms();
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    {
        let mut stmt = tx
            .prepare_cached(
                "UPDATE tracks
                 SET is_favorite = 1,
                     favorited_at = COALESCE(?3, favorited_at, ?4)
                 WHERE id = ?1 OR audio_url = ?2",
            )
            .map_err(|e| e.to_string())?;
        for (idx, (raw_id, explicit_ts)) in liked_entries.iter().enumerate() {
            let clean = raw_id
                .trim_start_matches("ym-")
                .trim_start_matches("ym://")
                .split(':')
                .next()
                .unwrap_or("");
            if clean.is_empty() {
                continue;
            }
            let id = format!("ym-{}", clean);
            let audio_url = format!("ym://{}", clean);
            let fallback_ts = base_ms - (idx as i64 * 1000);
            stmt.execute(params![id, audio_url, explicit_ts.filter(|&v| v > 0), fallback_ts])
                .map_err(|e| e.to_string())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())
}

pub fn get_playlists(conn: &Connection) -> Result<Vec<PlaylistItem>, String> {
    let mut track_map: std::collections::HashMap<String, Vec<String>> =
        std::collections::HashMap::new();
    {
        let mut pt_stmt = conn
            .prepare("SELECT playlist_id, track_id FROM playlist_tracks ORDER BY rowid ASC")
            .map_err(|e| e.to_string())?;
        let pt_rows = pt_stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for r in pt_rows {
            let (pid, tid) = r.map_err(|e| e.to_string())?;
            track_map.entry(pid).or_default().push(tid);
        }
    }

    let mut stmt = conn
        .prepare("SELECT id, name, cover_url FROM playlists ORDER BY rowid ASC")
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;

    let mut playlists = Vec::new();
    for r in rows {
        let (id, name, cover_url) = r.map_err(|e| e.to_string())?;
        let track_ids = track_map.remove(&id).unwrap_or_default();
        playlists.push(PlaylistItem {
            id,
            name,
            cover_url,
            track_ids,
        });
    }
    Ok(playlists)
}

pub fn create_playlist(conn: &Connection, id: &str, name: &str) -> Result<PlaylistItem, String> {
    conn.execute(
        "INSERT INTO playlists (id, name, cover_url) VALUES (?1, ?2, NULL)",
        params![id, name],
    )
    .map_err(|e| e.to_string())?;

    Ok(PlaylistItem {
        id: id.to_string(),
        name: name.to_string(),
        cover_url: None,
        track_ids: Vec::new(),
    })
}

pub fn add_track_to_playlist(conn: &Connection, playlist_id: &str, track_id: &str) -> Result<(), String> {
    conn.execute(
        "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id) VALUES (?1, ?2)",
        params![playlist_id, track_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn remove_track_from_playlist(
    conn: &Connection,
    playlist_id: &str,
    track_id: &str,
) -> Result<(), String> {
    conn.execute(
        "DELETE FROM playlist_tracks WHERE playlist_id = ?1 AND track_id = ?2",
        params![playlist_id, track_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn get_playlist_tracks(conn: &Connection, playlist_id: &str) -> Result<Vec<TrackItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT t.id, t.title, t.artist, t.album, t.duration_seconds,
                    t.source_type, t.audio_url, t.cover_url, t.is_favorite,
                    t.favorited_at, t.artist_id, t.origin_source, t.is_explicit
             FROM playlist_tracks pt
             JOIN tracks t ON t.id = pt.track_id
             WHERE pt.playlist_id = ?1
             ORDER BY pt.rowid ASC",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map(params![playlist_id], map_track_row)
        .map_err(|e| e.to_string())?;

    let mut tracks = Vec::new();
    for t in rows {
        tracks.push(t.map_err(|e| e.to_string())?);
    }
    Ok(tracks)
}

pub fn rename_playlist(conn: &Connection, id: &str, name: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE playlists SET name = ?1 WHERE id = ?2",
        params![name, id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn delete_playlist(conn: &mut Connection, id: &str) -> Result<(), String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    tx.execute(
        "DELETE FROM playlist_tracks WHERE playlist_id = ?1",
        params![id],
    )
    .map_err(|e| e.to_string())?;
    tx.execute("DELETE FROM playlists WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(())
}

/// Возвращает `limit` последних прослушанных треков (без дублей — берём последнее прослушивание).
pub fn get_recent_tracks(conn: &Connection, limit: usize) -> Result<Vec<TrackItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT t.id, t.title, t.artist, t.album, t.duration_seconds,
                    t.source_type, t.audio_url, t.cover_url, t.is_favorite,
                    t.favorited_at, t.artist_id, t.origin_source, t.is_explicit
             FROM play_history ph
             JOIN tracks t ON t.id = ph.track_id
             GROUP BY ph.track_id
             ORDER BY MAX(ph.played_at) DESC
             LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map(params![limit as i64], map_track_row)
        .map_err(|e| e.to_string())?;

    let mut tracks = Vec::new();
    for t in rows {
        tracks.push(t.map_err(|e| e.to_string())?);
    }
    Ok(tracks)
}

/// Возвращает `limit` самых часто слушаемых треков (единый JOIN без коррелированных подзапросов).
pub fn get_top_tracks(conn: &Connection, limit: usize) -> Result<Vec<TrackItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT t.id, t.title, t.artist, t.album, t.duration_seconds,
                    t.source_type, t.audio_url, t.cover_url, t.is_favorite,
                    t.favorited_at, t.artist_id, t.origin_source, t.is_explicit,
                    MAX(t.play_count, COALESCE(h.cnt, 0)) AS score
             FROM tracks t
             LEFT JOIN (
                 SELECT track_id, COUNT(*) AS cnt
                 FROM play_history
                 GROUP BY track_id
             ) h ON h.track_id = t.id
             WHERE t.play_count > 0 OR COALESCE(h.cnt, 0) > 0
             ORDER BY score DESC, t.title ASC
             LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map(params![limit as i64], map_track_row)
        .map_err(|e| e.to_string())?;

    let mut tracks = Vec::new();
    for t in rows {
        tracks.push(t.map_err(|e| e.to_string())?);
    }
    Ok(tracks)
}

#[derive(Debug)]
pub struct QueueState {
    pub track_ids: Vec<String>,
    pub current_track_id: Option<String>,
    pub position_sec: u64,
    pub queue_tracks: Vec<TrackItem>,
}

pub fn save_queue_state(
    conn: &Connection,
    track_ids: &[String],
    current_track_id: Option<&str>,
    position_sec: u64,
    queue_tracks: &[TrackItem],
) -> Result<(), String> {
    // Ограничиваем оба списка одинаково (200 треков), чтобы track_ids и queue_json не расходились
    let capped_ids: Vec<&String> = track_ids.iter().take(200).collect();
    let ids_json = serde_json::to_string(&capped_ids).map_err(|e| e.to_string())?;
    let capped: Vec<&TrackItem> = queue_tracks.iter().take(200).collect();
    let queue_json = serde_json::to_string(&capped).map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO queue_state (id, track_ids, current_track_id, position_sec, queue_json)
         VALUES (1, ?1, ?2, ?3, ?4)
         ON CONFLICT(id) DO UPDATE SET
           track_ids = excluded.track_ids,
           current_track_id = excluded.current_track_id,
           position_sec = excluded.position_sec,
           queue_json = excluded.queue_json",
        params![ids_json, current_track_id, position_sec as i64, queue_json],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn load_queue_state(conn: &Connection) -> Result<Option<QueueState>, String> {
    let result = conn
        .query_row(
            "SELECT track_ids, current_track_id, position_sec, queue_json FROM queue_state WHERE id = 1",
            [],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .map_err(|e| e.to_string())?;

    if let Some((ids_json, current_id, pos, queue_json)) = result {
        let track_ids: Vec<String> = serde_json::from_str(&ids_json).unwrap_or_default();
        let queue_tracks: Vec<TrackItem> = serde_json::from_str(&queue_json).unwrap_or_default();
        Ok(Some(QueueState {
            track_ids,
            current_track_id: current_id,
            position_sec: pos.max(0) as u64,
            queue_tracks,
        }))
    } else {
        Ok(None)
    }
}

pub fn current_local_year(conn: &Connection) -> i32 {
    conn.query_row(
        "SELECT CAST(strftime('%Y', 'now', 'localtime') AS INTEGER)",
        [],
        |row| row.get::<_, i32>(0),
    )
    .unwrap_or(2026)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearlyArtistStatItem {
    pub artist_name: String,
    pub artist_id: Option<String>,
    pub cover_url: Option<String>,
    pub total_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearlyTrackStatItem {
    #[serde(flatten)]
    pub track: TrackItem,
    pub total_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListeningStatsOverview {
    pub current_year: i32,
    pub selected_year: i32,
    pub available_years: Vec<i32>,
    pub total_seconds: u64,
    pub top_artists: Vec<YearlyArtistStatItem>,
    pub top_tracks: Vec<YearlyTrackStatItem>,
}

/// Извлекает основного (первого) исполнителя трека, чтобы фиты не дублировали минуты на 2-3 артистов сразу.
fn primary_artist_for_stats(artist_raw: &str) -> Option<(String, String)> {
    let trimmed = artist_raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower_full = trimmed.to_lowercase();
    if lower_full == "tyler, the creator" {
        return Some((lower_full, trimmed.to_string()));
    }
    let normalized = trimmed
        .replace(" feat. ", ",")
        .replace(" ft. ", ",")
        .replace(" FEAT. ", ",")
        .replace(" FT. ", ",")
        .replace(" Feat. ", ",")
        .replace(" Ft. ", ",")
        .replace(" & ", ",")
        .replace(" × ", ",")
        .replace(" x ", ",")
        .replace(';', ",");
    let display = normalized.split(',').next().unwrap_or(trimmed).trim();
    let clean = display.to_lowercase();
    if clean.is_empty() || clean == "неизвестный исполнитель" {
        return None;
    }
    Some((clean, display.to_string()))
}

pub fn add_artist_listening_time(conn: &Connection, artist_raw: &str, seconds: u64) -> Result<(), String> {
    if seconds == 0 {
        return Ok(());
    }
    if let Some((clean, _)) = primary_artist_for_stats(artist_raw) {
        conn.execute(
            "INSERT INTO artist_stats (artist_name, total_seconds) VALUES (?1, ?2)
             ON CONFLICT(artist_name) DO UPDATE SET total_seconds = total_seconds + excluded.total_seconds",
            params![clean, seconds as i64],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn record_listening_time(conn: &Connection, track: &TrackItem, seconds: u64) -> Result<(), String> {
    if seconds == 0 {
        return Ok(());
    }
    let year = current_local_year(conn);

    conn.execute_batch("SAVEPOINT listening_time_sp")
        .map_err(|e| e.to_string())?;
    let res = (|| -> Result<(), String> {
        conn.execute(
            "INSERT INTO yearly_listening_totals (year, total_seconds) VALUES (?1, ?2)
             ON CONFLICT(year) DO UPDATE SET total_seconds = total_seconds + excluded.total_seconds",
            params![year, seconds as i64],
        )
        .map_err(|e| e.to_string())?;

        conn.execute(
            "INSERT INTO track_yearly_stats (
                year, track_id, title, artist, album, duration_seconds,
                source_type, audio_url, cover_url, artist_id, origin_source, is_explicit, total_seconds
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
             ON CONFLICT(year, track_id) DO UPDATE SET
                title = excluded.title,
                artist = excluded.artist,
                album = excluded.album,
                duration_seconds = CASE WHEN excluded.duration_seconds > 0 THEN excluded.duration_seconds ELSE track_yearly_stats.duration_seconds END,
                source_type = excluded.source_type,
                audio_url = CASE WHEN excluded.audio_url != '' THEN excluded.audio_url ELSE track_yearly_stats.audio_url END,
                cover_url = COALESCE(excluded.cover_url, track_yearly_stats.cover_url),
                artist_id = COALESCE(excluded.artist_id, track_yearly_stats.artist_id),
                origin_source = COALESCE(excluded.origin_source, track_yearly_stats.origin_source),
                is_explicit = MAX(track_yearly_stats.is_explicit, excluded.is_explicit),
                total_seconds = track_yearly_stats.total_seconds + excluded.total_seconds",
            params![
                year,
                track.id,
                track.title,
                track.artist,
                track.album,
                track.duration_seconds as i64,
                track.source_type,
                track.audio_url,
                track.cover_url,
                track.artist_id,
                track.origin_source,
                if track.is_explicit { 1i64 } else { 0i64 },
                seconds as i64,
            ],
        )
        .map_err(|e| e.to_string())?;

        if let Some((clean, display)) = primary_artist_for_stats(&track.artist) {
            conn.execute(
                "INSERT INTO artist_stats (artist_name, total_seconds) VALUES (?1, ?2)
                 ON CONFLICT(artist_name) DO UPDATE SET total_seconds = total_seconds + excluded.total_seconds",
                params![clean, seconds as i64],
            )
            .map_err(|e| e.to_string())?;

            conn.execute(
                "INSERT INTO artist_yearly_stats (year, artist_name, display_name, artist_id, total_seconds)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(year, artist_name) DO UPDATE SET
                    display_name = CASE WHEN excluded.display_name != '' THEN excluded.display_name ELSE artist_yearly_stats.display_name END,
                    artist_id = CASE
                        WHEN excluded.artist_id IS NOT NULL
                             AND TRIM(excluded.artist_id) != ''
                             AND excluded.artist_id NOT LIKE 'sc-artist-name:%'
                             AND excluded.artist_id NOT LIKE 'sp-artist-name:%'
                             AND (
                                 artist_yearly_stats.artist_id IS NULL
                                 OR TRIM(artist_yearly_stats.artist_id) = ''
                                 OR artist_yearly_stats.artist_id LIKE 'sc-artist-name:%'
                                 OR artist_yearly_stats.artist_id LIKE 'sp-artist-name:%'
                             )
                        THEN excluded.artist_id
                        ELSE COALESCE(NULLIF(TRIM(artist_yearly_stats.artist_id), ''), excluded.artist_id)
                    END,
                    total_seconds = artist_yearly_stats.total_seconds + excluded.total_seconds",
                params![year, clean, display, track.artist_id.as_deref(), seconds as i64],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    })();

    match res {
        Ok(()) => {
            conn.execute_batch("RELEASE SAVEPOINT listening_time_sp")
                .map_err(|e| e.to_string())?;
            Ok(())
        }
        Err(e) => {
            let _ = conn.execute_batch(
                "ROLLBACK TO SAVEPOINT listening_time_sp; RELEASE SAVEPOINT listening_time_sp",
            );
            Err(e)
        }
    }
}

pub fn get_yearly_listening_stats(
    conn: &Connection,
    requested_year: Option<i32>,
) -> Result<ListeningStatsOverview, String> {
    let current_year = current_local_year(conn);

    let mut year_set = std::collections::BTreeSet::new();
    year_set.insert(current_year);

    {
        let mut stmt = conn
            .prepare(
                "SELECT year FROM yearly_listening_totals WHERE total_seconds > 0
                 UNION
                 SELECT DISTINCT year FROM artist_yearly_stats WHERE total_seconds > 0
                 UNION
                 SELECT DISTINCT year FROM track_yearly_stats WHERE total_seconds > 0",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| row.get::<_, i32>(0))
            .map_err(|e| e.to_string())?;
        for r in rows {
            if let Ok(y) = r {
                year_set.insert(y);
            }
        }
    }

    let available_years: Vec<i32> = year_set.into_iter().rev().collect();
    let selected_year = requested_year
        .filter(|y| available_years.contains(y))
        .unwrap_or(current_year);

    let total_seconds_direct: Option<i64> = conn
        .query_row(
            "SELECT total_seconds FROM yearly_listening_totals WHERE year = ?1",
            params![selected_year],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;

    let total_seconds = if let Some(s) = total_seconds_direct.filter(|&v| v > 0) {
        s as u64
    } else {
        let track_sum: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(total_seconds), 0) FROM track_yearly_stats WHERE year = ?1",
                params![selected_year],
                |row| row.get(0),
            )
            .unwrap_or(0);
        track_sum.max(0) as u64
    };

    let mut top_tracks = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT tys.track_id, tys.title, tys.artist, tys.album, tys.duration_seconds,
                        tys.source_type, tys.audio_url,
                        COALESCE(t.cover_url, tys.cover_url) AS cover_url,
                        COALESCE(t.is_favorite, 0) AS is_favorite,
                        t.favorited_at,
                        COALESCE(t.artist_id, tys.artist_id) AS artist_id,
                        COALESCE(t.origin_source, tys.origin_source) AS origin_source,
                        MAX(COALESCE(t.is_explicit, 0), COALESCE(tys.is_explicit, 0)) AS is_explicit,
                        tys.total_seconds
                 FROM track_yearly_stats tys
                 LEFT JOIN tracks t ON t.id = tys.track_id
                 WHERE tys.year = ?1 AND tys.total_seconds > 0
                 ORDER BY tys.total_seconds DESC, tys.title ASC
                 LIMIT 100",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![selected_year], |row| {
                let is_fav = row.get::<_, i64>(8)? != 0;
                let fav_at: Option<i64> = row.get(9)?;
                Ok(YearlyTrackStatItem {
                    track: TrackItem {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        artist: row.get(2)?,
                        album: row.get(3)?,
                        duration_seconds: row.get::<_, i64>(4)?.max(0) as u64,
                        source_type: row.get(5)?,
                        audio_url: row.get(6)?,
                        cover_url: row.get(7)?,
                        is_favorite: is_fav,
                        favorited_at: if is_fav { fav_at } else { None },
                        artist_id: row.get(10)?,
                        origin_source: row.get(11)?,
                        is_explicit: row.get::<_, i64>(12).unwrap_or(0) != 0,
                    },
                    total_seconds: row.get::<_, i64>(13)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;

        for r in rows {
            top_tracks.push(r.map_err(|e| e.to_string())?);
        }
    }

    let mut top_artists = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT artist_name, display_name, artist_id, total_seconds
                 FROM artist_yearly_stats
                 WHERE year = ?1 AND total_seconds > 0
                 ORDER BY total_seconds DESC, artist_name ASC
                 LIMIT 100",
            )
            .map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![selected_year], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, i64>(3)?.max(0) as u64,
                ))
            })
            .map_err(|e| e.to_string())?;

        // Предзагружаем карту обложек артистов одним запросом (убирает N+1 LIKE '%...%' full-table scans)
        let mut artist_cover_index: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        if let Ok(mut cover_stmt) =
            conn.prepare("SELECT artist, cover_url FROM tracks WHERE cover_url IS NOT NULL AND cover_url != ''")
        {
            if let Ok(cover_rows) = cover_stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            }) {
                for pair in cover_rows.flatten() {
                    for part in pair.0.split(',') {
                        let k = part.trim().to_lowercase();
                        if !k.is_empty() {
                            artist_cover_index.entry(k).or_insert_with(|| pair.1.clone());
                        }
                    }
                }
            }
        }

        for r in rows {
            let (key_lower, display_name, mut artist_id, secs) = r.map_err(|e| e.to_string())?;
            let nice_name = if !display_name.trim().is_empty() {
                display_name
            } else {
                key_lower.clone()
            };

            let matched_from_tracks = top_tracks.iter().find(|item| {
                item.track
                    .artist
                    .split(',')
                    .any(|p| p.trim().to_lowercase() == key_lower)
            });

            let mut cover_url = matched_from_tracks.and_then(|item| item.track.cover_url.clone());
            if artist_id.is_none() {
                if let Some(item) = matched_from_tracks {
                    let first_part = item.track.artist.split(',').next().unwrap_or("").trim().to_lowercase();
                    if first_part == key_lower {
                        artist_id = item.track.artist_id.clone();
                    }
                }
            }

            if cover_url.is_none() {
                cover_url = artist_cover_index.get(&key_lower).cloned();
            }

            top_artists.push(YearlyArtistStatItem {
                artist_name: nice_name,
                artist_id,
                cover_url,
                total_seconds: secs,
            });
        }
    }

    Ok(ListeningStatsOverview {
        current_year,
        selected_year,
        available_years,
        total_seconds,
        top_artists,
        top_tracks,
    })
}

pub fn get_artist_listening_time(conn: &Connection, artist_name: &str) -> Result<u64, String> {
    let Some((clean, _)) = primary_artist_for_stats(artist_name) else {
        return Ok(0);
    };
    let secs: Option<i64> = conn
        .query_row(
            "SELECT total_seconds FROM artist_stats WHERE artist_name = ?1",
            params![clean],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(secs.unwrap_or(0).max(0) as u64)
}

// ─── Кросс-платформенный экспорт и импорт базы данных ────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTrackRow {
    #[serde(flatten)]
    pub track: TrackItem,
    #[serde(default)]
    pub play_count: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPlayHistoryRow {
    pub track_id: String,
    pub played_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncArtistStatRow {
    pub artist_name: String,
    pub total_seconds: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncQueueRow {
    pub track_ids: Vec<String>,
    pub current_track_id: Option<String>,
    pub position_sec: u64,
    #[serde(default)]
    pub queue_tracks: Vec<TrackItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrontendSyncPrefs {
    #[serde(default)]
    pub theme_id: Option<String>,
    #[serde(default)]
    pub is_night_mode: Option<bool>,
    #[serde(default)]
    pub wave_settings: Option<serde_json::Value>,
    #[serde(default)]
    pub online_favs: Vec<TrackItem>,
    #[serde(default)]
    pub liked_artists: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AbyssSyncSnapshot {
    pub version: u32,
    pub exported_at: i64,
    pub source_device: String,
    #[serde(default)]
    pub settings: Vec<(String, String)>,
    #[serde(default)]
    pub tracks: Vec<SyncTrackRow>,
    #[serde(default)]
    pub playlists: Vec<PlaylistItem>,
    #[serde(default)]
    pub play_history: Vec<SyncPlayHistoryRow>,
    #[serde(default)]
    pub artist_stats: Vec<SyncArtistStatRow>,
    #[serde(default)]
    pub queue_state: Option<SyncQueueRow>,
    #[serde(default)]
    pub frontend_prefs: FrontendSyncPrefs,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncImportSummary {
    pub source_device: String,
    pub tracks_imported: usize,
    pub playlists_imported: usize,
    pub favorites_imported: usize,
    pub history_imported: usize,
    pub yandex_token_updated: bool,
    pub frontend_prefs: FrontendSyncPrefs,
    #[serde(default)]
    pub replace_online_favs: bool,
}

pub fn export_sync_snapshot(
    conn: &Connection,
    source_device: &str,
    frontend_prefs: FrontendSyncPrefs,
) -> Result<AbyssSyncSnapshot, String> {
    let exported_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let mut settings = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT key, value FROM app_settings")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
            .map_err(|e| e.to_string())?;
        for r in rows {
            let (k, v) = r.map_err(|e| e.to_string())?;
            if k == "widget_pos_x"
                || k == "widget_pos_y"
                || k == "yandex_token"
                || k == "yandex_account_name"
            {
                continue;
            }
            settings.push((k, v));
        }
    }

    let mut tracks = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, title, artist, album, duration_seconds, source_type, audio_url, cover_url, is_favorite, favorited_at, artist_id, origin_source, is_explicit, play_count
                 FROM tracks",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(SyncTrackRow {
                    track: map_track_row(row)?,
                    play_count: row.get::<_, i64>(13)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        for r in rows {
            tracks.push(r.map_err(|e| e.to_string())?);
        }
    }

    let playlists = get_playlists(conn)?;

    let mut play_history = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT track_id, played_at FROM play_history ORDER BY played_at DESC LIMIT 500")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(SyncPlayHistoryRow {
                    track_id: row.get(0)?,
                    played_at: row.get(1)?,
                })
            })
            .map_err(|e| e.to_string())?;
        for r in rows {
            play_history.push(r.map_err(|e| e.to_string())?);
        }
    }

    let mut artist_stats = Vec::new();
    {
        let mut stmt = conn
            .prepare("SELECT artist_name, total_seconds FROM artist_stats")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                Ok(SyncArtistStatRow {
                    artist_name: row.get(0)?,
                    total_seconds: row.get::<_, i64>(1)?.max(0) as u64,
                })
            })
            .map_err(|e| e.to_string())?;
        for r in rows {
            artist_stats.push(r.map_err(|e| e.to_string())?);
        }
    }

    let queue_state = load_queue_state(conn)?.map(|qs| SyncQueueRow {
        track_ids: qs.track_ids,
        current_track_id: qs.current_track_id,
        position_sec: qs.position_sec,
        queue_tracks: qs.queue_tracks,
    });

    Ok(AbyssSyncSnapshot {
        version: 1,
        exported_at,
        source_device: source_device.to_string(),
        settings,
        tracks,
        playlists,
        play_history,
        artist_stats,
        queue_state,
        frontend_prefs,
    })
}

fn is_track_playable_here(track: &TrackItem) -> bool {
    if track.source_type != "local" {
        return true;
    }
    Path::new(&track.audio_url).exists()
}

pub fn import_sync_snapshot(
    conn: &mut Connection,
    snapshot: &AbyssSyncSnapshot,
) -> Result<SyncImportSummary, String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    let yandex_token_updated = false;
    for (k, v) in &snapshot.settings {
        if !matches!(
            k.as_str(),
            "eq_gains"
                | "crossfade_ms"
                | "audio_cache_limit_mb"
                | "loudness_norm"
                | "hide_ai_tracks"
                | "ui_theme_id"
                | "ui_night_mode"
                | "abyss_wave_settings"
        ) {
            continue;
        }
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![k, v],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(ref theme_id) = snapshot.frontend_prefs.theme_id {
        if !theme_id.trim().is_empty() {
            tx.execute(
                "INSERT INTO app_settings (key, value) VALUES ('ui_theme_id', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![theme_id.trim()],
            )
            .map_err(|e| e.to_string())?;
        }
    }
    if let Some(night) = snapshot.frontend_prefs.is_night_mode {
        tx.execute(
            "INSERT INTO app_settings (key, value) VALUES ('ui_night_mode', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![if night { "1" } else { "0" }],
        )
        .map_err(|e| e.to_string())?;
    }
    if let Some(ref wave) = snapshot.frontend_prefs.wave_settings {
        if let Ok(json_str) = serde_json::to_string(wave) {
            tx.execute(
                "INSERT INTO app_settings (key, value) VALUES ('abyss_wave_settings', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![json_str],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    let mut imported_track_ids = std::collections::HashSet::new();
    let mut id_remap = std::collections::HashMap::new();
    let mut tracks_imported = 0usize;
    let mut favorites_imported = 0usize;

    for row in &snapshot.tracks {
        let t = &row.track;
        if !is_track_playable_here(t) {
            continue;
        }
        let actual_id = upsert_track_inner(&tx, t, Some(row.play_count), false)?;
        id_remap.insert(t.id.clone(), actual_id.clone());
        imported_track_ids.insert(actual_id);
        imported_track_ids.insert(t.id.clone());
        tracks_imported += 1;
        if t.is_favorite {
            favorites_imported += 1;
        }
    }

    let base_fav_ms = now_unix_ms();
    for (idx, fav) in snapshot.frontend_prefs.online_favs.iter().enumerate() {
        if !is_track_playable_here(fav) {
            continue;
        }
        let mut fav_copy = fav.clone();
        fav_copy.is_favorite = true;
        if fav_copy.favorited_at.is_none() {
            fav_copy.favorited_at = Some(base_fav_ms - (idx as i64 * 1000));
        }
        let actual_id = upsert_track_inner(&tx, &fav_copy, None, false)?;
        id_remap.insert(fav.id.clone(), actual_id.clone());
        imported_track_ids.insert(actual_id);
        imported_track_ids.insert(fav.id.clone());
    }

    let mut playlists_imported = 0usize;
    for pl in &snapshot.playlists {
        tx.execute(
            "INSERT INTO playlists (id, name, cover_url) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               cover_url = COALESCE(excluded.cover_url, playlists.cover_url)",
            params![pl.id, pl.name, pl.cover_url],
        )
        .map_err(|e| e.to_string())?;
        for tid in &pl.track_ids {
            if imported_track_ids.contains(tid) {
                let resolved_tid = id_remap.get(tid).unwrap_or(tid);
                tx.execute(
                    "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id) VALUES (?1, ?2)",
                    params![pl.id, resolved_tid],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        playlists_imported += 1;
    }

    let mut history_imported = 0usize;
    for h in &snapshot.play_history {
        if !imported_track_ids.contains(&h.track_id) {
            continue;
        }
        let resolved_tid = id_remap.get(&h.track_id).unwrap_or(&h.track_id);
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM play_history WHERE track_id = ?1 AND played_at = ?2 LIMIT 1",
                params![resolved_tid, h.played_at],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if exists.is_none() {
            tx.execute(
                "INSERT INTO play_history (track_id, played_at) VALUES (?1, ?2)",
                params![resolved_tid, h.played_at],
            )
            .map_err(|e| e.to_string())?;
            history_imported += 1;
        }
    }
    tx.execute(
        "DELETE FROM play_history WHERE id NOT IN (SELECT id FROM play_history ORDER BY played_at DESC, id DESC LIMIT 500)",
        [],
    )
    .map_err(|e| e.to_string())?;

    for st in &snapshot.artist_stats {
        tx.execute(
            "INSERT INTO artist_stats (artist_name, total_seconds) VALUES (?1, ?2)
             ON CONFLICT(artist_name) DO UPDATE SET total_seconds = MAX(artist_stats.total_seconds, excluded.total_seconds)",
            params![st.artist_name, st.total_seconds as i64],
        )
        .map_err(|e| e.to_string())?;
    }

    if let Some(ref qs) = snapshot.queue_state {
        let filtered_tracks: Vec<TrackItem> = qs
            .queue_tracks
            .iter()
            .filter(|t| is_track_playable_here(t))
            .take(200)
            .map(|t| {
                let mut cloned = t.clone();
                if let Some(mapped) = id_remap.get(&cloned.id) {
                    cloned.id = mapped.clone();
                }
                cloned
            })
            .collect();
        if !filtered_tracks.is_empty() {
            let valid_ids: Vec<String> = filtered_tracks.iter().map(|t| t.id.clone()).collect();
            let mapped_cur = qs
                .current_track_id
                .as_ref()
                .map(|id| id_remap.get(id).cloned().unwrap_or_else(|| id.clone()));
            let valid_cur = mapped_cur
                .filter(|id| valid_ids.iter().any(|vid| vid == id));
            let ids_json = serde_json::to_string(&valid_ids).map_err(|e| e.to_string())?;
            let queue_json = serde_json::to_string(&filtered_tracks).map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO queue_state (id, track_ids, current_track_id, position_sec, queue_json)
                 VALUES (1, ?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET
                   track_ids = excluded.track_ids,
                   current_track_id = excluded.current_track_id,
                   position_sec = excluded.position_sec,
                   queue_json = excluded.queue_json",
                params![ids_json, valid_cur, qs.position_sec as i64, queue_json],
            )
            .map_err(|e| e.to_string())?;
        }
    }

    tx.commit().map_err(|e| e.to_string())?;

    let mut cleaned_prefs = snapshot.frontend_prefs.clone();
    cleaned_prefs.online_favs.retain(is_track_playable_here);

    Ok(SyncImportSummary {
        source_device: snapshot.source_device.clone(),
        tracks_imported,
        playlists_imported,
        favorites_imported,
        history_imported,
        yandex_token_updated,
        frontend_prefs: cleaned_prefs,
        replace_online_favs: false,
    })
}

// ─── Хелперы для Cloud-First V2 (Supabase раздельные таблицы + Handoff) ──────

pub fn get_or_create_device_id(conn: &Connection) -> Result<String, String> {
    if let Some(existing) = get_setting(conn, "cloud_device_id")? {
        if !existing.trim().is_empty() {
            return Ok(existing);
        }
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    let new_id = format!("dev-{:x}-{:x}", nanos, pid);
    set_setting(conn, "cloud_device_id", &new_id)?;
    Ok(new_id)
}

pub fn get_all_playlists_with_tracks(
    conn: &Connection,
) -> Result<Vec<(PlaylistItem, Vec<TrackItem>)>, String> {
    let playlists = get_playlists(conn)?;
    if playlists.is_empty() {
        return Ok(Vec::new());
    }
    let mut track_lists: std::collections::HashMap<String, Vec<TrackItem>> =
        std::collections::HashMap::with_capacity(playlists.len());
    {
        let mut stmt = conn
            .prepare(
                "SELECT t.id, t.title, t.artist, t.album, t.duration_seconds,
                        t.source_type, t.audio_url, t.cover_url, t.is_favorite,
                        t.favorited_at, t.artist_id, t.origin_source, t.is_explicit, pt.playlist_id
                 FROM playlist_tracks pt
                 JOIN tracks t ON t.id = pt.track_id
                 ORDER BY pt.rowid ASC",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let item = map_track_row(row)?;
                let pid: String = row.get(13)?;
                Ok((pid, item))
            })
            .map_err(|e| e.to_string())?;
        for r in rows {
            let (pid, item) = r.map_err(|e| e.to_string())?;
            track_lists.entry(pid).or_default().push(item);
        }
    }
    let mut out = Vec::with_capacity(playlists.len());
    for pl in playlists {
        let tracks = track_lists.remove(&pl.id).unwrap_or_default();
        out.push((pl, tracks));
    }
    Ok(out)
}

pub fn get_playlist_with_tracks(
    conn: &Connection,
    playlist_id: &str,
) -> Result<Option<(PlaylistItem, Vec<TrackItem>)>, String> {
    let header: Option<(String, String, Option<String>)> = conn
        .query_row(
            "SELECT id, name, cover_url FROM playlists WHERE id = ?1",
            params![playlist_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((id, name, cover_url)) = header else {
        return Ok(None);
    };
    let tracks = get_playlist_tracks(conn, &id)?;
    let track_ids = tracks.iter().map(|t| t.id.clone()).collect();
    Ok(Some((
        PlaylistItem {
            id,
            name,
            cover_url,
            track_ids,
        },
        tracks,
    )))
}

pub fn get_all_favorite_online_tracks(conn: &Connection) -> Result<Vec<TrackItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, artist, album, duration_seconds, source_type, audio_url, cover_url, is_favorite, favorited_at, artist_id, origin_source, is_explicit
             FROM tracks
             WHERE source_type != 'local' AND is_favorite = 1
             ORDER BY COALESCE(favorited_at, 0) DESC, rowid DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], map_track_row)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn get_all_favorite_tracks(conn: &Connection) -> Result<Vec<TrackItem>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, artist, album, duration_seconds, source_type, audio_url, cover_url, is_favorite, favorited_at, artist_id, origin_source, is_explicit
             FROM tracks
             WHERE is_favorite = 1
             ORDER BY COALESCE(favorited_at, 0) DESC, rowid DESC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], map_track_row)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn get_play_history_rows(conn: &Connection) -> Result<Vec<SyncPlayHistoryRow>, String> {
    let mut stmt = conn
        .prepare("SELECT track_id, played_at FROM play_history ORDER BY played_at DESC LIMIT 500")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SyncPlayHistoryRow {
                track_id: row.get(0)?,
                played_at: row.get(1)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn get_artist_stats_rows(conn: &Connection) -> Result<Vec<SyncArtistStatRow>, String> {
    let mut stmt = conn
        .prepare("SELECT artist_name, total_seconds FROM artist_stats")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |row| {
            Ok(SyncArtistStatRow {
                artist_name: row.get(0)?,
                total_seconds: row.get::<_, i64>(1)?.max(0) as u64,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudUserPrefsData {
    pub theme_id: Option<String>,
    pub is_night_mode: Option<bool>,
    pub wave_settings: Option<serde_json::Value>,
    #[serde(default)]
    pub liked_artists: Vec<String>,
    pub eq_gains: Option<Vec<f32>>,
    pub crossfade_ms: Option<u32>,
    #[serde(default)]
    pub play_history: Vec<SyncPlayHistoryRow>,
    #[serde(default)]
    pub artist_stats: Vec<SyncArtistStatRow>,
    #[serde(default)]
    pub disliked_tracks: Vec<SyncDislikedRow>,
    pub hide_ai_tracks: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct CloudPlaylistRowData {
    pub id: String,
    pub name: String,
    pub cover_url: Option<String>,
    pub tracks: Vec<TrackItem>,
    pub deleted: bool,
}

pub fn apply_cloud_v2_to_cache(
    conn: &mut Connection,
    fav_rows: &[(TrackItem, bool)],
    favs_fetched: bool,
    playlist_rows: &[CloudPlaylistRowData],
    prefs_opt: Option<&CloudUserPrefsData>,
) -> Result<SyncImportSummary, String> {
    let tx = conn.transaction().map_err(|e| e.to_string())?;

    let mut tracks_imported = 0usize;
    let mut favorites_imported = 0usize;
    let mut online_favs = Vec::new();
    let mut imported_track_ids = std::collections::HashSet::new();
    let mut id_remap = std::collections::HashMap::new();

    if favs_fetched {
        tx.execute(
            "UPDATE tracks SET is_favorite = 0, favorited_at = NULL WHERE source_type != 'local'",
            [],
        )
        .map_err(|e| e.to_string())?;
    }

    let base_fav_ms = now_unix_ms();
    for (idx, (t, is_liked)) in fav_rows.iter().enumerate() {
        if !is_track_playable_here(t) {
            continue;
        }
        let mut item = t.clone();
        item.is_favorite = *is_liked;
        if *is_liked {
            if item.favorited_at.is_none() {
                item.favorited_at = Some(base_fav_ms - (idx as i64 * 1000));
            }
        } else {
            item.favorited_at = None;
        }
        let actual_id = upsert_track_inner(&tx, &item, None, true)?;
        id_remap.insert(t.id.clone(), actual_id.clone());
        imported_track_ids.insert(actual_id);
        imported_track_ids.insert(t.id.clone());
        tracks_imported += 1;
        if *is_liked {
            favorites_imported += 1;
            if item.source_type != "local" {
                online_favs.push(item);
            }
        }
    }

    online_favs.sort_by(|a, b| b.favorited_at.unwrap_or(0).cmp(&a.favorited_at.unwrap_or(0)));

    let mut playlists_imported = 0usize;
    for pl in playlist_rows {
        if pl.deleted {
            tx.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?1", params![pl.id])
                .map_err(|e| e.to_string())?;
            tx.execute("DELETE FROM playlists WHERE id = ?1", params![pl.id])
                .map_err(|e| e.to_string())?;
            continue;
        }
        tx.execute(
            "INSERT INTO playlists (id, name, cover_url) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               cover_url = COALESCE(excluded.cover_url, playlists.cover_url)",
            params![pl.id, pl.name, pl.cover_url],
        )
        .map_err(|e| e.to_string())?;

        tx.execute("DELETE FROM playlist_tracks WHERE playlist_id = ?1", params![pl.id])
            .map_err(|e| e.to_string())?;

        for t in &pl.tracks {
            if !is_track_playable_here(t) {
                continue;
            }
            let actual_track_id = upsert_track_inner(&tx, t, None, false)?;
            id_remap.insert(t.id.clone(), actual_track_id.clone());
            imported_track_ids.insert(actual_track_id.clone());
            tx.execute(
                "INSERT OR IGNORE INTO playlist_tracks (playlist_id, track_id) VALUES (?1, ?2)",
                params![pl.id, actual_track_id],
            )
            .map_err(|e| e.to_string())?;
        }
        playlists_imported += 1;
    }

    let mut history_imported = 0usize;
    let mut frontend_prefs = FrontendSyncPrefs {
        online_favs,
        ..Default::default()
    };

    if let Some(p) = prefs_opt {
        frontend_prefs.theme_id = p.theme_id.clone();
        frontend_prefs.is_night_mode = p.is_night_mode;
        frontend_prefs.wave_settings = p.wave_settings.clone();
        frontend_prefs.liked_artists = p.liked_artists.clone();

        if let Some(ref theme_id) = p.theme_id {
            if !theme_id.trim().is_empty() {
                tx.execute(
                    "INSERT INTO app_settings (key, value) VALUES ('ui_theme_id', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![theme_id.trim()],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        if let Some(night) = p.is_night_mode {
            tx.execute(
                "INSERT INTO app_settings (key, value) VALUES ('ui_night_mode', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![if night { "1" } else { "0" }],
            )
            .map_err(|e| e.to_string())?;
        }
        if let Some(ref wave) = p.wave_settings {
            if let Ok(json_str) = serde_json::to_string(wave) {
                tx.execute(
                    "INSERT INTO app_settings (key, value) VALUES ('abyss_wave_settings', ?1)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![json_str],
                )
                .map_err(|e| e.to_string())?;
            }
        }

        if let Some(ref raw_eq) = p.eq_gains {
            if let Some(migrated) = crate::audio::migrate_eq_gains(raw_eq) {
                if let Ok(json) = serde_json::to_string(&migrated) {
                    tx.execute(
                        "INSERT INTO app_settings (key, value) VALUES ('eq_gains', ?1)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                        params![json],
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }
        if let Some(cf) = p.crossfade_ms {
            tx.execute(
                "INSERT INTO app_settings (key, value) VALUES ('crossfade_ms', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![cf.to_string()],
            )
            .map_err(|e| e.to_string())?;
        }

        for h in &p.play_history {
            let resolved_tid = id_remap.get(&h.track_id).unwrap_or(&h.track_id);
            let known_in_db = imported_track_ids.contains(resolved_tid)
                || tx
                    .query_row(
                        "SELECT 1 FROM tracks WHERE id = ?1 LIMIT 1",
                        params![resolved_tid],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()
                    .ok()
                    .flatten()
                    .is_some();
            if !known_in_db {
                continue;
            }
            let exists: Option<i64> = tx
                .query_row(
                    "SELECT 1 FROM play_history WHERE track_id = ?1 AND played_at = ?2 LIMIT 1",
                    params![resolved_tid, h.played_at],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            if exists.is_none() {
                tx.execute(
                    "INSERT INTO play_history (track_id, played_at) VALUES (?1, ?2)",
                    params![resolved_tid, h.played_at],
                )
                .map_err(|e| e.to_string())?;
                history_imported += 1;
            }
        }
        for st in &p.artist_stats {
            tx.execute(
                "INSERT INTO artist_stats (artist_name, total_seconds) VALUES (?1, ?2)
                 ON CONFLICT(artist_name) DO UPDATE SET total_seconds = MAX(artist_stats.total_seconds, excluded.total_seconds)",
                params![st.artist_name, st.total_seconds as i64],
            )
            .map_err(|e| e.to_string())?;
        }
        let fallback_disliked_ts = now_unix_ms();
        for d in &p.disliked_tracks {
            let tid = d.track_id.trim();
            let mk = d.meta_key.trim();
            if tid.is_empty() && mk.is_empty() {
                continue;
            }
            let pk = if tid.is_empty() { mk } else { tid };
            let ts = if d.disliked_at > 0 {
                d.disliked_at
            } else {
                fallback_disliked_ts
            };
            let _ = tx.execute(
                "INSERT OR IGNORE INTO disliked_tracks (track_id, meta_key, artist, title, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![pk, mk, d.artist.trim(), d.title.trim(), ts],
            );
            crate::providers::mark_wave_track_disliked_full(tid, &d.artist, &d.title);
        }
        if let Some(hide_ai) = p.hide_ai_tracks {
            tx.execute(
                "INSERT INTO app_settings (key, value) VALUES ('hide_ai_tracks', ?1)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![if hide_ai { "1" } else { "0" }],
            )
            .map_err(|e| e.to_string())?;
            crate::importer::set_hide_ai_tracks(hide_ai);
        }
        tx.execute(
            "DELETE FROM play_history WHERE id NOT IN (SELECT id FROM play_history ORDER BY played_at DESC, id DESC LIMIT 500)",
            [],
        )
        .map_err(|e| e.to_string())?;
    }

    tx.commit().map_err(|e| e.to_string())?;

    Ok(SyncImportSummary {
        source_device: "Supabase Cloud".to_string(),
        tracks_imported,
        playlists_imported,
        favorites_imported,
        history_imported,
        yandex_token_updated: false,
        frontend_prefs,
        replace_online_favs: favs_fetched,
    })
}