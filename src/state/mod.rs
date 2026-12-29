pub mod curated;
pub mod lyrics;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::backend::db::{FrontendSyncPrefs, ListeningStatsOverview, QueueState};
use crate::backend::discord_rpc::DiscordRpcPayload;
use crate::backend::importer::ExternalImportResult;
use crate::backend::models::{PlaybackStatus, PlaylistItem, TrackItem};
use crate::backend::providers::{AlbumDetails, ArtistProfile, SearchArtistItem};
use crate::backend::rooms::RoomSnapshot;
use crate::backend::sync::{DiscoveredSyncDevice, LanSyncHostInfo};
use crate::backend::updater::AppUpdateInfo;
use crate::backend::Backend;
use crate::events::{BackendEvent, ToastKind};

use curated::CuratedPlaylist;
use lyrics::ParsedLyrics;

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
    pub recent_tracks: Vec<TrackItem>,
    pub top_tracks: Vec<TrackItem>,
    pub curated_playlists: Vec<CuratedPlaylist>,
    pub daily_mix: CuratedPlaylist,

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
    pub repeat_mode: RepeatMode,
    pub shuffle_enabled: bool,
    pub is_wave_active: bool,
    pub wave_settings: WaveSettings,
    pub wave_loading: bool,
    pub wave_generation: u64,
    pub consecutive_play_errors: u8,
    pub mini_ticker_hidden: bool,
    pub home_render_limit: usize,
    pub last_finished_handled: bool,

    // Lyrics
    pub lyrics_track_id: Option<String>,
    pub lyrics: ParsedLyrics,
    pub lyrics_loading: bool,

    // Audio DSP & Cache
    pub eq_gains: [f32; 5],
    pub crossfade_ms: u32,
    pub cache_size_mb: f64,
    pub cache_limit_mb: u64,
    pub loudness_norm: bool,
    pub hide_ai_tracks: bool,

    // Theme & Appearance
    pub theme_id: String,
    pub is_light_theme: bool,
    pub is_night_mode: bool,

    // Auth & Integrations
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
            recent_tracks: Vec::new(),
            top_tracks: Vec::new(),
            curated_playlists: curated,
            daily_mix,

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
            repeat_mode: RepeatMode::Off,
            shuffle_enabled: false,
            is_wave_active: false,
            wave_settings: WaveSettings {
                source: "all".to_string(),
                ..Default::default()
            },
            wave_loading: false,
            wave_generation: 0,
            consecutive_play_errors: 0,
            mini_ticker_hidden: false,
            home_render_limit: 40,
            last_finished_handled: false,

            lyrics_track_id: None,
            lyrics: ParsedLyrics::default(),
            lyrics_loading: false,

            eq_gains: [0.0; 5],
            crossfade_ms: 500,
            cache_size_mb: 0.0,
            cache_limit_mb: 512,
            loudness_norm: false,
            hide_ai_tracks: false,

            theme_id,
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
        self.push_toast(
            ToastKind::Info,
            if now_fav {
                format!("Добавлено в избранное: {}", track.title)
            } else {
                format!("Удалено из избранного: {}", track.title)
            },
        );
    }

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
        } else if let Some(pos) = self.queue.iter().position(|t| t.id == track.id) {
            self.queue_index = pos;
        } else {
            self.queue.push(track.clone());
            self.queue_index = self.queue.len().saturating_sub(1);
        }

        self.current_track = Some(track.clone());
        self.is_loading_stream = true;
        self.last_finished_handled = false;
        self.accumulated_listen_sec = 0;

        backend.play_track_async(track.clone(), allow_crossfade);

        // Prefetch next track automatically for gapless/instant skip
        if let Some(next_t) = self.queue.get(self.queue_index + 1) {
            backend.prefetch_track_async(next_t.audio_url.clone());
        }

        // Load lyrics in background
        self.lyrics_track_id = Some(track.id.clone());
        self.lyrics = ParsedLyrics::default();
        self.lyrics_loading = true;
        backend.load_lyrics_async(track.clone());

        // Persist queue state
        let qstate = QueueState {
            track_ids: self.queue.iter().map(|t| t.id.clone()).collect(),
            current_track_id: Some(track.id.clone()),
            position_sec: 0,
            queue_tracks: self.queue.iter().take(120).cloned().collect(),
        };
        backend.save_queue_state(&qstate);

        // If hosting a room, sync playback
        if let Some(ref snap) = self.room_snapshot {
            if snap.is_host || snap.permissions.allow_playback_control {
                backend.room_sync_playback_async(
                    snap.code.clone(),
                    Some(track),
                    0.0,
                    true,
                );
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
        if self.repeat_mode == RepeatMode::One && allow_crossfade {
            if let Some(cur) = self.current_track.clone() {
                self.play_track_in_queue(cur, None, false, backend);
                return;
            }
        }

        let next_idx = if self.shuffle_enabled && self.queue.len() > 1 {
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos() as usize)
                .unwrap_or(1);
            let mut idx = seed % self.queue.len();
            if idx == self.queue_index {
                idx = (idx + 1) % self.queue.len();
            }
            idx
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
        if self.is_wave_active && !self.wave_loading && self.queue.len().saturating_sub(self.queue_index) <= 2 {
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
        let prev_idx = if self.queue_index > 0 {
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
                self.playlists = playlists;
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
                self.daily_mix =
                    curated::build_daily_mix(&favs, &self.recent_tracks, &self.curated_playlists);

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
                self.yandex_authorized = is_authorized;
                if let Some(ref name) = account_name {
                    self.room_display_name = name.clone();
                }
                self.yandex_account_name = account_name;
                self.yandex_migrated = is_migrated;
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
                let tracks = match result {
                    Ok(t) => t,
                    Err(e) => {
                        if !append {
                            self.is_loading_stream = false;
                            self.push_toast(ToastKind::Warning, e);
                        }
                        return;
                    }
                };
                if tracks.is_empty() {
                    if !append {
                        self.is_loading_stream = false;
                        self.push_toast(
                            ToastKind::Warning,
                            "Не удалось подобрать треки для Моей волны",
                        );
                    }
                    return;
                }
                if append {
                    let existing: HashSet<String> =
                        self.queue.iter().map(|t| t.id.clone()).collect();
                    for t in tracks {
                        if !existing.contains(&t.id) {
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
                    self.lyrics = ParsedLyrics::from_raw(
                        lyrics.synced_lyrics.as_deref(),
                        lyrics.plain_lyrics.as_deref(),
                        lyrics.instrumental,
                    );
                }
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
                        }
                        Err(e) => {
                            self.consecutive_play_errors = self.consecutive_play_errors.saturating_add(1);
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
            BackendEvent::AppUpdateChecked(info) => {
                let was_manual = self.update_checking;
                self.update_checking = false;
                if info.has_update {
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
                                    self.play_track_in_queue(host_track.clone(), None, false, backend);
                                    if snap.position_sec > 2.0 {
                                        backend.seek(snap.position_sec as u64);
                                    }
                                    if !snap.is_playing {
                                        backend.pause();
                                        self.playback.is_playing = false;
                                    }
                                } else {
                                    if snap.is_playing && !self.playback.is_playing && !self.is_loading_stream {
                                        backend.resume();
                                        self.playback.is_playing = true;
                                    } else if !snap.is_playing && self.playback.is_playing {
                                        backend.pause();
                                        self.playback.is_playing = false;
                                    }
                                    let drift = (self.playback.position_sec as f64 - snap.position_sec).abs();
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

        // Poll direct in-process playback status (microsecond atomic reads!)
        let st = backend.playback_status();
        self.playback = st;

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
