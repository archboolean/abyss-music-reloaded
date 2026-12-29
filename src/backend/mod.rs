pub mod audio;
pub mod db;
pub mod discord_rpc;
pub mod global_hotkeys;
pub mod importer;
pub mod media_controls;
pub mod models;
pub mod providers;
pub mod rooms;
pub mod scanner;
pub mod sync;
pub mod updater;

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

use rusqlite::Connection;

use crate::events::{BackendEvent, EventBus, ToastKind};
use audio::AudioPlayer;
use db::{FrontendSyncPrefs, QueueState};
use discord_rpc::{DiscordRpcClient, DiscordRpcPayload};
use media_controls::MediaControlsManager;
use models::{PlaybackStatus, PlaylistItem, TrackItem};
use rooms::{RoomPermissions, RoomQueueEntry};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

struct BoundedSeenSet {
    set: HashSet<String>,
    order: VecDeque<String>,
}

impl BoundedSeenSet {
    fn new() -> Self {
        Self {
            set: HashSet::new(),
            order: VecDeque::new(),
        }
    }

    fn insert(&mut self, id: String) {
        if id.is_empty() || self.set.contains(&id) {
            return;
        }
        if self.order.len() >= 3000 {
            if let Some(old) = self.order.pop_front() {
                self.set.remove(&old);
            }
        }
        self.set.insert(id.clone());
        self.order.push_back(id);
    }

    fn clear(&mut self) {
        self.set.clear();
        self.order.clear();
    }
}

static EXTERNAL_WAVE_SEEN: OnceLock<Mutex<BoundedSeenSet>> = OnceLock::new();

#[derive(Debug, Clone)]
pub struct ResetAccountOptions {
    pub clear_library_and_history: bool,
    pub reset_preferences: bool,
    pub clear_audio_cache: bool,
    pub logout_yandex: bool,
}

#[derive(Clone)]
pub struct Backend {
    pub db: Arc<Mutex<Connection>>,
    pub player: Arc<Mutex<AudioPlayer>>,
    pub active_track: Arc<Mutex<Option<TrackItem>>>,
    pub media: Arc<MediaControlsManager>,
    pub discord_rpc: Arc<DiscordRpcClient>,
    pub bus: EventBus,
    pub app_dir: PathBuf,
}

impl Backend {
    pub fn new(bus: EventBus, hwnd_ptr: Option<usize>) -> Result<Self, String> {
        let app_dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("abyss-music");
        let _ = std::fs::create_dir_all(&app_dir);

        let covers_dir = app_dir.join("covers");
        let _ = std::fs::create_dir_all(&covers_dir);
        let cache_dir = app_dir.join("audio_cache");
        let _ = std::fs::create_dir_all(&cache_dir);

        let audio_player = AudioPlayer::new(cache_dir)?;
        let conn = db::init_database_at(&app_dir)?;

        // Restore persisted audio DSP settings
        if let Ok(Some(saved_eq)) = db::get_setting(&conn, "eq_gains") {
            if let Ok(arr) = serde_json::from_str::<[f32; 5]>(&saved_eq) {
                audio_player.set_eq_gains(arr);
            }
        }
        if let Ok(Some(saved_cf)) = db::get_setting(&conn, "crossfade_ms") {
            if let Ok(ms) = saved_cf.parse::<u32>() {
                audio_player.set_crossfade_ms(ms);
            }
        }
        if let Ok(Some(saved_cache_mb)) = db::get_setting(&conn, "audio_cache_limit_mb") {
            if let Ok(mb) = saved_cache_mb.parse::<u64>() {
                audio::set_max_cache_mb(mb);
            }
        }
        if let Ok(Some(saved_norm)) = db::get_setting(&conn, "loudness_norm") {
            audio::set_loudness_norm(saved_norm == "1" || saved_norm.eq_ignore_ascii_case("true"));
        }
        match db::get_setting(&conn, "hide_ai_tracks").ok().flatten() {
            Some(val) => {
                importer::set_hide_ai_tracks(val == "1" || val.eq_ignore_ascii_case("true"));
            }
            None => {
                importer::set_hide_ai_tracks(true);
            }
        }

        // Hydrate My Wave dislike & seen history (including EXTERNAL_WAVE_SEEN 3000-track ring!)
        let (disliked_ids, disliked_meta) = db::load_disliked_tracks(&conn);
        let (seen_ids, seen_meta) = db::load_wave_seen_history(&conn);
        if let Ok(mut ext) = EXTERNAL_WAVE_SEEN
            .get_or_init(|| Mutex::new(BoundedSeenSet::new()))
            .lock()
        {
            for id in &seen_ids {
                ext.insert(id.clone());
            }
        }
        providers::hydrate_wave_memory(disliked_ids, disliked_meta, seen_ids, seen_meta);

        let media = MediaControlsManager::new(bus.clone(), hwnd_ptr);
        let discord_rpc = DiscordRpcClient::new();
        global_hotkeys::start_global_hotkeys(bus.clone());

        Ok(Self {
            db: Arc::new(Mutex::new(conn)),
            player: Arc::new(Mutex::new(audio_player)),
            active_track: Arc::new(Mutex::new(None)),
            media: Arc::new(media),
            discord_rpc: Arc::new(discord_rpc),
            bus,
            app_dir,
        })
    }

    pub fn load_app_icon_data(icon_id: &str) -> Option<egui::IconData> {
        let bytes: &[u8] = match icon_id.trim() {
            "violet" => include_bytes!("../../assets/icons/violet.png"),
            "obsidian" => include_bytes!("../../assets/icons/obsidian.png"),
            _ => include_bytes!("../../assets/icons/silver.png"),
        };
        let img = image::load_from_memory(bytes).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        Some(egui::IconData {
            rgba: img.into_raw(),
            width: w,
            height: h,
        })
    }

    fn apply_persisted_audio_settings(&self) {
        let (saved_eq, saved_cf, saved_cache_mb, saved_norm, saved_hide_ai) = {
            let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
            (
                db::get_setting(&conn, "eq_gains").ok().flatten(),
                db::get_setting(&conn, "crossfade_ms").ok().flatten(),
                db::get_setting(&conn, "audio_cache_limit_mb").ok().flatten(),
                db::get_setting(&conn, "loudness_norm").ok().flatten(),
                db::get_setting(&conn, "hide_ai_tracks").ok().flatten(),
            )
        };
        if saved_eq.is_some() || saved_cf.is_some() {
            let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(eq_str) = saved_eq {
                if let Ok(arr) = serde_json::from_str::<[f32; 5]>(&eq_str) {
                    player.set_eq_gains(arr);
                }
            }
            if let Some(cf_str) = saved_cf {
                if let Ok(ms) = cf_str.parse::<u32>() {
                    player.set_crossfade_ms(ms);
                }
            }
        }
        if let Some(mb_str) = saved_cache_mb {
            if let Ok(mb) = mb_str.parse::<u64>() {
                audio::set_max_cache_mb(mb);
            }
        }
        if let Some(norm_str) = saved_norm {
            audio::set_loudness_norm(norm_str == "1" || norm_str.eq_ignore_ascii_case("true"));
        }
        if let Some(ai_str) = saved_hide_ai {
            importer::set_hide_ai_tracks(ai_str == "1" || ai_str.eq_ignore_ascii_case("true"));
        }
    }

    pub fn get_setting(&self, key: &str) -> Option<String> {
        let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db::get_setting(&conn, key).ok().flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) {
        let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let _ = db::set_setting(&conn, key, value);
    }

    pub fn yandex_token(&self) -> Option<String> {
        self.get_setting("yandex_token")
            .filter(|t| !t.trim().is_empty())
    }

    pub fn load_initial_data_async(&self) {
        let this = self.clone();
        thread::spawn(move || {
            let (tracks, favorite_online, playlists, recent, top, token_opt, acc_name, migrated_uid) = {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                let tracks = db::get_all_tracks(&conn).unwrap_or_default();
                let favorite_online = db::get_all_favorite_online_tracks(&conn).unwrap_or_default();
                let playlists = db::get_playlists(&conn).unwrap_or_default();
                let recent = db::get_recent_tracks(&conn, 24).unwrap_or_default();
                let top = db::get_top_tracks(&conn, 24).unwrap_or_default();
                let token_opt = db::get_setting(&conn, "yandex_token").ok().flatten();
                let acc_name = db::get_setting(&conn, "yandex_account_name").ok().flatten();
                let migrated_uid = db::get_setting(&conn, "yandex_migrated_uid").ok().flatten();
                (tracks, favorite_online, playlists, recent, top, token_opt, acc_name, migrated_uid)
            };

            let (eq_gains, crossfade_ms, cache_dir) = {
                let player = this.player.lock().unwrap_or_else(|e| e.into_inner());
                (
                    player.get_eq_gains().to_vec(),
                    player.get_crossfade_ms() as u64,
                    player.cache_dir().to_path_buf(),
                )
            };

            let cache_size_mb = audio::get_cache_size_bytes(&cache_dir) as f64 / (1024.0 * 1024.0);
            let cache_limit_mb = audio::get_max_cache_mb();
            let loudness_norm = audio::get_loudness_norm();
            let hide_ai_tracks = importer::get_hide_ai_tracks();

            this.bus.send(BackendEvent::InitialDataLoaded {
                tracks,
                favorite_online,
                playlists,
                recent,
                top,
                eq_gains,
                crossfade_ms,
                cache_size_mb,
                cache_limit_mb,
                loudness_norm,
                hide_ai_tracks,
            });

            let is_authorized = token_opt.as_deref().map(|t| !t.trim().is_empty()).unwrap_or(false);
            let is_migrated = migrated_uid.is_some();
            this.bus.send(BackendEvent::YandexAuthStatus {
                is_authorized,
                account_name: acc_name,
                is_migrated,
            });
        });
    }

