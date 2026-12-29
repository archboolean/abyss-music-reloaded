pub mod curated;
pub mod lyrics;
pub mod share;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::backend::audio::VocalEnvelope;
use crate::backend::db::{FrontendSyncPrefs, ListeningStatsOverview, QueueState};
use crate::backend::discord_rpc::DiscordRpcPayload;
use crate::backend::importer::ExternalImportResult;
use crate::backend::models::{PlaybackStatus, PlaylistItem, TrackItem};
use crate::backend::providers::{AlbumDetails, ArtistProfile, SearchArtistItem};
use crate::backend::rooms::RoomSnapshot;
use crate::backend::sync::{CloudPlaybackState, DiscoveredSyncDevice, LanSyncHostInfo};
use crate::backend::updater::AppUpdateInfo;
use crate::backend::Backend;
use crate::events::{BackendEvent, ToastKind};

use curated::CuratedPlaylist;
use lyrics::ParsedLyrics;

const WAVE_COOLDOWN_CAPACITY: usize = 60;
const WAVE_CONSECUTIVE_SKIP_THRESHOLD: u8 = 4;
const WAVE_SKIP_WINDOW_SECS: u64 = 20;
const UNDO_PLAYLIST_DELETE_SECS: u64 = 6;
const MAX_SHUFFLE_HISTORY: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavTab {
    Home,
    Search,
    Favorites,
    Stats,
    Library,
    Playlist(String),
    Curated(String),
    Artist { name: String, id: Option<String> },
    Album { name: String, artist: Option<String>, id: Option<String> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Account,
    Appearance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatsSubTab {
    Artists,
    Tracks,
}

/// Strictly typed single-active-overlay enum: makes multi-overlay stacking impossible at compile time!
#[derive(Debug, Clone)]
pub enum ActiveOverlay {
    None,
    Settings,
    Equalizer,
    WaveModal,
    ImportModal,
    CommandPalette,
    RoomPanel,
    QueueDrawer,
    PlaylistPicker(TrackItem),
}

impl ActiveOverlay {
    pub fn is_settings(&self) -> bool {
        matches!(self, ActiveOverlay::Settings)
    }
    pub fn is_equalizer(&self) -> bool {
        matches!(self, ActiveOverlay::Equalizer)
    }
    pub fn is_wave(&self) -> bool {
        matches!(self, ActiveOverlay::WaveModal)
    }
    pub fn is_import(&self) -> bool {
        matches!(self, ActiveOverlay::ImportModal)
    }
    pub fn is_command_palette(&self) -> bool {
        matches!(self, ActiveOverlay::CommandPalette)
    }
    pub fn is_room(&self) -> bool {
        matches!(self, ActiveOverlay::RoomPanel)
    }
    pub fn is_queue(&self) -> bool {
        matches!(self, ActiveOverlay::QueueDrawer)
    }
    pub fn is_none(&self) -> bool {
        matches!(self, ActiveOverlay::None)
    }
}

#[derive(Debug, Clone, Default)]
pub struct WaveSettings {
    pub mood: Option<String>,
    pub activity: Option<String>,
    pub character: Option<String>,
    pub genre: Option<String>,
    pub language: Option<String>,
    pub source: String, // "all" | "yandex" | "spotify" | "soundcloud"
}

#[derive(Debug, Clone)]
pub struct ToastItem {
    pub kind: ToastKind,
    pub message: String,
    pub created_at: Instant,
}

fn normalize_track_meta_key(artist: &str, title: &str) -> String {
    format!(
        "{}::{}",
        artist.trim().to_lowercase(),
        title.trim().to_lowercase()
    )
}

fn normalize_app_icon_id(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "violet" => "violet".to_string(),
        "obsidian" => "obsidian".to_string(),
        _ => "silver".to_string(),
    }
}

pub struct AppState {
    // Navigation
    pub active_tab: NavTab,
    pub nav_history: Vec<NavTab>,
    pub tab_changed_at: Instant,
    pub is_ready: bool,
    pub splash_alpha: f32,
    pub splash_status: String,

    // Library & Catalog
    pub tracks: Vec<TrackItem>,
    pub favorite_online: Vec<TrackItem>,
    pub favorite_ids: HashSet<String>,
    pub playlists: Vec<PlaylistItem>,
    pub playlist_tracks_cache: HashMap<String, Vec<TrackItem>>,
    pub pending_deleted_playlist: Option<(PlaylistItem, Vec<TrackItem>, Instant)>,
    pub recent_tracks: Vec<TrackItem>,
    pub top_tracks: Vec<TrackItem>,
    pub curated_playlists: Vec<CuratedPlaylist>,
    pub daily_mix: CuratedPlaylist,
    pub daily_mix_salt: u64,

    // Search
    pub search_query: String,
    pub search_source: String, // "all" | "yandex" | "spotify" | "soundcloud"
    pub search_tracks: Vec<TrackItem>,
    pub search_artists: Vec<SearchArtistItem>,
    pub is_searching: bool,
    pub search_generation: u64,
    pub last_search_input_at: Option<Instant>,
    pub pending_search_query: Option<String>,

    // Favorites filter
    pub favorites_filter: String,

    // Artist & Album detail views
    pub artist_profile: Option<ArtistProfile>,
    pub artist_loading: bool,
    pub artist_error: Option<String>,
    pub artist_generation: u64,

    pub album_details: Option<AlbumDetails>,
    pub album_loading: bool,
    pub album_error: Option<String>,
    pub album_generation: u64,

    // Playback & Queue
    pub current_track: Option<TrackItem>,
    pub queue: Vec<TrackItem>,
    pub queue_index: usize,
    pub playback: PlaybackStatus,
    pub is_loading_stream: bool,
    pub pending_seek_sec: Option<u64>,
    pub pending_pause_after_start: bool,
    pub repeat_mode: RepeatMode,
    pub shuffle_enabled: bool,
    pub shuffle_history: Vec<usize>,
    pub shuffle_bag: Vec<usize>,
    pub is_wave_active: bool,
    pub wave_settings: WaveSettings,
    pub wave_loading: bool,
    pub wave_generation: u64,
    pub wave_cooldown: VecDeque<(String, String)>, // (track_id, normalized artist::title), max 60
    pub wave_consecutive_skips: u8,
    pub wave_track_started_at: Instant,
    pub consecutive_play_errors: u8,
    pub mini_ticker_hidden: bool,
    pub home_render_limit: usize,
    pub last_finished_handled: bool,

    // Lyrics & Vocal Envelope
    pub lyrics_track_id: Option<String>,
    pub lyrics: ParsedLyrics,
    pub lyrics_loading: bool,
    pub vocal_envelopes: HashMap<String, VocalEnvelope>,

    // Audio DSP & Cache
    pub eq_gains: [f32; 5],
    pub crossfade_ms: u32,
    pub cache_size_mb: f64,
    pub cache_limit_mb: u64,
    pub loudness_norm: bool,
    pub hide_ai_tracks: bool,

    // Theme & Appearance
    pub theme_id: String,
    pub app_icon_id: String,
    pub is_light_theme: bool,
    pub is_night_mode: bool,

    // Auth & Integrations & Cloud Handoff
    pub yandex_authorized: bool,
    pub yandex_account_name: Option<String>,
    pub yandex_migrated: bool,
    pub yandex_migrating: bool,
    pub yandex_token_input: String,
    pub discord_rpc_enabled: bool,
    pub discord_rpc_status: String,
    pub last_discord_sync: Instant,
    pub last_smtc_sync: Instant,
    pub last_stats_tick: Instant,
    pub accumulated_listen_sec: u64,

    pub handoff_offer: Option<CloudPlaybackState>,
    pub handoff_dismissed_updated_at: Option<String>,
    pub last_handoff_pull: Instant,
    pub last_handoff_push: Instant,

    // Stats
    pub stats_overview: Option<ListeningStatsOverview>,
    pub stats_loading: bool,
    pub stats_sub_tab: StatsSubTab,

    // LAN Sync
    pub lan_host_info: Option<LanSyncHostInfo>,
    pub lan_devices: Vec<DiscoveredSyncDevice>,
    pub lan_pin_input: String,
    pub lan_discovering: bool,

    // Updates
    pub update_info: Option<AppUpdateInfo>,
    pub update_checking: bool,
    pub update_progress: Option<(String, u8)>,
    pub update_banner_dismissed: bool,

    // Collaborative Listening Room
    pub room_snapshot: Option<RoomSnapshot>,
    pub room_name_input: String,
    pub room_code_input: String,
    pub room_display_name: String,
    pub room_chat_input: String,
    pub room_loading: bool,
    pub last_room_poll: Instant,

    // Single strictly typed exclusive overlay + Now Playing fullscreen
    pub active_overlay: ActiveOverlay,
    pub now_playing_open: bool,
    pub now_playing_show_lyrics: bool,
    pub settings_tab: SettingsTab,
    pub import_input: String,
    pub import_destination: String,
    pub import_playlist_name: String,
    pub import_loading: bool,
    pub import_result: Option<ExternalImportResult>,
    pub command_query: String,
    pub playlist_picker_new_name: String,
    pub renaming_playlist_id: Option<String>,
    pub renaming_playlist_name: String,

    // Toasts
    pub toasts: Vec<ToastItem>,
}

impl AppState {
    pub fn new(backend: &Backend) -> Self {
        let curated = curated::load_bundled_curated_playlists();
        let daily_mix = curated::build_daily_mix(&[], &[], &curated);

        let theme_id = backend
            .get_setting("ui_theme_id")
            .unwrap_or_else(|| "abyss-violet".to_string());
        let app_icon_id = backend
            .get_setting("app_icon")
            .map(|v| normalize_app_icon_id(&v))
            .unwrap_or_else(|| "silver".to_string());
        let is_light_theme = backend
            .get_setting("ui_light_theme")
            .map(|v| v == "1")
            .unwrap_or(false);
        let is_night_mode = backend
            .get_setting("ui_night_mode")
            .map(|v| v == "1")
            .unwrap_or(false);
        let discord_rpc_enabled = backend
            .get_setting("discord_rpc_enabled")
            .map(|v| v != "0")
            .unwrap_or(true);

        Self {
            active_tab: NavTab::Home,
            nav_history: Vec::new(),
            tab_changed_at: Instant::now(),
            is_ready: false,
            splash_alpha: 1.0,
            splash_status: "Инициализация аудиодвижка...".to_string(),

            tracks: Vec::new(),
            favorite_online: Vec::new(),
            favorite_ids: HashSet::new(),
            playlists: Vec::new(),
            playlist_tracks_cache: HashMap::new(),
            pending_deleted_playlist: None,
            recent_tracks: Vec::new(),
            top_tracks: Vec::new(),
            curated_playlists: curated,
            daily_mix,
            daily_mix_salt: 0,

            search_query: String::new(),
            search_source: "all".to_string(),
            search_tracks: Vec::new(),
            search_artists: Vec::new(),
            is_searching: false,
            search_generation: 0,
            last_search_input_at: None,
            pending_search_query: None,

            favorites_filter: String::new(),

            artist_profile: None,
            artist_loading: false,
            artist_error: None,
            artist_generation: 0,

            album_details: None,
            album_loading: false,
            album_error: None,
            album_generation: 0,

            current_track: None,
            queue: Vec::new(),
            queue_index: 0,
            playback: PlaybackStatus {
                is_playing: false,
                position_sec: 0,
                position_ms: 0,
                volume: 0.75,
                is_muted: false,
                is_finished: false,
                audio_level: 0.0,
            },
            is_loading_stream: false,
            pending_seek_sec: None,
            pending_pause_after_start: false,
            repeat_mode: RepeatMode::Off,
            shuffle_enabled: false,
            shuffle_history: Vec::new(),
            shuffle_bag: Vec::new(),
            is_wave_active: false,
            wave_settings: WaveSettings {
                source: "all".to_string(),
                ..Default::default()
            },
            wave_loading: false,
            wave_generation: 0,
            wave_cooldown: VecDeque::with_capacity(WAVE_COOLDOWN_CAPACITY + 2),
            wave_consecutive_skips: 0,
            wave_track_started_at: Instant::now(),
            consecutive_play_errors: 0,
            mini_ticker_hidden: false,
            home_render_limit: 40,
            last_finished_handled: false,

            lyrics_track_id: None,
            lyrics: ParsedLyrics::default(),
            lyrics_loading: false,
            vocal_envelopes: HashMap::new(),

            eq_gains: [0.0; 5],
            crossfade_ms: 500,
            cache_size_mb: 0.0,
            cache_limit_mb: 512,
            loudness_norm: false,
            hide_ai_tracks: false,

            theme_id,
            app_icon_id,
            is_light_theme,
            is_night_mode,

            yandex_authorized: false,
            yandex_account_name: None,
            yandex_migrated: false,
            yandex_migrating: false,
            yandex_token_input: String::new(),
            discord_rpc_enabled,
            discord_rpc_status: "Отключён".to_string(),
            last_discord_sync: Instant::now(),
            last_smtc_sync: Instant::now(),
            last_stats_tick: Instant::now(),
            accumulated_listen_sec: 0,

            handoff_offer: None,
            handoff_dismissed_updated_at: None,
            last_handoff_pull: Instant::now(),
            last_handoff_push: Instant::now(),

            stats_overview: None,
            stats_loading: false,
            stats_sub_tab: StatsSubTab::Artists,

            lan_host_info: None,
            lan_devices: Vec::new(),
            lan_pin_input: String::new(),
            lan_discovering: false,

            update_info: None,
            update_checking: false,
            update_progress: None,
            update_banner_dismissed: false,

            room_snapshot: None,
            room_name_input: "Комната Abyss".to_string(),
            room_code_input: String::new(),
            room_display_name: "Слушатель".to_string(),
            room_chat_input: String::new(),
            room_loading: false,
            last_room_poll: Instant::now(),

            active_overlay: ActiveOverlay::None,
            now_playing_open: false,
            now_playing_show_lyrics: true,
            settings_tab: SettingsTab::Appearance,
            import_input: String::new(),
            import_destination: "new_playlist".to_string(),
            import_playlist_name: String::new(),
            import_loading: false,
            import_result: None,
            command_query: String::new(),
            playlist_picker_new_name: String::new(),
            renaming_playlist_id: None,
            renaming_playlist_name: String::new(),

            toasts: Vec::new(),
        }
    }

    pub fn set_app_icon(&mut self, icon_id: &str, ctx: &egui::Context, backend: &Backend) {
        let norm = normalize_app_icon_id(icon_id);
        self.app_icon_id = norm.clone();
        backend.set_setting("app_icon", &norm);
        if let Some(icon_data) = Backend::load_app_icon_data(&norm) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(Arc::new(icon_data))));
        }
    }

    pub fn push_toast(&mut self, kind: ToastKind, message: impl Into<String>) {
        self.toasts.push(ToastItem {
            kind,
            message: message.into(),
            created_at: Instant::now(),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn prune_toasts(&mut self) {
        self.toasts
            .retain(|t| t.created_at.elapsed() < Duration::from_secs(4));
    }

    /// Strictly typed single-overlay helpers: at most ONE overlay can exist at any time!
    pub fn close_all_overlays(&mut self) {
        self.active_overlay = ActiveOverlay::None;
    }

    pub fn open_overlay(&mut self, overlay: ActiveOverlay) {
        if !overlay.is_equalizer() {
            self.now_playing_open = false;
        }
        self.active_overlay = overlay;
    }

    pub fn toggle_overlay(&mut self, overlay: ActiveOverlay) {
        let same = std::mem::discriminant(&self.active_overlay) == std::mem::discriminant(&overlay);
        if same {
            self.active_overlay = ActiveOverlay::None;
        } else {
            self.open_overlay(overlay);
        }
    }

    pub fn navigate(&mut self, tab: NavTab, backend: &Backend) {
        self.close_all_overlays();
        if self.active_tab != tab {
            self.nav_history.push(self.active_tab.clone());
            if self.nav_history.len() > 24 {
                self.nav_history.remove(0);
            }
            self.tab_changed_at = Instant::now();
        }
        self.active_tab = tab.clone();
        match tab {
            NavTab::Playlist(pid) => {
                backend.load_playlist_tracks_async(pid);
            }
            NavTab::Stats => {
                self.stats_loading = true;
                backend.load_stats_async(None);
            }
            NavTab::Artist { name, id } => {
                self.artist_generation += 1;
                self.artist_loading = true;
                self.artist_error = None;
                self.artist_profile = None;
                backend.load_artist_profile_async(name, id, self.artist_generation);
            }
            NavTab::Album { name, artist, id } => {
                self.album_generation += 1;
                self.album_loading = true;
                self.album_error = None;
                self.album_details = None;
                backend.load_album_details_async(name, artist, id, self.album_generation);
            }
            _ => {}
        }
    }

    pub fn go_back(&mut self, backend: &Backend) {
        self.close_all_overlays();
        if let Some(prev) = self.nav_history.pop() {
            self.active_tab = prev.clone();
            self.tab_changed_at = Instant::now();
            if let NavTab::Playlist(pid) = prev {
                backend.load_playlist_tracks_async(pid);
            }
        }
    }

    pub fn all_favorites(&self) -> Vec<TrackItem> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for t in self
            .favorite_online
            .iter()
            .chain(self.tracks.iter().filter(|t| t.is_favorite))
        {
            if self.favorite_ids.contains(&t.id) && seen.insert(t.id.clone()) {
                let mut cloned = t.clone();
                cloned.is_favorite = true;
                out.push(cloned);
            }
        }
        out.sort_by(|a, b| b.favorited_at.unwrap_or(0).cmp(&a.favorited_at.unwrap_or(0)));
        out
    }

    pub fn is_favorite(&self, track_id: &str) -> bool {
        self.favorite_ids.contains(track_id)
    }

    pub fn toggle_favorite(&mut self, track: &TrackItem, backend: &Backend) {
        let now_fav = !self.favorite_ids.contains(&track.id);
        if now_fav {
            self.favorite_ids.insert(track.id.clone());
            if !self.favorite_online.iter().any(|t| t.id == track.id) {
                let mut t = track.clone();
                t.is_favorite = true;
                t.favorited_at = Some(crate::backend::db::now_unix_ms());
                self.favorite_online.insert(0, t);
            }
        } else {
            self.favorite_ids.remove(&track.id);
            self.favorite_online.retain(|t| t.id != track.id);
        }
        for t in &mut self.tracks {
            if t.id == track.id {
                t.is_favorite = now_fav;
            }
        }
        if let Some(ref mut cur) = self.current_track {
            if cur.id == track.id {
                cur.is_favorite = now_fav;
            }
        }
        backend.set_track_favorite(track, now_fav);
        if self.is_wave_active && now_fav {
            backend.send_wave_feedback_async(
                self.wave_settings.genre.clone(),
                "like".to_string(),
                track.id.clone(),
                self.playback.position_sec as f64,
                track.artist_id.clone(),
            );
        }
        self.push_toast(
            ToastKind::Info,
            if now_fav {
                format!("Добавлено в избранное: {}", track.title)
            } else {
                format!("Удалено из избранного: {}", track.title)
            },
        );
    }

    // ── Daily Mix, Playlist Share & Undo Delete ─────────────────────────────

    pub fn rebuild_daily_mix(&mut self, force_new_seed: bool, _backend: &Backend) {
        if force_new_seed {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as u64)
                .unwrap_or(1);
            self.daily_mix_salt = self
                .daily_mix_salt
                .wrapping_add(1)
                .wrapping_add(nanos & 0xFFFF);
        }
        let favs = self.all_favorites();
        self.daily_mix = curated::build_daily_mix_seeded(
            &favs,
            &self.recent_tracks,
            &self.curated_playlists,
            self.daily_mix_salt,
        );
        if force_new_seed {
            self.push_toast(
                ToastKind::Success,
                format!("Плейлист дня обновлён ({} треков)", self.daily_mix.tracks.len()),
            );
        }
    }

    pub fn share_playlist_to_clipboard(
        &mut self,
        name: String,
        tracks: Vec<TrackItem>,
        backend: &Backend,
    ) {
        if tracks.is_empty() {
            self.push_toast(
                ToastKind::Warning,
                "В плейлисте пока нет треков для отправки",
            );
            return;
        }
        self.push_toast(ToastKind::Info, "Создаём ссылку на плейлист...");
        backend.create_playlist_share_async(name, tracks);
    }

    pub fn delete_playlist_with_undo(&mut self, playlist_id: &str, backend: &Backend) {
        // Commit any previously pending deletion first so we never drop an unpersisted delete
        if let Some((old_pl, _, _)) = self.pending_deleted_playlist.take() {
            let _ = backend.delete_playlist(&old_pl.id);
        }

        let Some(pos) = self.playlists.iter().position(|p| p.id == playlist_id) else {
            return;
        };
        let removed_pl = self.playlists.remove(pos);
        let removed_tracks = self
            .playlist_tracks_cache
            .remove(playlist_id)
            .unwrap_or_else(|| {
                let conn = backend.db.lock().unwrap_or_else(|e| e.into_inner());
                crate::backend::db::get_playlist_tracks(&conn, playlist_id).unwrap_or_default()
            });

        if matches!(&self.active_tab, NavTab::Playlist(pid) if pid == playlist_id) {
            self.navigate(NavTab::Library, backend);
        }

        self.pending_deleted_playlist = Some((removed_pl, removed_tracks, Instant::now()));
    }

    pub fn undo_delete_playlist(&mut self, _backend: &Backend) {
        if let Some((pl, tracks, _)) = self.pending_deleted_playlist.take() {
            let name = pl.name.clone();
            self.playlist_tracks_cache.insert(pl.id.clone(), tracks);
            self.playlists.insert(0, pl);
            self.push_toast(
                ToastKind::Success,
                format!("Плейлист «{}» восстановлен", name),
            );
        }
    }

    // ── Cloud Handoff ────────────────────────────────────────────────────────

    pub fn dismiss_handoff(&mut self) {
        if let Some(offer) = self.handoff_offer.take() {
            self.handoff_dismissed_updated_at = offer.updated_at;
        }
    }

    pub fn accept_handoff(&mut self, backend: &Backend) {
        let Some(offer) = self.handoff_offer.take() else {
            return;
        };
        self.handoff_dismissed_updated_at = offer.updated_at.clone();
        let Some(track) = offer.current_track else {
            return;
        };
        let queue = if !offer.queue_tracks.is_empty() {
            Some(offer.queue_tracks)
        } else {
            Some(vec![track.clone()])
        };
        self.is_wave_active = false;
        self.pending_seek_sec = if offer.position_sec > 2 {
            Some(offer.position_sec)
        } else {
            None
        };
        self.pending_pause_after_start = !offer.is_playing;
        self.play_track_in_queue(track, queue, false, backend);
        self.push_toast(
            ToastKind::Info,
            format!("Воспроизведение продолжено с {}", offer.device_name),
        );
    }

    // ── Wave Cooldown (60 tracks) & Next Preview ────────────────────────────

    pub fn next_wave_track(&self) -> Option<&TrackItem> {
        if !self.is_wave_active {
            return None;
        }
        self.queue.get(self.queue_index + 1)
    }

    pub fn record_wave_cooldown(&mut self, track: &TrackItem) {
        let meta = normalize_track_meta_key(&track.artist, &track.title);
        if self
            .wave_cooldown
            .iter()
            .any(|(id, m)| id == &track.id || m == &meta)
        {
            return;
        }
        self.wave_cooldown.push_back((track.id.clone(), meta));
        while self.wave_cooldown.len() > WAVE_COOLDOWN_CAPACITY {
            self.wave_cooldown.pop_front();
        }
    }

    pub fn is_in_wave_cooldown(&self, track: &TrackItem) -> bool {
        let meta = normalize_track_meta_key(&track.artist, &track.title);
        self.wave_cooldown
            .iter()
            .any(|(id, m)| id == &track.id || m == &meta)
    }

    // ── Shuffle Bag + History Helpers ───────────────────────────────────────

    fn next_shuffle_index(&mut self) -> Option<usize> {
        let len = self.queue.len();
        if len <= 1 {
            return Some(0);
        }
        let cur = self.queue_index;
        self.shuffle_bag.retain(|&idx| idx < len && idx != cur);
        if self.shuffle_bag.is_empty() {
            self.shuffle_bag = (0..len).filter(|&i| i != cur).collect();
        }
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as usize)
            .unwrap_or(1)
            ^ (self.shuffle_history.len().wrapping_mul(2654435761));
        let pick_pos = seed % self.shuffle_bag.len();
        let next_idx = self.shuffle_bag.swap_remove(pick_pos);
        self.shuffle_history.push(cur);
        if self.shuffle_history.len() > MAX_SHUFFLE_HISTORY {
            self.shuffle_history.remove(0);
        }
        Some(next_idx)
    }

    fn prev_shuffle_index(&mut self) -> Option<usize> {
        let len = self.queue.len();
        while let Some(prev) = self.shuffle_history.pop() {
            if prev < len && prev != self.queue_index {
                return Some(prev);
            }
        }
        None
    }

    // ── Core Playback & Queue Controls ──────────────────────────────────────

    pub fn play_track_in_queue(
        &mut self,
        track: TrackItem,
        new_queue: Option<Vec<TrackItem>>,
        allow_crossfade: bool,
        backend: &Backend,
    ) {
        if let Some(q) = new_queue {
            self.queue = q;
            self.queue_index = self
                .queue
                .iter()
                .position(|t| t.id == track.id)
                .unwrap_or(0);
            self.shuffle_history.clear();
            self.shuffle_bag.clear();
        } else if let Some(pos) = self.queue.iter().position(|t| t.id == track.id) {
            self.queue_index = pos;
        } else {
            self.queue.push(track.clone());
            self.queue_index = self.queue.len().saturating_sub(1);
        }

        if self.is_wave_active {
            self.record_wave_cooldown(&track);
        }

        self.current_track = Some(track.clone());
        self.is_loading_stream = true;
        self.last_finished_handled = false;
        self.accumulated_listen_sec = 0;
        self.wave_track_started_at = Instant::now();

        backend.play_track_async(track.clone(), allow_crossfade);

        // Prefetch next track automatically for gapless/instant skip
        if let Some(next_t) = self.queue.get(self.queue_index + 1) {
            backend.prefetch_track_async(next_t.audio_url.clone());
        }

        // Load lyrics & vocal envelope in background for word-level CDF alignment
        self.lyrics_track_id = Some(track.id.clone());
        self.lyrics = ParsedLyrics::default();
        self.lyrics_loading = true;
        backend.load_lyrics_async(track.clone());
        if !self.vocal_envelopes.contains_key(&track.audio_url) {
            backend.load_vocal_envelope_async(track.audio_url.clone());
        }

        // Persist queue state
        let qstate = QueueState {
            track_ids: self.queue.iter().map(|t| t.id.clone()).collect(),
            current_track_id: Some(track.id.clone()),
            position_sec: 0,
            queue_tracks: self.queue.iter().take(120).cloned().collect(),
        };
        backend.save_queue_state(&qstate);

        // Push playback state for Cloud Handoff
        if self.yandex_authorized {
            self.last_handoff_push = Instant::now();
            backend.cloud_push_playback_async(
                Some(track.clone()),
                self.queue.iter().take(30).cloned().collect(),
                0,
                true,
            );
        }

        // If hosting a room, sync playback
        if let Some(ref snap) = self.room_snapshot {
            if snap.is_host || snap.permissions.allow_playback_control {
                backend.room_sync_playback_async(snap.code.clone(), Some(track), 0.0, true);
            }
        }
    }

    pub fn toggle_play_pause(&mut self, backend: &Backend) {
        if self.current_track.is_none() {
            if let Some(first) = self
                .queue
                .first()
                .cloned()
                .or_else(|| self.tracks.first().cloned())
            {
                self.play_track_in_queue(first, None, false, backend);
            } else {
                // Exact match to App.tsx:1793 — if library is empty and Play is pressed, start My Wave!
                self.start_wave(false, backend);
            }
            return;
        }
        // If current_track was restored from saved queue on startup and audio stream isn't loaded yet, start it!
        if !self.playback.is_playing && self.playback.position_ms == 0 && self.playback.is_finished {
            if let Some(cur) = self.current_track.clone() {
                self.play_track_in_queue(cur, None, false, backend);
                return;
            }
        }
        if self.playback.is_playing {
            backend.pause();
            self.playback.is_playing = false;
        } else {
            backend.resume();
            self.playback.is_playing = true;
        }
        if self.yandex_authorized {
            self.last_handoff_push = Instant::now();
            backend.cloud_push_playback_async(
                self.current_track.clone(),
                self.queue.iter().take(30).cloned().collect(),
                self.playback.position_sec,
                self.playback.is_playing,
            );
        }
        if let Some(ref snap) = self.room_snapshot {
            if snap.is_host || snap.permissions.allow_playback_control {
                backend.room_sync_playback_async(
                    snap.code.clone(),
                    self.current_track.clone(),
                    self.playback.position_sec as f64,
                    self.playback.is_playing,
                );
            }
        }
    }

    pub fn play_next(&mut self, allow_crossfade: bool, backend: &Backend) {
        if self.queue.is_empty() {
            return;
        }

        // Wave telemetry + 4-consecutive-skip tail rebuild detection
        let mut rebuild_wave_tail = false;
        if self.is_wave_active {
            if let Some(cur) = self.current_track.clone() {
                let played_sec = self
                    .playback
                    .position_sec
                    .max(self.wave_track_started_at.elapsed().as_secs());
                if allow_crossfade {
                    // Natural finish resets consecutive skips
                    self.wave_consecutive_skips = 0;
                    backend.send_wave_feedback_async(
                        self.wave_settings.genre.clone(),
                        "trackFinished".to_string(),
                        cur.id,
                        played_sec as f64,
                        cur.artist_id,
                    );
                } else {
                    // Manual skip
                    backend.send_wave_feedback_async(
                        self.wave_settings.genre.clone(),
                        "skip".to_string(),
                        cur.id,
                        played_sec as f64,
                        cur.artist_id,
                    );
                    if played_sec < WAVE_SKIP_WINDOW_SECS {
                        self.wave_consecutive_skips = self.wave_consecutive_skips.saturating_add(1);
                        if self.wave_consecutive_skips >= WAVE_CONSECUTIVE_SKIP_THRESHOLD {
                            self.wave_consecutive_skips = 0;
                            rebuild_wave_tail = true;
                        }
                    } else {
                        self.wave_consecutive_skips = 0;
                    }
                }
            }
        }

        if self.repeat_mode == RepeatMode::One && allow_crossfade {
            if let Some(cur) = self.current_track.clone() {
                self.play_track_in_queue(cur, None, false, backend);
                return;
            }
        }

        if rebuild_wave_tail {
            // Discard stale tail beyond the next track and immediately fetch fresh Wave candidates
            let keep_len = (self.queue_index + 2).min(self.queue.len());
            self.queue.truncate(keep_len);
            self.push_toast(
                ToastKind::Info,
                "4 пропуска подряд — пересобираем поток Моей волны...",
            );
            if self.queue_index + 1 < self.queue.len() {
                let next_idx = self.queue_index + 1;
                if let Some(next_track) = self.queue.get(next_idx).cloned() {
                    self.queue_index = next_idx;
                    self.play_track_in_queue(next_track, None, false, backend);
                }
                self.start_wave(true, backend);
            } else {
                self.start_wave(false, backend);
            }
            return;
        }

        let next_idx = if self.shuffle_enabled && self.queue.len() > 1 {
            self.next_shuffle_index().unwrap_or(0)
        } else if self.queue_index + 1 < self.queue.len() {
            self.queue_index + 1
        } else if self.repeat_mode == RepeatMode::All {
            0
        } else if self.is_wave_active {
            // Auto-refill My Wave when approaching the end
            self.start_wave(true, backend);
            return;
        } else {
            return;
        };

        if let Some(next_track) = self.queue.get(next_idx).cloned() {
            self.queue_index = next_idx;
            self.play_track_in_queue(next_track, None, allow_crossfade, backend);
        }

        // Proactive Wave refill when <= 2 tracks left
        if self.is_wave_active
            && !self.wave_loading
            && self.queue.len().saturating_sub(self.queue_index) <= 2
        {
            self.start_wave(true, backend);
        }
    }

    pub fn play_prev(&mut self, backend: &Backend) {
        if self.playback.position_sec > 3 {
            backend.seek(0);
            return;
        }
        if self.queue.is_empty() {
            return;
        }
        let prev_idx = if self.shuffle_enabled {
            self.prev_shuffle_index().unwrap_or_else(|| {
                if self.queue_index > 0 {
                    self.queue_index - 1
                } else {
                    0
                }
            })
        } else if self.queue_index > 0 {
            self.queue_index - 1
        } else if self.repeat_mode == RepeatMode::All {
            self.queue.len() - 1
        } else {
            0
        };
        if let Some(prev_track) = self.queue.get(prev_idx).cloned() {
            self.queue_index = prev_idx;
            self.play_track_in_queue(prev_track, None, false, backend);
        }
    }

    pub fn start_wave(&mut self, append: bool, backend: &Backend) {
        if self.wave_settings.source == "yandex" && !self.yandex_authorized {
            self.settings_tab = SettingsTab::Account;
            self.open_overlay(ActiveOverlay::Settings);
            self.push_toast(
                ToastKind::Info,
                "Войдите через Яндекс ID, чтобы запустить волну Яндекс Музыки",
            );
            return;
        }
        self.wave_generation += 1;
        let gen = self.wave_generation;
        self.is_wave_active = true;
        self.wave_loading = true;
        self.consecutive_play_errors = 0;
        if !append {
            self.wave_consecutive_skips = 0;
            self.is_loading_stream = true;
        }
        let q_id = if append {
            self.current_track.as_ref().map(|t| t.id.clone())
        } else {
            None
        };
        let lang = self
            .wave_settings
            .language
            .clone()
            .filter(|l| l != "Любой");
        backend.load_wave_async(
            self.wave_settings.mood.clone(),
            self.wave_settings.activity.clone(),
            self.wave_settings.character.clone(),
            self.wave_settings.genre.clone(),
            lang,
            self.wave_settings.source.clone(),
            q_id,
            append,
            gen,
        );
    }

    pub fn dislike_track(&mut self, track: TrackItem, backend: &Backend) {
        let is_cur = self
            .current_track
            .as_ref()
            .map(|c| c.id == track.id)
            .unwrap_or(false);
        self.record_wave_cooldown(&track);
        self.queue.retain(|t| t.id != track.id);
        if self.queue_index >= self.queue.len() && !self.queue.is_empty() {
            self.queue_index = self.queue.len() - 1;
        }
        backend.dislike_wave_track_async(track.clone());
        self.push_toast(
            ToastKind::Info,
            format!("Трек скрыт из рекомендаций: {}", track.title),
        );
        if is_cur {
            if let Some(next) = self.queue.get(self.queue_index).cloned() {
                self.play_track_in_queue(next, None, false, backend);
            } else if self.is_wave_active {
                self.start_wave(false, backend);
            }
        }
    }

    pub fn trigger_search(&mut self, backend: &Backend) {
        self.search_generation += 1;
        let q = self.search_query.trim().to_string();
        if q.is_empty() {
            self.search_tracks.clear();
            self.search_artists.clear();
            self.is_searching = false;
            return;
        }
        self.is_searching = true;
        backend.search_async(q, self.search_source.clone(), self.search_generation);
    }

    pub fn frontend_sync_prefs(&self) -> FrontendSyncPrefs {
        FrontendSyncPrefs {
            theme_id: Some(self.theme_id.clone()),
            is_night_mode: Some(self.is_night_mode),
            wave_settings: None,
            online_favs: self.favorite_online.clone(),
            liked_artists: vec![],
        }
    }

    pub fn handle_event(&mut self, event: BackendEvent, backend: &Backend) {
        match event {
            BackendEvent::InitialDataLoaded {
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
            } => {
                self.favorite_ids.clear();
                for t in &tracks {
                    if t.is_favorite {
                        self.favorite_ids.insert(t.id.clone());
                    }
                }
                for t in &favorite_online {
                    self.favorite_ids.insert(t.id.clone());
                }
                self.tracks = tracks;
                self.favorite_online = favorite_online;
                // Keep any playlist currently in Undo-delete window hidden from the visible list
                let pending_del_id = self
                    .pending_deleted_playlist
                    .as_ref()
                    .map(|(pl, _, _)| pl.id.clone());
                self.playlists = playlists
                    .into_iter()
                    .filter(|p| pending_del_id.as_deref() != Some(p.id.as_str()))
                    .collect();
                self.recent_tracks = recent;
                self.top_tracks = top;
                for (i, g) in eq_gains.iter().take(5).enumerate() {
                    self.eq_gains[i] = *g;
                }
                self.crossfade_ms = crossfade_ms as u32;
                self.cache_size_mb = cache_size_mb;
                self.cache_limit_mb = cache_limit_mb;
                self.loudness_norm = loudness_norm;
                self.hide_ai_tracks = hide_ai_tracks;

                let favs = self.all_favorites();
                self.daily_mix = curated::build_daily_mix_seeded(
                    &favs,
                    &self.recent_tracks,
                    &self.curated_playlists,
                    self.daily_mix_salt,
                );

                // Restore saved queue on first load
                if !self.is_ready {
                    if let Some(qstate) = backend.load_queue_state() {
                        if !qstate.queue_tracks.is_empty() {
                            self.queue = qstate.queue_tracks;
                            if let Some(cid) = qstate.current_track_id {
                                if let Some(idx) = self.queue.iter().position(|t| t.id == cid) {
                                    self.queue_index = idx;
                                    self.current_track = Some(self.queue[idx].clone());
                                }
                            }
                        }
                    }
                }
                self.is_ready = true;
            }
            BackendEvent::YandexAuthStatus {
                is_authorized,
                account_name,
                is_migrated,
            } => {
                let became_auth = is_authorized && !self.yandex_authorized;
                self.yandex_authorized = is_authorized;
                if let Some(ref name) = account_name {
                    self.room_display_name = name.clone();
                }
                self.yandex_account_name = account_name;
                self.yandex_migrated = is_migrated;
                if became_auth {
                    self.last_handoff_pull = Instant::now();
                    backend.cloud_pull_async();
                } else if !is_authorized {
                    self.handoff_offer = None;
                }
            }
            BackendEvent::YandexAuthError(err) => {
                self.push_toast(ToastKind::Error, err);
            }
            BackendEvent::YandexMigrationDone {
                liked_count,
                playlists_created,
                playlist_tracks_added,
            } => {
                self.yandex_migrating = false;
                self.yandex_migrated = true;
                self.push_toast(
                    ToastKind::Success,
                    format!(
                        "Миграция завершена: {} лайков, {} плейлистов ({} треков)",
                        liked_count, playlists_created, playlist_tracks_added
                    ),
                );
            }
            BackendEvent::FolderScanned(all_tracks) => {
                for t in &all_tracks {
                    if t.is_favorite {
                        self.favorite_ids.insert(t.id.clone());
                    }
                }
                self.tracks = all_tracks;
            }
            BackendEvent::PlaylistTracksLoaded {
                playlist_id,
                tracks,
            } => {
                self.playlist_tracks_cache.insert(playlist_id, tracks);
            }
            BackendEvent::SearchResults { generation, result } => {
                if generation == self.search_generation {
                    self.search_tracks = result.tracks;
                    self.search_artists = result.artists;
                    self.is_searching = false;
                }
            }
            BackendEvent::WaveTracksLoaded {
                generation,
                append,
                result,
            } => {
                if generation != self.wave_generation {
                    return;
                }
                self.wave_loading = false;
                let raw_tracks = match result {
                    Ok(t) => t,
                    Err(e) => {
                        if !append {
                            self.is_loading_stream = false;
                            self.push_toast(ToastKind::Warning, e);
                        }
                        return;
                    }
                };
                if raw_tracks.is_empty() {
                    if !append {
                        self.is_loading_stream = false;
                        self.push_toast(
                            ToastKind::Warning,
                            "Не удалось подобрать треки для Моей волны",
                        );
                    }
                    return;
                }

                // Apply 60-track Wave cooldown filter (fall back to raw list if everything was in cooldown)
                let cooled: Vec<TrackItem> = raw_tracks
                    .iter()
                    .filter(|t| !self.is_in_wave_cooldown(t))
                    .cloned()
                    .collect();
                let tracks = if cooled.is_empty() {
                    raw_tracks
                } else {
                    cooled
                };

                if append {
                    let existing_ids: HashSet<String> =
                        self.queue.iter().map(|t| t.id.clone()).collect();
                    let existing_meta: HashSet<String> = self
                        .queue
                        .iter()
                        .map(|t| normalize_track_meta_key(&t.artist, &t.title))
                        .collect();
                    for t in tracks {
                        let meta = normalize_track_meta_key(&t.artist, &t.title);
                        if !existing_ids.contains(&t.id) && !existing_meta.contains(&meta) {
                            self.queue.push(t);
                        }
                    }
                } else {
                    let first = tracks[0].clone();
                    self.play_track_in_queue(first, Some(tracks), false, backend);
                }
            }
            BackendEvent::ArtistProfileLoaded {
                generation,
                profile,
            } => {
                if generation == self.artist_generation {
                    self.artist_loading = false;
                    match profile {
                        Ok(p) => self.artist_profile = Some(p),
                        Err(e) => self.artist_error = Some(e),
                    }
                }
            }
            BackendEvent::AlbumDetailsLoaded {
                generation,
                details,
            } => {
                if generation == self.album_generation {
                    self.album_loading = false;
                    match details {
                        Ok(d) => self.album_details = Some(d),
                        Err(e) => self.album_error = Some(e),
                    }
                }
            }
            BackendEvent::LyricsLoaded { track_id, lyrics } => {
                if self.lyrics_track_id.as_deref() == Some(&track_id) {
                    self.lyrics_loading = false;
                    let dur_sec = self
                        .current_track
                        .as_ref()
                        .filter(|t| t.id == track_id)
                        .map(|t| t.duration_seconds)
                        .unwrap_or(0);
                    self.lyrics = ParsedLyrics::from_raw_with_duration(
                        lyrics.synced_lyrics.as_deref(),
                        lyrics.plain_lyrics.as_deref(),
                        lyrics.instrumental,
                        dur_sec,
                    );
                    if self.lyrics.is_synced {
                        if let Some(audio_url) =
                            self.current_track.as_ref().map(|t| t.audio_url.clone())
                        {
                            if let Some(env) = self.vocal_envelopes.get(&audio_url).cloned() {
                                self.lyrics
                                    .align_with_vocal_envelope(&env.energy, env.frame_ms);
                            }
                        }
                    }
                }
            }
            BackendEvent::VocalEnvelopeLoaded {
                audio_url,
                envelope,
            } => {
                if self.vocal_envelopes.len() >= 16 {
                    if let Some(first_key) = self.vocal_envelopes.keys().next().cloned() {
                        self.vocal_envelopes.remove(&first_key);
                    }
                }
                let is_current = self
                    .current_track
                    .as_ref()
                    .map(|t| t.audio_url == audio_url)
                    .unwrap_or(false);
                if is_current && self.lyrics.is_synced {
                    self.lyrics
                        .align_with_vocal_envelope(&envelope.energy, envelope.frame_ms);
                }
                self.vocal_envelopes.insert(audio_url, envelope);
            }
            BackendEvent::StatsLoaded(ov) => {
                self.stats_loading = false;
                self.stats_overview = Some(ov);
            }
            BackendEvent::ExternalImportDone(res) => {
                self.import_loading = false;
                match res {
                    Ok(info) => {
                        self.push_toast(
                            ToastKind::Success,
                            format!(
                                "Импортировано {} треков в «{}»",
                                info.tracks.len(),
                                info.playlist_name
                            ),
                        );
                        self.import_result = Some(info);
                    }
                    Err(e) => self.push_toast(ToastKind::Error, e),
                }
            }
            BackendEvent::CacheSizeUpdated(mb) => {
                self.cache_size_mb = mb;
            }
            BackendEvent::PlaybackStarted { track_id, ok } => {
                if self.current_track.as_ref().map(|t| t.id.as_str()) == Some(&track_id) {
                    self.is_loading_stream = false;
                    match ok {
                        Ok(()) => {
                            self.consecutive_play_errors = 0;
                            self.wave_track_started_at = Instant::now();
                            if let Some(sec) = self.pending_seek_sec.take() {
                                backend.seek(sec);
                            }
                            if self.pending_pause_after_start {
                                self.pending_pause_after_start = false;
                                backend.pause();
                                self.playback.is_playing = false;
                            }
                            // Retry vocal envelope analysis once track starts streaming/caching
                            if let Some(ref cur) = self.current_track {
                                if !self.vocal_envelopes.contains_key(&cur.audio_url) {
                                    backend.load_vocal_envelope_async(cur.audio_url.clone());
                                }
                            }
                        }
                        Err(e) => {
                            self.pending_seek_sec = None;
                            self.pending_pause_after_start = false;
                            self.consecutive_play_errors =
                                self.consecutive_play_errors.saturating_add(1);
                            if self.is_wave_active && self.consecutive_play_errors <= 3 {
                                self.play_next(false, backend);
                            } else {
                                self.push_toast(
                                    ToastKind::Error,
                                    format!("Ошибка воспроизведения: {}", e),
                                );
                            }
                        }
                    }
                }
            }
            BackendEvent::MediaControl(action) => match action.as_str() {
                "play" => {
                    backend.resume();
                    self.playback.is_playing = true;
                }
                "pause" => {
                    backend.pause();
                    self.playback.is_playing = false;
                }
                "toggle" => self.toggle_play_pause(backend),
                "next" => self.play_next(false, backend),
                "previous" => self.play_prev(backend),
                "stop" => {
                    backend.stop();
                    self.playback.is_playing = false;
                }
                _ => {}
            },
            BackendEvent::MediaSeek(sec) => {
                backend.seek(sec);
            }
            BackendEvent::LanHostStarted(info) => {
                self.lan_host_info = Some(info);
            }
            BackendEvent::LanDevicesDiscovered(devs) => {
                self.lan_discovering = false;
                self.lan_devices = devs;
            }
            BackendEvent::LanSyncStatus { state, peer } => {
                let msg = if state == "transferred" {
                    format!("Синхронизация с {} завершена", peer)
                } else {
                    format!("Неверный PIN от {}", peer)
                };
                self.push_toast(
                    if state == "transferred" {
                        ToastKind::Success
                    } else {
                        ToastKind::Warning
                    },
                    msg,
                );
            }
            BackendEvent::SyncImported(summary) => {
                self.push_toast(
                    ToastKind::Success,
                    format!(
                        "Импорт от {}: {} треков, {} плейлистов",
                        summary.source_device, summary.tracks_imported, summary.playlists_imported
                    ),
                );
            }
            BackendEvent::CloudPlaybackPulled(pb_opt) => {
                let Some(offer) = pb_opt else {
                    return;
                };
                let Some(ref tr) = offer.current_track else {
                    return;
                };
                if offer.updated_at.is_some()
                    && offer.updated_at == self.handoff_dismissed_updated_at
                {
                    return;
                }
                if self.playback.is_playing
                    && self.current_track.as_ref().map(|c| c.id.as_str()) == Some(tr.id.as_str())
                {
                    return;
                }
                self.handoff_offer = Some(offer);
            }
            BackendEvent::AppUpdateChecked(info) => {
                let was_manual = self.update_checking;
                self.update_checking = false;
                if info.has_update {
                    self.update_banner_dismissed = false;
                    self.push_toast(
                        ToastKind::Info,
                        format!("Доступно обновление v{}", info.latest_version),
                    );
                } else if was_manual {
                    self.push_toast(
                        ToastKind::Info,
                        format!("Установлена последняя версия ({})", info.current_version),
                    );
                }
                self.update_info = Some(info);
            }
            BackendEvent::AppUpdateProgress { stage, percent, .. } => {
                self.update_progress = Some((stage, percent));
            }
            BackendEvent::RemoteCuratedLoaded(json_str) => {
                let parsed = curated::parse_curated_playlists_json(&json_str);
                if !parsed.is_empty() {
                    self.curated_playlists = parsed;
                    let favs = self.all_favorites();
                    self.daily_mix = curated::build_daily_mix_seeded(
                        &favs,
                        &self.recent_tracks,
                        &self.curated_playlists,
                        self.daily_mix_salt,
                    );
                }
            }
            BackendEvent::PlaylistShareCreated(res) => match res {
                Ok(link) => {
                    let copied = arboard::Clipboard::new()
                        .and_then(|mut cb| cb.set_text(link.clone()))
                        .is_ok();
                    if copied {
                        self.push_toast(
                            ToastKind::Success,
                            format!("Ссылка скопирована: {}", link),
                        );
                    } else {
                        self.push_toast(ToastKind::Info, format!("Ссылка: {}", link));
                    }
                }
                Err(e) => self.push_toast(ToastKind::Error, e),
            },
            BackendEvent::DeepLinkReceived(url) => {
                if share::is_abyss_share_link(&url) {
                    self.push_toast(
                        ToastKind::Info,
                        "Открываем плейлист по ссылке Abyss...",
                    );
                    self.import_loading = true;
                    backend.import_external_async(
                        url,
                        "new_playlist".to_string(),
                        None,
                        None,
                    );
                }
            }
            BackendEvent::RoomSnapshotUpdated(res) => {
                self.room_loading = false;
                match res {
                    Ok(snap) => {
                        if !snap.is_active {
                            self.room_snapshot = None;
                            self.push_toast(ToastKind::Info, "Хост закрыл комнату");
                            return;
                        }
                        // If guest: synchronize track, play/pause, and position drift > 3.5s
                        if !snap.is_host {
                            if let Some(ref host_track) = snap.current_track {
                                let cur_id = self.current_track.as_ref().map(|t| t.id.as_str());
                                if cur_id != Some(host_track.id.as_str()) {
                                    self.is_wave_active = false;
                                    self.pending_seek_sec = if snap.position_sec > 2.0 {
                                        Some(snap.position_sec as u64)
                                    } else {
                                        None
                                    };
                                    self.pending_pause_after_start = !snap.is_playing;
                                    self.play_track_in_queue(
                                        host_track.clone(),
                                        None,
                                        false,
                                        backend,
                                    );
                                } else {
                                    if snap.is_playing
                                        && !self.playback.is_playing
                                        && !self.is_loading_stream
                                    {
                                        backend.resume();
                                        self.playback.is_playing = true;
                                    } else if !snap.is_playing && self.playback.is_playing {
                                        backend.pause();
                                        self.playback.is_playing = false;
                                    }
                                    let drift =
                                        (self.playback.position_sec as f64 - snap.position_sec)
                                            .abs();
                                    if snap.is_playing && drift > 3.5 && !self.is_loading_stream {
                                        backend.seek(snap.position_sec.max(0.0) as u64);
                                    }
                                }
                            }
                        }
                        self.room_snapshot = Some(snap);
                    }
                    Err(e) => {
                        if self.room_snapshot.is_none() {
                            self.push_toast(ToastKind::Error, e);
                        }
                    }
                }
            }
            BackendEvent::RoomClosed => {
                self.room_snapshot = None;
                self.push_toast(ToastKind::Info, "Вы вышли из комнаты");
            }
            BackendEvent::Toast { kind, message } => {
                self.push_toast(kind, message);
            }
            _ => {}
        }
    }

    pub fn tick(&mut self, backend: &Backend) {
        self.prune_toasts();

        // Commit pending playlist deletion after the 6-second Undo window expires
        if let Some((_, _, deleted_at)) = &self.pending_deleted_playlist {
            if deleted_at.elapsed() >= Duration::from_secs(UNDO_PLAYLIST_DELETE_SECS) {
                if let Some((pl, _, _)) = self.pending_deleted_playlist.take() {
                    if let Err(e) = backend.delete_playlist(&pl.id) {
                        self.push_toast(ToastKind::Error, e);
                    }
                }
            }
        }

        // Poll direct in-process playback status (microsecond atomic reads!)
        let st = backend.playback_status();
        self.playback = st;

        // Reset consecutive Wave skip streak once user has listened for >= 20s
        if self.is_wave_active
            && self.playback.is_playing
            && self.playback.position_sec >= WAVE_SKIP_WINDOW_SECS
            && self.wave_consecutive_skips > 0
        {
            self.wave_consecutive_skips = 0;
        }

        // Auto-advance when track finishes
        if self.playback.is_finished && !self.last_finished_handled && !self.is_loading_stream {
            self.last_finished_handled = true;
            self.play_next(true, backend);
        } else if !self.playback.is_finished {
            self.last_finished_handled = false;
        }

        // Debounced live search (260ms)
        if let (Some(q), Some(at)) = (&self.pending_search_query, self.last_search_input_at) {
            if at.elapsed() >= Duration::from_millis(260) {
                self.search_query = q.clone();
                self.pending_search_query = None;
                self.trigger_search(backend);
            }
        }

        // Update SMTC every 800ms
        if self.last_smtc_sync.elapsed() >= Duration::from_millis(800) {
            self.last_smtc_sync = Instant::now();
            if self.current_track.is_some() {
                backend
                    .media
                    .set_playback(self.playback.is_playing, self.playback.position_sec);
            }
        }

        // Record listening time every 5 seconds while playing
        if self.last_stats_tick.elapsed() >= Duration::from_secs(5) {
            self.last_stats_tick = Instant::now();
            if self.playback.is_playing {
                if let Some(ref cur) = self.current_track {
                    self.accumulated_listen_sec += 5;
                    backend.record_listening_time(cur, 5);
                }
            }
        }

        // Cloud Handoff periodic push (12s while playing) & pull (25s while idle)
        if self.yandex_authorized {
            if self.playback.is_playing
                && self.current_track.is_some()
                && self.last_handoff_push.elapsed() >= Duration::from_secs(12)
            {
                self.last_handoff_push = Instant::now();
                backend.cloud_push_playback_async(
                    self.current_track.clone(),
                    self.queue.iter().take(30).cloned().collect(),
                    self.playback.position_sec,
                    true,
                );
            }
            if !self.playback.is_playing
                && self.last_handoff_pull.elapsed() >= Duration::from_secs(25)
            {
                self.last_handoff_pull = Instant::now();
                backend.cloud_pull_async();
            }
        }

        // Update Discord RPC every 4 seconds
        if self.last_discord_sync.elapsed() >= Duration::from_secs(4) {
            self.last_discord_sync = Instant::now();
            self.discord_rpc_status = backend.discord_rpc_status();
            if let Some(ref cur) = self.current_track {
                backend.update_discord_rpc(DiscordRpcPayload {
                    enabled: self.discord_rpc_enabled,
                    title: Some(cur.title.clone()),
                    artist: Some(cur.artist.clone()),
                    album: Some(cur.album.clone()),
                    cover_url: cur.cover_url.clone(),
                    is_playing: self.playback.is_playing,
                    position_sec: self.playback.position_sec,
                    duration_sec: cur.duration_seconds,
                    button_url: None,
                    button_label: None,
                });
            }
        }

        // Poll listening room every 2.5 seconds when active (and keep host playback synced)
        if self.last_room_poll.elapsed() >= Duration::from_millis(2500) {
            if let Some(ref snap) = self.room_snapshot {
                self.last_room_poll = Instant::now();
                if snap.is_host {
                    backend.room_sync_playback_async(
                        snap.code.clone(),
                        self.current_track.clone(),
                        self.playback.position_sec as f64,
                        self.playback.is_playing,
                    );
                }
                backend.room_poll_async(
                    snap.code.clone(),
                    self.room_display_name.clone(),
                    snap.is_host,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dummy_track(i: usize) -> TrackItem {
        TrackItem {
            id: format!("tr-{}", i),
            title: format!("Song {}", i),
            artist: format!("Artist {}", i),
            album: "Album".to_string(),
            duration_seconds: 180,
            source_type: "yandex".to_string(),
            audio_url: format!("ym://{}", i),
            cover_url: None,
            is_favorite: false,
            favorited_at: None,
            artist_id: None,
            origin_source: Some("yandex".to_string()),
            is_explicit: false,
        }
    }

    #[test]
    fn wave_cooldown_evicts_after_60_tracks() {
        let mut cooldown: VecDeque<(String, String)> = VecDeque::new();
        for i in 0..75 {
            let t = dummy_track(i);
            let meta = normalize_track_meta_key(&t.artist, &t.title);
            cooldown.push_back((t.id, meta));
            while cooldown.len() > WAVE_COOLDOWN_CAPACITY {
                cooldown.pop_front();
            }
        }
        assert_eq!(cooldown.len(), 60);
        assert!(!cooldown.iter().any(|(id, _)| id == "tr-0"));
        assert!(!cooldown.iter().any(|(id, _)| id == "tr-14"));
        assert!(cooldown.iter().any(|(id, _)| id == "tr-15"));
        assert!(cooldown.iter().any(|(id, _)| id == "tr-74"));
    }

    #[test]
    fn normalize_icon_id_defaults_to_silver() {
        assert_eq!(normalize_app_icon_id("violet"), "violet");
        assert_eq!(normalize_app_icon_id("OBSIDIAN"), "obsidian");
        assert_eq!(normalize_app_icon_id("silver"), "silver");
        assert_eq!(normalize_app_icon_id("unknown"), "silver");
    }
}
