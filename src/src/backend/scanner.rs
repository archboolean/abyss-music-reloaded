use std::fs;
use std::path::{Path, PathBuf};
use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::Accessor;
use walkdir::WalkDir;
use crate::models::TrackItem;

const SUPPORTED_EXT: &[&str] = &["mp3", "flac", "wav", "ogg", "m4a", "aac"];

pub fn prepare_covers_cache_dir(preferred: Option<&Path>) -> Option<PathBuf> {
    let dir = match preferred {
        Some(p) => p.to_path_buf(),
        None => {
            let base = std::env::var_os("LOCALAPPDATA")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)?;
            base.join("abyss-music").join("covers")
        }
    };
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn scan_single_file(path: &Path, covers_dir: Option<&Path>) -> Option<TrackItem> {
    if !path.is_file() {
        return None;
    }
    let ext_ok = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| SUPPORTED_EXT.contains(&e.to_lowercase().as_str()))
        .unwrap_or(false);
    if !ext_ok {
        return None;
    }
    let cache_dir = prepare_covers_cache_dir(covers_dir);
    Some(read_track_metadata(path, cache_dir.as_deref()))
}

pub fn scan_directory(dir_path: &str, covers_dir: Option<&Path>) -> Vec<TrackItem> {
    let mut tracks = Vec::new();
    let cache_dir = prepare_covers_cache_dir(covers_dir);

    for entry in WalkDir::new(dir_path).into_iter().filter_map(|e| e.ok()) {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let ext_ok = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| SUPPORTED_EXT.contains(&e.to_lowercase().as_str()))
            .unwrap_or(false);

        if !ext_ok {
            continue;
        }

        tracks.push(read_track_metadata(path, cache_dir.as_deref()));
    }

    tracks
}

fn read_track_metadata(path: &Path, cache_dir: Option<&Path>) -> TrackItem {
    let path_str = path.to_string_lossy().to_string();
    #[cfg(target_os = "windows")]
    let hash_key = path_str.to_lowercase();
    #[cfg(not(target_os = "windows"))]
    let hash_key = path_str.clone();
    let hash = format!("{:x}", md5::compute(hash_key.as_bytes()));
    let fallback_title = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Без названия")
        .to_string();

    if let Ok(tagged_file) = Probe::open(path)
        .and_then(|p| p.options(ParseOptions::new().read_cover_art(true)).read())
    {
        let duration_seconds = tagged_file.properties().duration().as_secs();
        let tag = tagged_file.primary_tag().or_else(|| tagged_file.first_tag());

        let title = tag
            .and_then(|t| t.title().map(|s| s.to_string()))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(fallback_title);

        let artist = tag
            .and_then(|t| t.artist().map(|s| s.to_string()))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Локальный исполнитель".to_string());

        let album = tag
            .and_then(|t| t.album().map(|s| s.to_string()))
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Локальная медиатека".to_string());

        let cover_url = tag
            .and_then(|t| t.pictures().first())
            .and_then(|pic| {
                let dir = cache_dir?;
                let ext = match pic.mime_type().map(|m| m.as_str()) {
                    Some("image/png") => "png",
                    Some("image/webp") => "webp",
                    Some("image/gif") => "gif",
                    Some("image/bmp") => "bmp",
                    _ => "jpg",
                };
                let cover_path = dir.join(format!("{}.{}", hash, ext));
                if !cover_path.exists() {
                    let unique = format!(
                        "{}-{}-{}.tmp",
                        hash,
                        std::process::id(),
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_nanos())
                            .unwrap_or(0)
                    );
                    let tmp_path = dir.join(unique);
                    if fs::write(&tmp_path, pic.data()).is_ok() {
                        if fs::rename(&tmp_path, &cover_path).is_err() {
                            let _ = fs::remove_file(&tmp_path);
                            if !cover_path.exists() {
                                return None;
                            }
                        }
                    } else {
                        let _ = fs::remove_file(&tmp_path);
                        return None;
                    }
                }
                Some(cover_path.to_string_lossy().to_string())
            });

        return TrackItem {
            id: format!("local-{}", hash),
            title,
            artist,
            album,
            duration_seconds,
            source_type: "local".to_string(),
            audio_url: path_str,
            cover_url,
            is_favorite: false,
            favorited_at: None,
            artist_id: None,
            origin_source: Some("local".to_string()),
            is_explicit: false,
        };
    }

    TrackItem {
        id: format!("local-{}", hash),
        title: fallback_title,
        artist: "Локальный исполнитель".to_string(),
        album: "Локальная медиатека".to_string(),
        duration_seconds: 0,
        source_type: "local".to_string(),
        audio_url: path_str,
        cover_url: None,
        is_favorite: false,
        favorited_at: None,
        artist_id: None,
        origin_source: Some("local".to_string()),
        is_explicit: false,
    }
}