    // ── Direct low-latency playback controls ────────────────────────────────

    pub fn playback_status(&self) -> PlaybackStatus {
        let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
        player.status()
    }

    pub fn play_track_async(&self, track: TrackItem, allow_crossfade: bool) {
        let this = self.clone();
        thread::spawn(move || {
            let ym_token = this.yandex_token();
            let fallback_meta = Some((
                track.artist.clone(),
                track.title.clone(),
                track.duration_seconds,
            ));

            // Record play & upsert track
            {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                let _ = db::upsert_single_track(&conn, &track);
                let _ = db::record_play_with_url(&conn, &track.id, Some(&track.audio_url));
            }
            {
                let mut active = this.active_track.lock().unwrap_or_else(|e| e.into_inner());
                *active = Some(track.clone());
            }

            // Update OS media metadata immediately
            this.media.set_metadata(
                track.title.clone(),
                track.artist.clone(),
                track.album.clone(),
                track.cover_url.clone(),
                track.duration_seconds,
            );

            let prep_rx = {
                let player = this.player.lock().unwrap_or_else(|e| e.into_inner());
                player.play_file_async_prep(
                    &track.audio_url,
                    ym_token.as_deref(),
                    allow_crossfade,
                    fallback_meta,
                )
            };

            let res = match prep_rx {
                Ok(rx) => match rx.recv() {
                    Ok(Ok(_)) => Ok(()),
                    Ok(Err(e)) => Err(e),
                    Err(e) => Err(format!("Аудиопоток прерван: {}", e)),
                },
                Err(e) => Err(e),
            };

            this.bus.send(BackendEvent::PlaybackStarted {
                track_id: track.id,
                ok: res,
            });
        });
    }

    pub fn pause(&self) {
        let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
        player.pause();
    }

    pub fn resume(&self) {
        let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
        player.resume();
    }

    pub fn stop(&self) {
        let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
        player.stop();
        self.media.set_stopped();
    }

    pub fn seek(&self, seconds: u64) {
        let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
        let _ = player.seek(seconds);
    }

    pub fn set_volume(&self, volume: f32) {
        let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
        player.set_volume(volume.clamp(0.0, 1.0));
    }

    pub fn toggle_mute(&self) -> bool {
        let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
        player.toggle_mute()
    }

    pub fn prefetch_track_async(&self, audio_url: String) {
        let this = self.clone();
        thread::spawn(move || {
            let ym_token = this.yandex_token();
            let player = this.player.lock().unwrap_or_else(|e| e.into_inner());
            player.prefetch_track(&audio_url, ym_token.as_deref());
        });
    }

    pub fn load_vocal_envelope_async(&self, audio_url: String) {
        if audio_url.trim().is_empty() {
            return;
        }
        let cache_dir = {
            let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
            player.cache_dir().to_path_buf()
        };
        let bus = self.bus.clone();
        thread::spawn(move || {
            if let Ok(envelope) = audio::analyze_track_vocal_envelope(&cache_dir, &audio_url) {
                bus.send(BackendEvent::VocalEnvelopeLoaded {
                    audio_url,
                    envelope,
                });
            }
        });
    }

    // ── DSP / Equalizer / Cache ─────────────────────────────────────────────

    pub fn set_eq_gains(&self, gains: [f32; 5]) {
        {
            let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
            player.set_eq_gains(gains);
        }
        if let Ok(json_str) = serde_json::to_string(&gains) {
            self.set_setting("eq_gains", &json_str);
        }
    }

    pub fn set_crossfade_ms(&self, ms: u32) {
        let clamped = ms.min(8000);
        {
            let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
            player.set_crossfade_ms(clamped);
        }
        self.set_setting("crossfade_ms", &clamped.to_string());
    }

    pub fn set_loudness_norm(&self, enabled: bool) {
        audio::set_loudness_norm(enabled);
        self.set_setting("loudness_norm", if enabled { "1" } else { "0" });
    }

    pub fn set_hide_ai_tracks(&self, enabled: bool) {
        importer::set_hide_ai_tracks(enabled);
        self.set_setting("hide_ai_tracks", if enabled { "1" } else { "0" });
    }

    pub fn set_cache_limit_mb(&self, mb: u64) {
        audio::set_max_cache_mb(mb);
        self.set_setting("audio_cache_limit_mb", &mb.to_string());
        let cache_dir = {
            let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
            player.cache_dir().to_path_buf()
        };
        let bus = self.bus.clone();
        thread::spawn(move || {
            audio::prune_cache(&cache_dir);
            let mb_now = audio::get_cache_size_bytes(&cache_dir) as f64 / (1024.0 * 1024.0);
            bus.send(BackendEvent::CacheSizeUpdated(mb_now));
        });
    }

    pub fn clear_audio_cache_async(&self) {
        let cache_dir = {
            let player = self.player.lock().unwrap_or_else(|e| e.into_inner());
            player.cache_dir().to_path_buf()
        };
        let bus = self.bus.clone();
        thread::spawn(move || {
            let _ = audio::clear_cache_dir(&cache_dir);
            let mb_now = audio::get_cache_size_bytes(&cache_dir) as f64 / (1024.0 * 1024.0);
            bus.send(BackendEvent::CacheSizeUpdated(mb_now));
            bus.send(BackendEvent::Toast {
                kind: ToastKind::Success,
                message: "Аудиокэш очищен".to_string(),
            });
        });
    }

    // ── Library / Favorites / Playlists ─────────────────────────────────────

    pub fn scan_folder_async(&self, folder_path: String) {
        let this = self.clone();
        thread::spawn(move || {
            let covers_dir = scanner::prepare_covers_cache_dir(Some(&this.app_dir.join("covers")));
            let scanned = scanner::scan_directory(&folder_path, covers_dir.as_deref());
            let count = scanned.len();
            let all_tracks = {
                let mut conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                let _ = db::upsert_tracks(&mut conn, &scanned);
                db::get_all_tracks(&conn).unwrap_or_default()
            };
            this.bus.send(BackendEvent::FolderScanned(all_tracks));
            this.bus.send(BackendEvent::Toast {
                kind: ToastKind::Success,
                message: format!("Просканировано треков: {}", count),
            });
        });
    }

    pub fn set_track_favorite(&self, track: &TrackItem, is_favorite: bool) {
        let mut fav_track = track.clone();
        let ts = if is_favorite {
            Some(fav_track.favorited_at.filter(|&v| v > 0).unwrap_or_else(db::now_unix_ms))
        } else {
            None
        };
        fav_track.is_favorite = is_favorite;
        fav_track.favorited_at = ts;
        {
            let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let _ = db::upsert_single_track(&conn, &fav_track);
            let _ = db::set_track_favorite(&conn, &fav_track.id, is_favorite, ts, Some(&fav_track));
        }
        if fav_track.source_type != "local" {
            if let Some(token) = self.yandex_token() {
                thread::spawn(move || {
                    if let Ok(uid) = providers::get_yandex_account_uid(&token) {
                        let _ = sync::cloud_push_favorite(&token, &uid, &fav_track, is_favorite);
                    }
                });
            }
        }
    }

    fn push_playlist_cloud_bg(&self, playlist_id: &str, deleted_name: Option<String>, deleted: bool) {
        let Some(token) = self.yandex_token() else {
            return;
        };
        let pid = playlist_id.to_string();
        let this = self.clone();
        thread::spawn(move || {
            let pl_opt = if deleted {
                Some((
                    PlaylistItem {
                        id: pid,
                        name: deleted_name.unwrap_or_default(),
                        cover_url: None,
                        track_ids: Vec::new(),
                    },
                    Vec::new(),
                ))
            } else {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                db::get_playlist_with_tracks(&conn, &pid).ok().flatten()
            };
            if let Some((pl, tracks)) = pl_opt {
                if let Ok(uid) = providers::get_yandex_account_uid(&token) {
                    let _ = sync::cloud_push_playlist(&token, &uid, &pl, &tracks, deleted);
                }
            }
        });
    }

    pub fn create_playlist(&self, id: &str, name: &str) -> Result<PlaylistItem, String> {
        let res = {
            let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
            db::create_playlist(&conn, id, name)
        };
        if res.is_ok() {
            self.push_playlist_cloud_bg(id, None, false);
        }
        res
    }

    pub fn rename_playlist(&self, id: &str, name: &str) -> Result<(), String> {
        let res = {
            let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
            db::rename_playlist(&conn, id, name)
        };
        if res.is_ok() {
            self.push_playlist_cloud_bg(id, None, false);
        }
        res
    }

    pub fn delete_playlist(&self, id: &str) -> Result<(), String> {
        let res = {
            let mut conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
            db::delete_playlist(&mut conn, id)
        };
        if res.is_ok() {
            self.push_playlist_cloud_bg(id, Some(String::new()), true);
        }
        res
    }

    pub fn add_track_to_playlist(&self, playlist_id: &str, track: &TrackItem) -> Result<(), String> {
        let res = {
            let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let actual_id = db::upsert_single_track(&conn, track)?;
            db::add_track_to_playlist(&conn, playlist_id, &actual_id)
        };
        if res.is_ok() {
            self.push_playlist_cloud_bg(playlist_id, None, false);
        }
        res
    }

    pub fn remove_track_from_playlist(&self, playlist_id: &str, track_id: &str) -> Result<(), String> {
        let res = {
            let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
            db::remove_track_from_playlist(&conn, playlist_id, track_id)
        };
        if res.is_ok() {
            self.push_playlist_cloud_bg(playlist_id, None, false);
        }
        res
    }

    pub fn load_playlist_tracks_async(&self, playlist_id: String) {
        let this = self.clone();
        thread::spawn(move || {
            let tracks = {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                db::get_playlist_tracks(&conn, &playlist_id).unwrap_or_default()
            };
            this.bus.send(BackendEvent::PlaylistTracksLoaded {
                playlist_id,
                tracks,
            });
        });
    }

    pub fn export_playlist_m3u(&self, playlist_id: &str, dest_path: &str) -> Result<usize, String> {
        let tracks = {
            let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
            db::get_playlist_tracks(&conn, playlist_id)?
        };
        let mut out = String::from("#EXTM3U\n");
        for t in &tracks {
            let safe_artist = t.artist.replace(['\r', '\n'], " ");
            let safe_title = t.title.replace(['\r', '\n'], " ");
            let safe_url = t.audio_url.replace(['\r', '\n'], "");
            out.push_str(&format!(
                "#EXTINF:{},{} - {}\n{}\n",
                t.duration_seconds, safe_artist, safe_title, safe_url
            ));
        }
        std::fs::write(dest_path, out).map_err(|e| format!("Ошибка записи M3U8: {}", e))?;
        Ok(tracks.len())
    }

    // ── Search, Artist, Album, My Wave, Lyrics ──────────────────────────────

    pub fn search_async(&self, query: String, source: String, generation: u64) {
        let this = self.clone();
        thread::spawn(move || {
            let trimmed = query.trim().to_string();
            let q_norm = trimmed.to_lowercase();
            if q_norm.is_empty() {
                this.bus.send(BackendEvent::SearchResults {
                    generation,
                    result: providers::YandexSearchResult {
                        artists: vec![],
                        tracks: vec![],
                    },
                });
                return;
            }

            let filter_ai_search = |mut res: providers::YandexSearchResult| -> providers::YandexSearchResult {
                if importer::get_hide_ai_tracks() {
                    res.tracks.retain(|t| !importer::is_ai_track_item(t));
                    res.artists.retain(|a| {
                        !importer::is_known_ai_artist(&a.name)
                            && !importer::is_ai_generated_text(&a.name)
                    });
                }
                res
            };

            let source_mode = source.trim().to_lowercase();
            let token = this.yandex_token().unwrap_or_default();

            if source_mode == "soundcloud" {
                let (artists, tracks) = importer::search_soundcloud_catalog(&trimmed, 24);
                this.bus.send(BackendEvent::SearchResults {
                    generation,
                    result: filter_ai_search(providers::YandexSearchResult { artists, tracks }),
                });
                return;
            }
            if source_mode == "spotify" {
                let (artists, tracks) = importer::search_spotify_catalog(&trimmed, 24);
                this.bus.send(BackendEvent::SearchResults {
                    generation,
                    result: filter_ai_search(providers::YandexSearchResult { artists, tracks }),
                });
                return;
            }
            if source_mode == "yandex" {
                let ym = if token.trim().is_empty() {
                    providers::YandexSearchResult {
                        artists: Vec::new(),
                        tracks: Vec::new(),
                    }
                } else {
                    providers::search_yandex_all(&token, &trimmed).unwrap_or(
                        providers::YandexSearchResult {
                            artists: Vec::new(),
                            tracks: Vec::new(),
                        },
                    )
                };
                this.bus.send(BackendEvent::SearchResults {
                    generation,
                    result: filter_ai_search(ym),
                });
                return;
            }

            let (mut ym, (sp_artists, sp_tracks), (sc_artists, sc_tracks)) =
                std::thread::scope(|s| {
                    let h_ym = s.spawn(|| {
                        if token.trim().is_empty() {
                            providers::YandexSearchResult {
                                artists: Vec::new(),
                                tracks: Vec::new(),
                            }
                        } else {
                            providers::search_yandex_all(&token, &trimmed).unwrap_or(
                                providers::YandexSearchResult {
                                    artists: Vec::new(),
                                    tracks: Vec::new(),
                                },
                            )
                        }
                    });
                    let h_sp = s.spawn(|| importer::search_spotify_catalog(&trimmed, 12));
                    let h_sc = s.spawn(|| importer::search_soundcloud_catalog(&trimmed, 12));
                    (
                        h_ym.join().unwrap_or(providers::YandexSearchResult {
                            artists: Vec::new(),
                            tracks: Vec::new(),
                        }),
                        h_sp.join().unwrap_or_default(),
                        h_sc.join().unwrap_or_default(),
                    )
                });

            let exact_ym_artist_idx = ym
                .artists
                .iter()
                .position(|a| providers::names_match_ci(&a.name, &q_norm));
            let exact_ym_looks_weak = exact_ym_artist_idx
                .map(|idx| ym.artists[idx].tracks_count < 120)
                .unwrap_or(true);
            let should_augment_tracks =
                ym.tracks.len() < 6 || exact_ym_artist_idx.is_none() || exact_ym_looks_weak;

            let mut existing_artist_pos: std::collections::HashMap<String, usize> = ym
                .artists
                .iter()
                .enumerate()
                .map(|(i, a)| (importer::normalize_artist_search_key(&a.name), i))
                .collect();

            for art in sp_artists.into_iter().chain(sc_artists.into_iter()) {
                let art_key = importer::normalize_artist_search_key(&art.name);
                if art_key.is_empty() {
                    continue;
                }
                if let Some(&pos) = existing_artist_pos.get(&art_key) {
                    if exact_ym_looks_weak
                        && providers::names_match_ci(&art.name, &q_norm)
                        && !ym.artists[pos].id.starts_with("sp-artist")
                        && !ym.artists[pos].id.starts_with("sc-artist")
                    {
                        ym.artists[pos] = art;
                    }
                } else if ym.artists.len() < 12 {
                    let idx = ym.artists.len();
                    existing_artist_pos.insert(art_key, idx);
                    ym.artists.push(art);
                }
            }

            let mut existing_track_keys: std::collections::HashSet<String> = ym
                .tracks
                .iter()
                .map(|t| {
                    format!(
                        "{}::{}",
                        importer::normalize_artist_search_key(&t.artist),
                        importer::normalize_artist_search_key(&t.title)
                    )
                })
                .collect();
            let ext_track_limit = if should_augment_tracks { 28 } else { 16 };
            let mut ext_tracks_added = 0usize;
            let mut sp_iter = sp_tracks.into_iter();
            let mut sc_iter = sc_tracks.into_iter();
            let mut interleaved_ext: Vec<TrackItem> = Vec::with_capacity(ext_track_limit * 2);
            loop {
                let a = sp_iter.next();
                let b = sc_iter.next();
                if a.is_none() && b.is_none() {
                    break;
                }
                if let Some(t) = a {
                    interleaved_ext.push(t);
                }
                if let Some(t) = b {
                    interleaved_ext.push(t);
                }
            }
            for tr in interleaved_ext {
                if ext_tracks_added >= ext_track_limit {
                    break;
                }
                let key = format!(
                    "{}::{}",
                    importer::normalize_artist_search_key(&tr.artist),
                    importer::normalize_artist_search_key(&tr.title)
                );
                if existing_track_keys.insert(key) {
                    ym.tracks.push(tr);
                    ext_tracks_added += 1;
                }
            }

            let mut seen_art_names = std::collections::HashSet::new();
            ym.artists.retain(|a| {
                let k = importer::normalize_artist_search_key(&a.name);
                !k.is_empty() && seen_art_names.insert(k)
            });

            this.bus.send(BackendEvent::SearchResults {
                generation,
                result: filter_ai_search(ym),
            });
        });
    }

    pub fn load_wave_async(
        &self,
        mood: Option<String>,
        activity: Option<String>,
        character: Option<String>,
        genre: Option<String>,
        language: Option<String>,
        source: String,
        queue_track_id: Option<String>,
        append: bool,
        generation: u64,
    ) {
        let this = self.clone();
        thread::spawn(move || {
            let source_mode = source.trim().to_lowercase();
            let (token, seed_artists, seed_sc_ids, fav_candidates) = {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                let tok = db::get_setting(&conn, "yandex_token")
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                let (artists, sc_ids) = db::get_wave_seed_context(&conn);
                let favs = db::get_wave_favorite_candidates(&conn, &source_mode, 36);
                (tok, artists, sc_ids, favs)
            };

            let clean_qid: Option<String> = queue_track_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| {
                    let stripped = s.trim_start_matches("ym-").trim_start_matches("ym://");
                    if !stripped.is_empty()
                        && stripped
                            .split(':')
                            .next()
                            .map(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
                            .unwrap_or(false)
                    {
                        stripped.to_string()
                    } else {
                        s.to_string()
                    }
                });

            let seen_lock = EXTERNAL_WAVE_SEEN.get_or_init(|| Mutex::new(BoundedSeenSet::new()));
            let exclude_ids = seen_lock
                .lock()
                .map(|g| g.set.clone())
                .unwrap_or_default();

            let record_seen = |tracks: &[TrackItem]| {
                if let Ok(mut g) = seen_lock.lock() {
                    for t in tracks {
                        g.insert(t.id.clone());
                    }
                }
                providers::record_external_wave_seen(tracks);
            };

            let run_ym_wave = |qid: Option<&str>| -> Result<Vec<TrackItem>, String> {
                let mut res = providers::wave_yandex(
                    &token,
                    mood.as_deref(),
                    activity.as_deref(),
                    character.as_deref(),
                    genre.as_deref(),
                    language.as_deref(),
                    qid,
                );
                if qid.is_some() && res.as_ref().map(|v| v.is_empty()).unwrap_or(true) {
                    res = providers::wave_yandex(
                        &token,
                        mood.as_deref(),
                        activity.as_deref(),
                        character.as_deref(),
                        genre.as_deref(),
                        language.as_deref(),
                        None,
                    );
                }
                res
            };

            let run_sc_wave = |qid: Option<&str>| -> Result<Vec<TrackItem>, String> {
                let mut res = importer::wave_soundcloud(
                    &seed_artists,
                    &seed_sc_ids,
                    mood.as_deref(),
                    activity.as_deref(),
                    character.as_deref(),
                    genre.as_deref(),
                    language.as_deref(),
                    qid,
                    &exclude_ids,
                );
                if qid.is_some() && res.as_ref().map(|v| v.is_empty()).unwrap_or(true) {
                    res = importer::wave_soundcloud(
                        &seed_artists,
                        &seed_sc_ids,
                        mood.as_deref(),
                        activity.as_deref(),
                        character.as_deref(),
                        genre.as_deref(),
                        language.as_deref(),
                        None,
                        &exclude_ids,
                    );
                }
                res
            };

            let computed: Result<Vec<TrackItem>, String> = if source_mode == "soundcloud" {
                run_sc_wave(clean_qid.as_deref()).map(|raw| {
                    let res = importer::blend_favorites_into_wave(
                        raw,
                        fav_candidates,
                        mood.as_deref(),
                        activity.as_deref(),
                        character.as_deref(),
                        genre.as_deref(),
                        language.as_deref(),
                        &exclude_ids,
                    );
                    record_seen(&res);
                    res
                })
            } else if source_mode == "spotify" {
                importer::wave_spotify(
                    &seed_artists,
                    mood.as_deref(),
                    activity.as_deref(),
                    character.as_deref(),
                    genre.as_deref(),
                    language.as_deref(),
                    &exclude_ids,
                )
                .map(|raw| {
                    let res = importer::blend_favorites_into_wave(
                        raw,
                        fav_candidates,
                        mood.as_deref(),
                        activity.as_deref(),
                        character.as_deref(),
                        genre.as_deref(),
                        language.as_deref(),
                        &exclude_ids,
                    );
                    record_seen(&res);
                    res
                })
            } else if source_mode == "yandex" {
                run_ym_wave(clean_qid.as_deref()).map(|res| {
                    record_seen(&res);
                    res
                })
            } else {
                // Exact "all" mode from original lib.rs: run YM + Spotify + SoundCloud in parallel and interleave!
                let (ym_res, sp_res, sc_res) = std::thread::scope(|s| {
                    let h_ym = s.spawn(|| {
                        if token.trim().is_empty() {
                            Ok(Vec::new())
                        } else {
                            run_ym_wave(clean_qid.as_deref())
                        }
                    });
                    let h_sp = s.spawn(|| {
                        importer::wave_spotify(
                            &seed_artists,
                            mood.as_deref(),
                            activity.as_deref(),
                            character.as_deref(),
                            genre.as_deref(),
                            language.as_deref(),
                            &exclude_ids,
                        )
                    });
                    let h_sc = s.spawn(|| run_sc_wave(clean_qid.as_deref()));
                    (
                        h_ym.join().unwrap_or_else(|_| Ok(Vec::new())),
                        h_sp.join().unwrap_or_else(|_| Ok(Vec::new())),
                        h_sc.join().unwrap_or_else(|_| Ok(Vec::new())),
                    )
                });

                let mut ym_q = VecDeque::from(ym_res.unwrap_or_default());
                let mut sp_q = VecDeque::from(sp_res.unwrap_or_default());
                let mut sc_q = VecDeque::from(sc_res.unwrap_or_default());

                let mut mixed: Vec<TrackItem> = Vec::with_capacity(24);
                let mut seen_meta: HashSet<String> = HashSet::new();

                let try_push = |q: &mut VecDeque<TrackItem>,
                                out: &mut Vec<TrackItem>,
                                seen: &mut HashSet<String>| {
                    while let Some(tr) = q.pop_front() {
                        if providers::is_wave_track_disliked(&tr.id, &tr.artist, &tr.title) {
                            continue;
                        }
                        let k = providers::canonical_wave_meta_key(&tr.artist, &tr.title);
                        let dedup = if k.is_empty() { tr.id.clone() } else { k };
                        if seen.insert(dedup) {
                            out.push(tr);
                            return true;
                        }
                    }
                    false
                };

                let pattern = [0u8, 1, 0, 2, 1, 0, 2];
                let mut step = 0usize;
                let mut empty_rounds = 0usize;
                while mixed.len() < 24 && empty_rounds < 4 {
                    let slot = pattern[step % pattern.len()];
                    step += 1;
                    let pushed = match slot {
                        0 => try_push(&mut ym_q, &mut mixed, &mut seen_meta),
                        1 => try_push(&mut sp_q, &mut mixed, &mut seen_meta),
                        _ => try_push(&mut sc_q, &mut mixed, &mut seen_meta),
                    };
                    if pushed {
                        empty_rounds = 0;
                    } else {
                        empty_rounds += 1;
                    }
                }
                while mixed.len() < 24 {
                    let a = try_push(&mut ym_q, &mut mixed, &mut seen_meta);
                    let b = try_push(&mut sp_q, &mut mixed, &mut seen_meta);
                    let c = try_push(&mut sc_q, &mut mixed, &mut seen_meta);
                    if !a && !b && !c {
                        break;
                    }
                }

                if mixed.is_empty() {
                    Err("Не удалось подобрать треки для Моей волны".to_string())
                } else {
                    let mixed = importer::blend_favorites_into_wave(
                        mixed,
                        fav_candidates,
                        mood.as_deref(),
                        activity.as_deref(),
                        character.as_deref(),
                        genre.as_deref(),
                        language.as_deref(),
                        &exclude_ids,
                    );
                    record_seen(&mixed);
                    Ok(mixed)
                }
            };

            if let Ok(ref tracks) = computed {
                if !tracks.is_empty() {
                    let seen_batch: Vec<(String, String)> = tracks
                        .iter()
                        .map(|t| {
                            (
                                t.id.clone(),
                                providers::canonical_wave_meta_key(&t.artist, &t.title),
                            )
                        })
                        .collect();
                    let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                    db::record_wave_seen_batch(&conn, &seen_batch);
                }
            }

            this.bus.send(BackendEvent::WaveTracksLoaded {
                generation,
                append,
                result: computed,
            });
        });
    }

    pub fn load_artist_wave_async(
        &self,
        artist_id: Option<String>,
        artist_name: String,
        queue_track_id: Option<String>,
        generation: u64,
    ) {
        let this = self.clone();
        thread::spawn(move || {
            let token = this.yandex_token().unwrap_or_default();
            let is_ext_artist = artist_id
                .as_deref()
                .map(|id| id.starts_with("sc-artist") || id.starts_with("sp-artist"))
                .unwrap_or(false);

            let computed: Result<Vec<TrackItem>, String> = if is_ext_artist || token.trim().is_empty()
            {
                let seen_lock =
                    EXTERNAL_WAVE_SEEN.get_or_init(|| Mutex::new(BoundedSeenSet::new()));
                let exclude_ids = seen_lock.lock().map(|g| g.set.clone()).unwrap_or_default();
                let seeds = vec![artist_name.clone()];
                let ext_res = importer::wave_spotify(&seeds, None, None, None, None, None, &exclude_ids)
                    .or_else(|_| {
                        importer::wave_soundcloud(
                            &seeds,
                            &[],
                            None,
                            None,
                            None,
                            None,
                            None,
                            queue_track_id.as_deref(),
                            &exclude_ids,
                        )
                    });
                if let Ok(ref res) = ext_res {
                    if let Ok(mut g) = seen_lock.lock() {
                        for t in res {
                            g.insert(t.id.clone());
                        }
                    }
                }
                ext_res
            } else {
                match providers::get_yandex_artist_wave(
                    &token,
                    artist_id.as_deref(),
                    &artist_name,
                    queue_track_id.as_deref(),
                ) {
                    Ok(mut res) => {
                        if importer::get_hide_ai_tracks() {
                            res.retain(|t| !importer::is_ai_track_item(t));
                        }
                        if res.is_empty() {
                            Err(format!("Не удалось запустить волну по «{}»", artist_name))
                        } else {
                            Ok(res)
                        }
                    }
                    Err(e) => Err(e),
                }
            };

            this.bus.send(BackendEvent::WaveTracksLoaded {
                generation,
                append: false,
                result: computed,
            });
        });
    }

    pub fn send_wave_feedback_async(
        &self,
        genre: Option<String>,
        event_type: String,
        track_id: String,
        total_played_seconds: f64,
        artist_id: Option<String>,
    ) {
        if event_type == "dislike" && !track_id.trim().is_empty() {
            providers::mark_wave_track_disliked(&track_id);
        }
        let Some(token) = self.yandex_token() else {
            return;
        };
        thread::spawn(move || {
            let tid_opt = (!track_id.trim().is_empty()).then_some(track_id.as_str());
            let played_secs = if total_played_seconds.is_finite() && total_played_seconds >= 0.0 {
                Some(total_played_seconds.round() as u64)
            } else {
                None
            };
            let _ = providers::send_yandex_wave_feedback(
                &token,
                genre.as_deref(),
                &event_type,
                tid_opt,
                played_secs,
                artist_id.as_deref(),
            );
        });
    }

    pub fn dislike_wave_track_async(&self, track: TrackItem) {
        let this = self.clone();
        thread::spawn(move || {
            providers::mark_wave_track_disliked_full(&track.id, &track.artist, &track.title);
            {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                let meta = providers::canonical_wave_meta_key(&track.artist, &track.title);
                let _ = db::add_disliked_track(&conn, &track.id, &meta, &track.artist, &track.title);
            }
            if let Some(token) = this.yandex_token() {
                let _ = providers::send_yandex_account_dislike(&token, &track.id);
            }
        });
    }

    pub fn load_artist_profile_async(
        &self,
        artist_name: String,
        artist_id: Option<String>,
        generation: u64,
    ) {
        let this = self.clone();
        thread::spawn(move || {
            let token = this.yandex_token().unwrap_or_default();
            let raw_id = artist_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
            let ym_numeric_id = raw_id.filter(|id| id.chars().all(|c| c.is_ascii_digit()));
            let sp_id = raw_id.filter(|id| id.starts_with("sp-artist:"));
            let sc_id = raw_id.filter(|id| id.starts_with("sc-artist"));

            let (ym_res, sp_res, sc_res) = std::thread::scope(|s| {
                let h_ym = s.spawn(|| {
                    if token.trim().is_empty() {
                        Err("Яндекс ID не подключён".to_string())
                    } else {
                        providers::get_artist_profile(&token, &artist_name, ym_numeric_id)
                    }
                });
                let h_sp =
                    s.spawn(|| importer::fetch_spotify_artist_profile_only(&artist_name, sp_id));
                let h_sc =
                    s.spawn(|| importer::fetch_soundcloud_artist_profile(&artist_name, sc_id));
                (
                    h_ym.join().unwrap_or_else(|_| Err("ym panic".to_string())),
                    h_sp.join().unwrap_or_else(|_| Err("sp panic".to_string())),
                    h_sc.join().unwrap_or_else(|_| Err("sc panic".to_string())),
                )
            });

            let profile =
                importer::unify_three_platform_profiles(ym_res, sp_res, sc_res, &artist_name);

            this.bus.send(BackendEvent::ArtistProfileLoaded {
                generation,
                profile,
            });
        });
    }

    pub fn load_album_details_async(
        &self,
        album_name: String,
        artist_name: Option<String>,
        album_id: Option<String>,
        generation: u64,
    ) {
        let this = self.clone();
        thread::spawn(move || {
            let token = this.yandex_token().unwrap_or_default();
            let raw_id = album_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
            let is_ym_id = raw_id
                .map(|id| id.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false);

            let res = (|| -> Result<providers::AlbumDetails, String> {
                if is_ym_id && !token.trim().is_empty() {
                    if let Ok(ym) = providers::fetch_yandex_album_details_by_name(
                        &token,
                        &album_name,
                        artist_name.as_deref(),
                        raw_id,
                    ) {
                        if !ym.tracks.is_empty() {
                            return Ok(ym);
                        }
                    }
                }

                if let Ok(sp) = importer::fetch_spotify_album_details_by_name(
                    &album_name,
                    artist_name.as_deref(),
                    raw_id,
                ) {
                    if !sp.tracks.is_empty() {
                        return Ok(sp);
                    }
                }

                if !token.trim().is_empty() {
                    if let Ok(ym) = providers::fetch_yandex_album_details_by_name(
                        &token,
                        &album_name,
                        artist_name.as_deref(),
                        raw_id,
                    ) {
                        if !ym.tracks.is_empty() {
                            return Ok(ym);
                        }
                    }
                }

                Err("Не удалось загрузить треки альбома".to_string())
            })();

            this.bus.send(BackendEvent::AlbumDetailsLoaded {
                generation,
                details: res,
            });
        });
    }

    pub fn load_lyrics_async(&self, track: TrackItem) {
        let this = self.clone();
        thread::spawn(move || {
            let cache_key = if !track.id.trim().is_empty() {
                format!("v2:id:{}", track.id.trim())
            } else {
                format!(
                    "v2:meta:{}:{}:{}",
                    track.artist.trim().to_lowercase(),
                    track.title.trim().to_lowercase(),
                    track.duration_seconds
                )
            };

            let cached = {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                db::get_cached_lyrics(&conn, &cache_key).ok().flatten()
            };
            if let Some((synced, plain, instrumental, _)) = cached {
                if synced.is_some() || plain.is_some() {
                    let is_exp = synced
                        .as_deref()
                        .map(db::contains_explicit_text)
                        .unwrap_or(false)
                        || plain
                            .as_deref()
                            .map(db::contains_explicit_text)
                            .unwrap_or(false);
                    if is_exp && !track.id.trim().is_empty() {
                        let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                        let _ = db::mark_track_explicit(&conn, &track.id);
                    }
                    this.bus.send(BackendEvent::LyricsLoaded {
                        track_id: track.id,
                        lyrics: providers::TrackLyrics {
                            synced_lyrics: synced,
                            plain_lyrics: plain,
                            instrumental,
                        },
                    });
                    return;
                }
            }

            let ym_token = this.yandex_token().unwrap_or_default();
            let tid_opt = (!track.id.trim().is_empty()).then_some(track.id.as_str());
            let lyrics = providers::fetch_lyrics(
                tid_opt,
                &ym_token,
                &track.title,
                &track.artist,
                &track.album,
                track.duration_seconds,
            )
            .unwrap_or(providers::TrackLyrics {
                synced_lyrics: None,
                plain_lyrics: None,
                instrumental: false,
            });

            if lyrics.synced_lyrics.is_some() || lyrics.plain_lyrics.is_some() {
                let is_exp = lyrics
                    .synced_lyrics
                    .as_deref()
                    .map(db::contains_explicit_text)
                    .unwrap_or(false)
                    || lyrics
                        .plain_lyrics
                        .as_deref()
                        .map(db::contains_explicit_text)
                        .unwrap_or(false);
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                let _ = db::save_cached_lyrics(
                    &conn,
                    &cache_key,
                    lyrics.synced_lyrics.as_deref(),
                    lyrics.plain_lyrics.as_deref(),
                    lyrics.instrumental,
                );
                if is_exp && !track.id.trim().is_empty() {
                    let _ = db::mark_track_explicit(&conn, &track.id);
                }
            }

            this.bus.send(BackendEvent::LyricsLoaded {
                track_id: track.id,
                lyrics,
            });
        });
    }

    // ── Yandex Auth & Migration ─────────────────────────────────────────────

    pub fn open_yandex_auth(&self) {
        let _ = open::that(
            "https://oauth.yandex.ru/authorize?response_type=token&client_id=23cabbbdc6cd418abb4b39c32c41195d",
        );
    }

    pub fn save_yandex_token_async(&self, raw_token: String) {
        let this = self.clone();
        thread::spawn(move || {
            let clean = raw_token.trim().to_string();
            if clean.is_empty() {
                this.bus
                    .send(BackendEvent::YandexAuthError("Пустой токен".to_string()));
                return;
            }
            match providers::get_yandex_account_name(&clean) {
                Ok(name) => {
                    let fetched_uid = providers::get_yandex_account_uid(&clean)
                        .ok()
                        .map(|u| u.trim().to_string())
                        .filter(|u| !u.is_empty());

                    let (is_migrated, account_switched) = {
                        let mut conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                        let prev_uid = db::get_setting(&conn, "last_yandex_uid").ok().flatten();
                        let switched = match (prev_uid.as_deref(), fetched_uid.as_deref()) {
                            (Some(prev), Some(curr)) => {
                                !prev.trim().is_empty() && !curr.is_empty() && prev.trim() != curr
                            }
                            _ => false,
                        };
                        if switched {
                            let _ = db::reset_account_data(&mut conn, true, false, false);
                            providers::clear_yandex_caches();
                            sync::clear_cloud_sync_caches();
                            if let Some(seen_lock) = EXTERNAL_WAVE_SEEN.get() {
                                if let Ok(mut g) = seen_lock.lock() {
                                    g.clear();
                                }
                            }
                            providers::hydrate_wave_memory(
                                Default::default(),
                                Default::default(),
                                Vec::new(),
                                Vec::new(),
                            );
                        }
                        let _ = db::set_setting(&conn, "yandex_token", &clean);
                        let _ = db::set_setting(&conn, "yandex_account_name", &name);
                        let migrated = if let Some(ref u) = fetched_uid {
                            let _ = db::set_setting(&conn, "last_yandex_uid", u);
                            db::get_setting(&conn, "yandex_migrated_uid")
                                .ok()
                                .flatten()
                                .as_deref()
                                == Some(u.as_str())
                        } else {
                            false
                        };
                        (migrated, switched)
                    };

                    this.bus.send(BackendEvent::YandexAuthStatus {
                        is_authorized: true,
                        account_name: Some(name),
                        is_migrated,
                    });
                    this.bus.send(BackendEvent::Toast {
                        kind: ToastKind::Success,
                        message: "Вход в Яндекс Музыку выполнен".to_string(),
                    });
                    if account_switched {
                        this.load_initial_data_async();
                    }
                }
                Err(e) => {
                    this.bus.send(BackendEvent::YandexAuthError(format!(
                        "Ошибка проверки токена: {}",
                        e
                    )));
                }
            }
        });
    }

    pub fn logout_yandex(&self) {
        {
            let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let _ = db::delete_setting(&conn, "yandex_token");
            let _ = db::delete_setting(&conn, "yandex_account_name");
            let _ = db::delete_setting(&conn, "yandex_migrated_uid");
        }
        providers::clear_yandex_caches();
        sync::clear_cloud_sync_caches();
        if let Some(seen_lock) = EXTERNAL_WAVE_SEEN.get() {
            if let Ok(mut g) = seen_lock.lock() {
                g.clear();
            }
        }
        self.bus.send(BackendEvent::YandexAuthStatus {
            is_authorized: false,
            account_name: None,
            is_migrated: false,
        });
    }

    pub fn migrate_yandex_library_async(&self) {
        let this = self.clone();
        thread::spawn(move || {
            let Some(token) = this.yandex_token() else {
                this.bus.send(BackendEvent::Toast {
                    kind: ToastKind::Error,
                    message: "Сначала войдите в Яндекс Музыку".to_string(),
                });
                return;
            };

            let liked_pairs = match providers::fetch_yandex_liked_tracks(&token) {
                Ok(v) => v,
                Err(e) => {
                    this.bus.send(BackendEvent::Toast {
                        kind: ToastKind::Error,
                        message: format!("Ошибка загрузки лайков: {}", e),
                    });
                    return;
                }
            };
            let liked_ids: Vec<String> = liked_pairs.iter().map(|(id, _)| id.clone()).collect();
            let resolved_liked =
                providers::resolve_yandex_tracks_batched(&token, &liked_ids).unwrap_or_default();

            let liked_count = {
                let mut conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                let _ = db::upsert_tracks(&mut conn, &resolved_liked);
                let ordered: Vec<(String, Option<i64>)> = resolved_liked
                    .iter()
                    .enumerate()
                    .map(|(i, t)| (t.id.clone(), liked_pairs.get(i).and_then(|p| p.1)))
                    .collect();
                let count = ordered.len();
                let _ = db::mark_tracks_favorite_ordered(&mut conn, &ordered);
                count
            };

            let mut playlists_created = 0usize;
            let mut playlist_tracks_added = 0usize;
            if let Ok(ym_playlists) = providers::fetch_yandex_user_playlists(&token) {
                for (name, tids) in ym_playlists {
                    let resolved =
                        providers::resolve_yandex_tracks_batched(&token, &tids).unwrap_or_default();
                    if resolved.is_empty() {
                        continue;
                    }
                    let pl_id = format!("ym-pl-{}", db::now_unix_ms() + playlists_created as i64);
                    let mut conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = db::upsert_tracks(&mut conn, &resolved);
                    if db::create_playlist(&conn, &pl_id, &name).is_ok() {
                        playlists_created += 1;
                        for t in &resolved {
                            if db::add_track_to_playlist(&conn, &pl_id, &t.id).is_ok() {
                                playlist_tracks_added += 1;
                            }
                        }
                    }
                }
            }

            if let Ok(uid) = providers::get_yandex_account_uid(&token) {
                this.set_setting("yandex_migrated_uid", &uid);
            }

            this.bus.send(BackendEvent::YandexMigrationDone {
                liked_count,
                playlists_created,
                playlist_tracks_added,
            });
            this.load_initial_data_async();
        });
    }

    // ── Stats, Queue, Discord, Import, Sync, Rooms, Updates ─────────────────

    pub fn record_listening_time(&self, track: &TrackItem, seconds: u64) {
        if seconds == 0 {
            return;
        }
        let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let _ = db::record_listening_time(&conn, track, seconds);
    }

    pub fn get_artist_listening_time(&self, artist: &str) -> u64 {
        let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db::get_artist_listening_time(&conn, artist).unwrap_or(0)
    }

    pub fn load_stats_async(&self, year: Option<i32>) {
        let this = self.clone();
        thread::spawn(move || {
            let overview = {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                db::get_yearly_listening_stats(&conn, year).ok()
            };
            if let Some(ov) = overview {
                this.bus.send(BackendEvent::StatsLoaded(ov));
            }
        });
    }

    pub fn save_queue_state(&self, state: &QueueState) {
        let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let _ = db::save_queue_state(
            &conn,
            &state.track_ids,
            state.current_track_id.as_deref(),
            state.position_sec,
            &state.queue_tracks,
        );
    }

    pub fn load_queue_state(&self) -> Option<QueueState> {
        let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db::load_queue_state(&conn).ok().flatten()
    }

    pub fn update_discord_rpc(&self, payload: DiscordRpcPayload) {
        if !payload.enabled {
            self.discord_rpc.clear();
        } else {
            self.discord_rpc.update(payload);
        }
    }

    pub fn discord_rpc_status(&self) -> String {
        self.discord_rpc.get_status()
    }

    fn persist_imported_tracks(
        conn: &mut Connection,
        mut imported: importer::ExternalImportResult,
        destination: &str,
        target_playlist_id: Option<String>,
        custom_playlist_name: Option<String>,
    ) -> Result<importer::ExternalImportResult, String> {
        let final_name = custom_playlist_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&imported.playlist_name)
            .to_string();

        let now_ms = db::now_unix_ms();
        match destination {
            "favorites" => {
                for (idx, tr) in imported.tracks.iter_mut().enumerate() {
                    tr.is_favorite = true;
                    tr.favorited_at = Some(now_ms - (idx as i64 * 10));
                }
                let actual_ids = db::upsert_tracks(conn, &imported.tracks)?;
                let tx = conn.transaction().map_err(|e| e.to_string())?;
                for (tr, actual_id) in imported.tracks.iter_mut().zip(actual_ids.into_iter()) {
                    tr.id = actual_id;
                    let _ = tx.execute(
                        "UPDATE tracks SET is_favorite = 1, favorited_at = COALESCE(?2, favorited_at) WHERE id = ?1",
                        rusqlite::params![tr.id, tr.favorited_at],
                    );
                }
                tx.commit().map_err(|e| e.to_string())?;
            }
            "existing_playlist" => {
                let pid = target_playlist_id
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(|| "Выберите плейлист для импорта".to_string())?;
                if !db::playlist_exists(conn, &pid)? {
                    return Err("Выбранный плейлист не найден".to_string());
                }
                let actual_ids = db::upsert_tracks(conn, &imported.tracks)?;
                let tx = conn.transaction().map_err(|e| e.to_string())?;
                for (tr, actual_id) in imported.tracks.iter_mut().zip(actual_ids.into_iter()) {
                    tr.id = actual_id;
                    db::add_track_to_playlist(&tx, &pid, &tr.id)?;
                }
                tx.commit().map_err(|e| e.to_string())?;
            }
            _ => {
                let actual_ids = db::upsert_tracks(conn, &imported.tracks)?;
                let tx = conn.transaction().map_err(|e| e.to_string())?;
                let new_pid = format!("pl-imp-{}", now_ms);
                let _ = db::create_playlist(&tx, &new_pid, &final_name)?;
                for (tr, actual_id) in imported.tracks.iter_mut().zip(actual_ids.into_iter()) {
                    tr.id = actual_id;
                    db::add_track_to_playlist(&tx, &new_pid, &tr.id)?;
                }
                tx.commit().map_err(|e| e.to_string())?;
                imported.playlist_name = final_name;
            }
        }
        Ok(imported)
    }

    pub fn create_playlist_share_async(&self, name: String, tracks: Vec<TrackItem>) {
        let bus = self.bus.clone();
        thread::spawn(move || {
            let res = crate::state::share::create_playlist_share_link(&name, &tracks);
            bus.send(BackendEvent::PlaylistShareCreated(res));
        });
    }

    pub fn import_external_async(
        &self,
        raw_input: String,
        destination: String,
        target_playlist_id: Option<String>,
        custom_playlist_name: Option<String>,
    ) {
        let this = self.clone();
        thread::spawn(move || {
            let ym_token = this.yandex_token().unwrap_or_default();
            let import_res = if crate::state::share::is_abyss_share_link(&raw_input) {
                let token_opt = if ym_token.trim().is_empty() {
                    None
                } else {
                    Some(ym_token.as_str())
                };
                crate::state::share::decode_playlist_share_link_with_token(&raw_input, token_opt)
                    .map(|(pl_name, tracks)| {
                        let matched_yandex = tracks
                            .iter()
                            .filter(|t| t.source_type == "yandex" || t.audio_url.starts_with("ym://"))
                            .count();
                        let matched_soundcloud = tracks
                            .iter()
                            .filter(|t| {
                                t.source_type == "soundcloud" || t.audio_url.starts_with("sc://")
                            })
                            .count();
                        let total_found = tracks.len();
                        importer::ExternalImportResult {
                            source: "abyss".to_string(),
                            playlist_name: pl_name,
                            tracks,
                            total_found,
                            matched_yandex,
                            matched_soundcloud,
                            unmatched: Vec::new(),
                        }
                    })
            } else {
                importer::import_external_tracks(&raw_input, &ym_token)
            };
            let res = import_res.and_then(|imported| {
                let mut conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                Self::persist_imported_tracks(
                    &mut conn,
                    imported,
                    &destination,
                    target_playlist_id,
                    custom_playlist_name,
                )
            });
            let ok = res.is_ok();
            this.bus.send(BackendEvent::ExternalImportDone(res));
            if ok {
                this.load_initial_data_async();
            }
        });
    }

    pub fn import_m3u_file_async(
        &self,
        file_path: String,
        destination: String,
        target_playlist_id: Option<String>,
        custom_playlist_name: Option<String>,
    ) {
        let this = self.clone();
        thread::spawn(move || {
            let res = (|| -> Result<importer::ExternalImportResult, String> {
                let src_path = PathBuf::from(file_path.trim());
                let ext_ok = src_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| matches!(e.to_ascii_lowercase().as_str(), "m3u" | "m3u8"))
                    .unwrap_or(false);
                if !ext_ok {
                    return Err("Файл импорта должен иметь расширение .m3u или .m3u8".to_string());
                }
                if !src_path.is_file() {
                    return Err("Выбранный файл плейлиста не найден".to_string());
                }

                let raw_bytes = std::fs::read(&src_path).map_err(|e| e.to_string())?;
                let content = String::from_utf8_lossy(&raw_bytes).into_owned();
                let (parsed_name, entries) = importer::parse_m3u_content(&content);
                let fallback_name = src_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Импорт .m3u8")
                    .to_string();
                let playlist_name = parsed_name.unwrap_or(fallback_name);

                let (token, db_cached) = {
                    let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                    let token = db::get_setting(&conn, "yandex_token")
                        .ok()
                        .flatten()
                        .unwrap_or_default();
                    let mut cached = std::collections::HashMap::new();
                    for entry in &entries {
                        let loc = entry.location.trim();
                        if !loc.is_empty() && !cached.contains_key(loc) {
                            if let Ok(Some(tr)) = db::get_track_by_audio_url(&conn, loc) {
                                cached.insert(loc.to_string(), tr);
                            }
                        }
                    }
                    (token, cached)
                };

                let base_dir = src_path.parent().map(|p| p.to_path_buf());
                let covers_dir =
                    scanner::prepare_covers_cache_dir(Some(&this.app_dir.join("covers")));
                let imported = importer::resolve_m3u_entries(
                    entries,
                    playlist_name,
                    base_dir.as_deref(),
                    covers_dir.as_deref(),
                    db_cached,
                    &token,
                )?;

                let mut conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                Self::persist_imported_tracks(
                    &mut conn,
                    imported,
                    &destination,
                    target_playlist_id,
                    custom_playlist_name,
                )
            })();

            let ok = res.is_ok();
            this.bus.send(BackendEvent::ExternalImportDone(res));
            if ok {
                this.load_initial_data_async();
            }
        });
    }

    pub fn fetch_remote_curated_async(&self) {
        let bus = self.bus.clone();
        thread::spawn(move || {
            let url = "https://qahvmioaytmvuguxrrdk.supabase.co/storage/v1/object/public/releases/playlists.json";
            if let Ok(resp) = providers::shared_http_client()
                .get(url)
                .timeout(std::time::Duration::from_millis(4500))
                .send()
            {
                if resp.status().as_u16() == 200 {
                    if let Ok(body) = resp.text() {
                        if !body.trim().is_empty() {
                            bus.send(BackendEvent::RemoteCuratedLoaded(body));
                        }
                    }
                }
            }
        });
    }

    pub fn check_updates_async(&self) {
        let bus = self.bus.clone();
        thread::spawn(move || {
            let info = updater::check_app_update_sync();
            bus.send(BackendEvent::AppUpdateChecked(info));
        });
    }

    pub fn install_update_async(&self, download_url: String, latest_version: String) {
        let this = self.clone();
        thread::spawn(move || {
            #[cfg(target_os = "windows")]
            {
                match updater::download_and_install_windows_update(
                    &this.bus,
                    &download_url,
                    &latest_version,
                ) {
                    Ok(()) => {
                        if let Ok(player) = this.player.lock() {
                            player.stop();
                        }
                        sync::stop_lan_host();
                        std::thread::sleep(std::time::Duration::from_millis(220));
                        std::process::exit(0);
                    }
                    Err(e) => {
                        this.bus.send(BackendEvent::Toast {
                            kind: ToastKind::Error,
                            message: format!("Ошибка обновления: {}", e),
                        });
                    }
                }
            }
        });
    }

    // ── LAN / Cloud Sync ────────────────────────────────────────────────────

    pub fn start_lan_host_async(&self, prefs: FrontendSyncPrefs) {
        let this = self.clone();
        thread::spawn(move || {
            let snap = {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                db::export_sync_snapshot(&conn, &sync::get_device_name(), prefs)
            };
            match snap.and_then(|s| sync::start_lan_host(this.bus.clone(), &s)) {
                Ok(info) => this.bus.send(BackendEvent::LanHostStarted(info)),
                Err(e) => this.bus.send(BackendEvent::Toast {
                    kind: ToastKind::Error,
                    message: e,
                }),
            }
        });
    }

    pub fn stop_lan_host(&self) {
        sync::stop_lan_host();
    }

    pub fn discover_lan_hosts_async(&self) {
        let bus = self.bus.clone();
        thread::spawn(move || {
            let list = sync::discover_lan_hosts().unwrap_or_default();
            bus.send(BackendEvent::LanDevicesDiscovered(list));
        });
    }

    pub fn pull_lan_sync_async(&self, ip: String, port: u16, pin: String) {
        let this = self.clone();
        thread::spawn(move || match sync::fetch_lan_snapshot(&ip, port, &pin) {
            Ok(snap) => {
                let imported_res = {
                    let mut conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                    db::import_sync_snapshot(&mut conn, &snap)
                };
                match imported_res {
                    Ok(summary) => {
                        this.apply_persisted_audio_settings();
                        this.bus.send(BackendEvent::SyncImported(summary));
                        this.load_initial_data_async();
                    }
                    Err(e) => this.bus.send(BackendEvent::Toast {
                        kind: ToastKind::Error,
                        message: e,
                    }),
                }
            }
            Err(e) => this.bus.send(BackendEvent::Toast {
                kind: ToastKind::Error,
                message: e,
            }),
        });
    }

    pub fn cloud_pull_async(&self) {
        let Some(token) = self.yandex_token() else {
            return;
        };
        let this = self.clone();
        thread::spawn(move || {
            if let Ok(Some(summary)) = sync::cloud_sync_pull(&this.db, &token) {
                this.apply_persisted_audio_settings();
                this.bus.send(BackendEvent::SyncImported(summary));
                this.load_initial_data_async();
            }
            let device_id = {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                db::get_or_create_device_id(&conn).unwrap_or_default()
            };
            if !device_id.is_empty() {
                if let Ok(uid) = providers::get_yandex_account_uid(&token) {
                    if let Ok(pb_opt) = sync::cloud_pull_playback(&token, &uid, &device_id) {
                        this.bus.send(BackendEvent::CloudPlaybackPulled(pb_opt));
                    }
                }
            }
        });
    }

    pub fn cloud_push_prefs_async(&self, prefs: FrontendSyncPrefs) {
        let Some(token) = self.yandex_token() else {
            return;
        };
        let this = self.clone();
        thread::spawn(move || {
            let cloud_prefs = {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                sync::build_cloud_user_prefs(&conn, &prefs)
            };
            if let Ok(uid) = providers::get_yandex_account_uid(&token) {
                let _ = sync::cloud_push_user_prefs(&token, &uid, &cloud_prefs);
            }
        });
    }

    pub fn cloud_push_playback_async(
        &self,
        current_track: Option<TrackItem>,
        queue_tracks: Vec<TrackItem>,
        position_sec: u64,
        is_playing: bool,
    ) {
        let Some(token) = self.yandex_token() else {
            return;
        };
        let this = self.clone();
        thread::spawn(move || {
            let device_id = {
                let conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                db::get_or_create_device_id(&conn).unwrap_or_default()
            };
            if device_id.is_empty() {
                return;
            }
            let device_name = sync::get_device_name();
            if let Ok(uid) = providers::get_yandex_account_uid(&token) {
                let _ = sync::cloud_push_playback(
                    &token,
                    &uid,
                    &device_id,
                    &device_name,
                    current_track.as_ref(),
                    &queue_tracks,
                    position_sec,
                    is_playing,
                );
            }
        });
    }

    pub fn reset_account_async(&self, options: ResetAccountOptions) {
        let this = self.clone();
        thread::spawn(move || {
            if options.clear_library_and_history || options.clear_audio_cache || options.logout_yandex {
                let p = this.player.lock().unwrap_or_else(|e| e.into_inner());
                p.stop();
            }
            if options.clear_audio_cache {
                let cache_dir = {
                    let p = this.player.lock().unwrap_or_else(|e| e.into_inner());
                    p.cache_dir().to_path_buf()
                };
                let _ = audio::clear_cache_dir(&cache_dir);
            }
            if options.reset_preferences {
                {
                    let p = this.player.lock().unwrap_or_else(|e| e.into_inner());
                    p.set_eq_gains([0.0; 5]);
                    p.set_crossfade_ms(500);
                }
                audio::set_loudness_norm(false);
                audio::set_max_cache_mb(512);
                importer::set_hide_ai_tracks(true);
            }
            if options.clear_library_and_history {
                providers::clear_wave_memory_all();
                if let Some(seen_lock) = EXTERNAL_WAVE_SEEN.get() {
                    if let Ok(mut g) = seen_lock.lock() {
                        g.clear();
                    }
                }
            }
            if options.clear_library_and_history || options.reset_preferences {
                if let Some(token) = this.yandex_token() {
                    if let Ok(uid) = providers::get_yandex_account_uid(&token) {
                        let _ = sync::cloud_wipe_account(
                            &token,
                            &uid,
                            options.clear_library_and_history,
                            options.reset_preferences,
                        );
                    }
                }
            }
            {
                let mut conn = this.db.lock().unwrap_or_else(|e| e.into_inner());
                let _ = db::reset_account_data(
                    &mut conn,
                    options.clear_library_and_history,
                    options.reset_preferences,
                    options.logout_yandex,
                );
            }
            if options.clear_library_and_history || options.logout_yandex {
                providers::clear_yandex_caches();
            }
            sync::clear_cloud_sync_caches();
            this.bus.send(BackendEvent::Toast {
                kind: ToastKind::Success,
                message: "Данные сброшены".to_string(),
            });
            this.load_initial_data_async();
        });
    }

    // ── Collaborative Listening Rooms ───────────────────────────────────────

    fn my_room_uid(&self) -> String {
        let conn = self.db.lock().unwrap_or_else(|e| e.into_inner());
        db::get_or_create_device_id(&conn).unwrap_or_else(|_| "abyss-local-user".to_string())
    }

    pub fn room_create_async(
        &self,
        name: String,
        display_name: String,
        permissions: RoomPermissions,
        current_track: Option<TrackItem>,
        position_sec: f64,
        is_playing: bool,
    ) {
        let this = self.clone();
        thread::spawn(move || {
            let uid = this.my_room_uid();
            let res = rooms::create_room(
                &name,
                &uid,
                &display_name,
                permissions,
                current_track,
                position_sec,
                is_playing,
            );
            this.bus.send(BackendEvent::RoomSnapshotUpdated(res));
        });
    }

    pub fn room_join_async(&self, code: String, display_name: String) {
        let this = self.clone();
        thread::spawn(move || {
            let uid = this.my_room_uid();
            let res = rooms::join_room(&code, &uid, &display_name);
            this.bus.send(BackendEvent::RoomSnapshotUpdated(res));
        });
    }

    pub fn room_poll_async(&self, code: String, display_name: String, is_host: bool) {
        let this = self.clone();
        thread::spawn(move || {
            let uid = this.my_room_uid();
            let res = rooms::poll_room(&code, &uid, &display_name, is_host);
            this.bus.send(BackendEvent::RoomSnapshotUpdated(res));
        });
    }

    pub fn room_sync_playback_async(
        &self,
        code: String,
        current_track: Option<TrackItem>,
        position_sec: f64,
        is_playing: bool,
    ) {
        let this = self.clone();
        thread::spawn(move || {
            let uid = this.my_room_uid();
            let _ = rooms::sync_room_playback(&code, &uid, current_track, position_sec, is_playing);
        });
    }

    pub fn room_update_queue_async(&self, code: String, queue: Vec<RoomQueueEntry>) {
        let this = self.clone();
        thread::spawn(move || {
            let uid = this.my_room_uid();
            let _ = rooms::update_room_queue(&code, &uid, &queue);
        });
    }

    pub fn room_update_permissions_async(&self, code: String, permissions: RoomPermissions) {
        let this = self.clone();
        thread::spawn(move || {
            let uid = this.my_room_uid();
            let _ = rooms::update_room_permissions(&code, &uid, permissions);
        });
    }

    pub fn room_send_message_async(&self, code: String, sender_name: String, text: String) {
        let this = self.clone();
        thread::spawn(move || {
            let uid = this.my_room_uid();
            let _ = rooms::send_room_message(&code, &uid, &sender_name, &text);
        });
    }

    pub fn room_leave_or_close_async(&self, code: String, is_host: bool) {
        let this = self.clone();
        thread::spawn(move || {
            let uid = this.my_room_uid();
            let _ = rooms::leave_or_close_room(&code, &uid, is_host);
            this.bus.send(BackendEvent::RoomClosed);
        });
    }
}
