pub mod curated;
pub mod lyrics;
pub mod share;

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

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
use crate::events::BackendEvent;
pub use crate::events::ToastKind;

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

fn default_wave_source() -> String {
    "all".to_string()
}

fn normalize_wave_source(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "yandex" => "yandex".to_string(),
        "spotify" => "spotify".to_string(),
        "soundcloud" => "soundcloud".to_string(),
        _ => "all".to_string(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WaveSettings {
    pub mood: Option<String>,
    pub activity: Option<String>,
    pub character: Option<String>,
    pub genre: Option<String>,
    pub language: Option<String>,
    #[serde(default = "default_wave_source")]
    pub source: String, // "all" | "yandex" | "spotify" | "soundcloud"
}

impl Default for WaveSettings {
    fn default() -> Self {
        Self {
            mood: None,
            activity: None,
            character: None,
            genre: None,
            language: None,
            source: default_wave_source(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToastItem {
    pub kind: ToastKind,
    pub message: String,
    pub created_at: Instant,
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
    pub favorites_version: u64,
    cached_favorites: Vec<TrackItem>,
    cached_favorites_ver: u64,
    pub library_version: u64,
    cached_home_artists: Vec<(String, Option<String>, Option<String>, usize)>,
    cached_home_albums: Vec<(String, String, Option<String>, usize)>,
    cached_home_ver: u64,
    pub disliked_ids: HashSet<String>,
    pub disliked_meta: HashSet<String>,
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
    pub stream_loaded: bool,
    restored_position_sec: u64,
    pub play_generation: u64,
    last_handled_play_gen: u64,
    crossfade_triggered_for_id: Option<String>,
    pub pending_wave_advance: bool,
    pub is_loading_stream: bool,
    stream_loading_started_at: Option<Instant>,
    pub pending_seek_sec: Option<u64>,
    pending_seek_ms: Option<u64>,
    pending_room_seek_at: Option<Instant>,
    pub pending_pause_after_start: bool,
    pub repeat_mode: RepeatMode,
    pub shuffle_enabled: bool,
    pub shuffle_history: Vec<usize>,
    pub shuffle_bag: Vec<usize>,
    pub is_wave_active: bool,
    pub active_artist_wave: Option<(Option<String>, String)>,
    pub wave_settings: WaveSettings,
    pub wave_loading: bool,
    pub wave_generation: u64,
    pub wave_cooldown: VecDeque<(String, String)>, // (track_id, canonical_track_key), max 60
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
    lyrics_aligned_for_track_id: Option<String>,
    pub vocal_envelopes: HashMap<String, VocalEnvelope>,
    vocal_envelope_in_flight: HashSet<String>,

    // Audio DSP & Cache
    pub eq_gains: [f32; 10],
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
    discord_rpc_cleared: bool,
    last_discord_track_id: Option<String>,
    last_discord_is_playing: bool,
    last_discord_enabled: bool,
    last_discord_pos_sec: u64,
    last_discord_synced_at: Instant,
    pub last_smtc_sync: Instant,
    pub last_stats_tick: Instant,
    pub accumulated_listen_sec: u64,
    pending_listen_sec: u64,
    pending_listen_track: Option<TrackItem>,
    last_stats_view_refresh: Instant,

    pub handoff_offer: Option<CloudPlaybackState>,
    pub handoff_dismissed_updated_at: Option<String>,
    pub last_handoff_pull: Instant,
    last_cloud_lib_pull: Instant,
    pub last_handoff_push: Instant,

    // Stats
    pub stats_overview: Option<ListeningStatsOverview>,
    pub stats_loading: bool,
    pub stats_sub_tab: StatsSubTab,
    pub stats_selected_year: Option<i32>,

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
    pub room_connected: bool,
    pub room_latency_ms: Option<u32>,
    pub room_reconnecting: bool,
    room_clock_offset_ms: f64,
    room_clock_initialized: bool,
    last_room_playback_version: i64,
    last_room_seek_at: Option<Instant>,
    pending_room_local_push_until: Option<Instant>,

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
        let (disliked_ids, disliked_meta) = {
            let conn = backend.db.lock().unwrap_or_else(|e| e.into_inner());
            crate::backend::db::load_disliked_tracks(&conn)
        };
        let hide_ai_tracks = match backend.get_setting("hide_ai_tracks") {
            Some(val) => val == "1" || val.eq_ignore_ascii_case("true"),
            None => true,
        };
        let daily_mix = curated::build_daily_mix_filtered(
            &[],
            &[],
            &curated,
            0,
            &disliked_ids,
            &disliked_meta,
            hide_ai_tracks,
        );

        let theme_id = backend
            .get_setting("ui_theme_id")
            .unwrap_or_else(|| "abyss-violet".to_string());
        let app_icon_id = backend
            .get_setting("app_icon")
            .map(|v| normalize_app_icon_id(&v))
            .unwrap_or_else(|| "silver".to_string());
        // Dark theme only: default is_light_theme to false and clear any legacy light-theme flag
        let is_light_theme = false;
        if backend.get_setting("ui_light_theme").as_deref() == Some("1") {
            backend.set_setting("ui_light_theme", "0");
        }
        let is_night_mode = backend
            .get_setting("ui_night_mode")
            .map(|v| v == "1")
            .unwrap_or(false);
        let discord_rpc_enabled = backend
            .get_setting("discord_rpc_enabled")
            .map(|v| v != "0")
            .unwrap_or(true);
        let mut wave_settings = backend
            .get_setting("abyss_wave_settings")
            .and_then(|raw| serde_json::from_str::<WaveSettings>(&raw).ok())
            .unwrap_or_default();
        wave_settings.source = normalize_wave_source(&wave_settings.source);
        if wave_settings
            .language
            .as_deref()
            .map(|l| {
                let t = l.trim();
                t.is_empty() || t.eq_ignore_ascii_case("любой") || t.eq_ignore_ascii_case("any")
            })
            .unwrap_or(false)
        {
            wave_settings.language = None;
        }

        let saved_room_display_name = backend
            .get_setting("room_display_name")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Слушатель".to_string());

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
            favorites_version: 1,
            cached_favorites: Vec::new(),
            cached_favorites_ver: 0,
            library_version: 1,
            cached_home_artists: Vec::new(),
            cached_home_albums: Vec::new(),
            cached_home_ver: 0,
            disliked_ids,
            disliked_meta,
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
            playback: PlaybackStatus::default(),
            stream_loaded: false,
            restored_position_sec: 0,
            play_generation: 0,
            last_handled_play_gen: 0,
            crossfade_triggered_for_id: None,
            pending_wave_advance: false,
            is_loading_stream: false,
            stream_loading_started_at: None,
            pending_seek_sec: None,
            pending_seek_ms: None,
            pending_room_seek_at: None,
            pending_pause_after_start: false,
            repeat_mode: RepeatMode::Off,
            shuffle_enabled: false,
            shuffle_history: Vec::new(),
            shuffle_bag: Vec::new(),
            is_wave_active: false,
            active_artist_wave: None,
            wave_settings,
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
            lyrics_aligned_for_track_id: None,
            vocal_envelopes: HashMap::new(),
            vocal_envelope_in_flight: HashSet::new(),

            eq_gains: [0.0; 10],
            crossfade_ms: 500,
            cache_size_mb: 0.0,
            cache_limit_mb: 512,
            loudness_norm: false,
            hide_ai_tracks,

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
            discord_rpc_cleared: true,
            last_discord_track_id: None,
            last_discord_is_playing: false,
            last_discord_enabled: discord_rpc_enabled,
            last_discord_pos_sec: 0,
            last_discord_synced_at: Instant::now(),
            last_smtc_sync: Instant::now(),
            last_stats_tick: Instant::now(),
            accumulated_listen_sec: 0,
            pending_listen_sec: 0,
            pending_listen_track: None,
            last_stats_view_refresh: Instant::now(),

            handoff_offer: None,
            handoff_dismissed_updated_at: None,
            last_handoff_pull: Instant::now(),
            last_cloud_lib_pull: Instant::now(),
            last_handoff_push: Instant::now(),

            stats_overview: None,
            stats_loading: false,
            stats_sub_tab: StatsSubTab::Artists,
            stats_selected_year: None,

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
            room_display_name: saved_room_display_name,
            room_chat_input: String::new(),
            room_loading: false,
            room_connected: true,
            room_latency_ms: None,
            room_reconnecting: false,
            room_clock_offset_ms: 0.0,
            room_clock_initialized: false,
            last_room_playback_version: 0,
            last_room_seek_at: None,
            pending_room_local_push_until: None,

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

    pub fn set_light_theme_disabled_default(&mut self, backend: &Backend) {
        self.is_light_theme = false;
        backend.set_setting("ui_light_theme", "0");
    }

    pub fn set_volume_immediate(&mut self, volume: f32, backend: &Backend) {
        let v = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            self.playback.volume
        };
        self.playback.volume = v;
        self.playback.is_muted = false;
        backend.set_volume(v);
    }

    pub fn persist_wave_settings(&self, backend: &Backend) {
        if let Ok(json_str) = serde_json::to_string(&self.wave_settings) {
            backend.set_setting("abyss_wave_settings", &json_str);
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
        if !overlay.is_equalizer() && !overlay.is_queue() {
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

    fn activate_tab(&mut self, tab: &NavTab, backend: &Backend) {
        match tab {
            NavTab::Playlist(pid) => {
                backend.load_playlist_tracks_async(pid.clone());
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
                backend.load_artist_profile_async(name.clone(), id.clone(), self.artist_generation);
            }
            NavTab::Album { name, artist, id } => {
                self.album_generation += 1;
                self.album_loading = true;
                self.album_error = None;
                self.album_details = None;
                backend.load_album_details_async(
                    name.clone(),
                    artist.clone(),
                    id.clone(),
                    self.album_generation,
                );
            }
            _ => {}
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
        self.activate_tab(&tab, backend);
    }

    pub fn go_back(&mut self, backend: &Backend) {
        self.close_all_overlays();
        if let Some(prev) = self.nav_history.pop() {
            self.active_tab = prev.clone();
            self.tab_changed_at = Instant::now();
            self.activate_tab(&prev, backend);
        }
    }

    pub fn cached_favorites(&mut self) -> &[TrackItem] {
        if self.cached_favorites_ver != self.favorites_version {
            self.cached_favorites = self.all_favorites();
            self.cached_favorites_ver = self.favorites_version;
        }
        &self.cached_favorites
    }

    pub fn cached_home_artists_albums(
        &mut self,
    ) -> (
        &[(String, Option<String>, Option<String>, usize)],
        &[(String, String, Option<String>, usize)],
    ) {
        if self.cached_home_ver != self.library_version {
            let mut artist_map: BTreeMap<String, (String, Option<String>, Option<String>, usize)> =
                BTreeMap::new();
            let mut album_map: BTreeMap<String, (String, String, Option<String>, usize)> =
                BTreeMap::new();

            for tr in self.tracks.iter().chain(self.favorite_online.iter()) {
                let primary = tr
                    .artist
                    .split(&[',', ';'][..])
                    .next()
                    .unwrap_or(&tr.artist)
                    .trim()
                    .to_string();
                if !primary.is_empty()
                    && primary != "Неизвестный исполнитель"
                    && primary != "Локальный исполнитель"
                    && !primary.eq_ignore_ascii_case("unknown artist")
                {
                    let key = primary.to_lowercase();
                    let entry = artist_map.entry(key).or_insert_with(|| {
                        (
                            primary.clone(),
                            tr.artist_id.clone(),
                            tr.cover_url.clone(),
                            0,
                        )
                    });
                    entry.3 += 1;
                    if entry.1.is_none() && tr.artist_id.is_some() {
                        entry.1 = tr.artist_id.clone();
                    }
                    if entry.2.is_none() && tr.cover_url.is_some() {
                        entry.2 = tr.cover_url.clone();
                    }
                }

                let alb = tr.album.trim();
                if !alb.is_empty() && alb != "Яндекс Музыка" && alb != "Локальная медиатека" {
                    let akey = alb.to_lowercase();
                    let aentry = album_map.entry(akey).or_insert_with(|| {
                        (
                            alb.to_string(),
                            if primary.is_empty() {
                                tr.artist.clone()
                            } else {
                                primary.clone()
                            },
                            tr.cover_url.clone(),
                            0,
                        )
                    });
                    aentry.3 += 1;
                    if aentry.2.is_none() && tr.cover_url.is_some() {
                        aentry.2 = tr.cover_url.clone();
                    }
                }
            }

            let mut home_artists: Vec<(String, (String, Option<String>, Option<String>, usize))> =
                artist_map.into_iter().collect();
            home_artists.sort_by(|(ka, va), (kb, vb)| vb.3.cmp(&va.3).then_with(|| ka.cmp(kb)));
            self.cached_home_artists = home_artists
                .into_iter()
                .take(12)
                .map(|(_, v)| v)
                .collect();

            let mut home_albums: Vec<(String, (String, String, Option<String>, usize))> =
                album_map.into_iter().collect();
            home_albums.sort_by(|(ka, va), (kb, vb)| vb.3.cmp(&va.3).then_with(|| ka.cmp(kb)));
            self.cached_home_albums = home_albums
                .into_iter()
                .take(12)
                .map(|(_, v)| v)
                .collect();

            self.cached_home_ver = self.library_version;
        }
        (&self.cached_home_artists, &self.cached_home_albums)
    }

    pub fn all_favorites(&self) -> Vec<TrackItem> {
        let mut by_id: HashMap<String, TrackItem> = HashMap::new();
        for t in self
            .favorite_online
            .iter()
            .chain(self.tracks.iter().filter(|t| t.is_favorite))
        {
            if !self.favorite_ids.contains(&t.id) {
                continue;
            }
            let entry = by_id.entry(t.id.clone()).or_insert_with(|| {
                let mut cloned = t.clone();
                cloned.is_favorite = true;
                cloned
            });
            let new_ts = t.favorited_at.unwrap_or(0);
            let cur_ts = entry.favorited_at.unwrap_or(0);
            if new_ts > cur_ts {
                entry.favorited_at = t.favorited_at;
            }
            if entry.cover_url.is_none() && t.cover_url.is_some() {
                entry.cover_url = t.cover_url.clone();
            }
        }
        let mut out: Vec<TrackItem> = by_id.into_values().collect();
        out.sort_by(|a, b| {
            b.favorited_at
                .unwrap_or(0)
                .cmp(&a.favorited_at.unwrap_or(0))
                .then_with(|| a.id.cmp(&b.id))
        });
        out
    }

    pub fn is_favorite(&self, track_id: &str) -> bool {
        self.favorite_ids.contains(track_id)
    }

    pub fn toggle_favorite(&mut self, track: &TrackItem, backend: &Backend) {
        let now_fav = !self.favorite_ids.contains(&track.id);
        let now_ms = crate::backend::db::now_unix_ms();
        let stamped_ts = if now_fav { Some(now_ms) } else { None };
        let mut stamped = track.clone();
        stamped.is_favorite = now_fav;
        stamped.favorited_at = stamped_ts;

        if now_fav {
            self.favorite_ids.insert(track.id.clone());
            self.favorite_online.retain(|t| t.id != track.id);
            self.favorite_online.insert(0, stamped.clone());
            self.disliked_ids.remove(&track.id);
            let norm_id = track.id.trim_start_matches("ym-");
            if !norm_id.is_empty() {
                self.disliked_ids.remove(norm_id);
            }
            let ck = crate::backend::wave_engine::canonical_track_key(&track.artist, &track.title);
            if !ck.is_empty() {
                self.disliked_meta.remove(&ck);
            }
            let mk =
                crate::backend::providers::canonical_wave_meta_key(&track.artist, &track.title);
            if !mk.is_empty() {
                self.disliked_meta.remove(&mk);
            }
        } else {
            self.favorite_ids.remove(&track.id);
            self.favorite_online.retain(|t| t.id != track.id);
        }
        self.favorites_version = self.favorites_version.wrapping_add(1);
        self.library_version = self.library_version.wrapping_add(1);
        for t in &mut self.tracks {
            if t.id == track.id {
                t.is_favorite = now_fav;
                t.favorited_at = stamped_ts;
            }
        }
        if let Some(ref mut cur) = self.current_track {
            if cur.id == track.id {
                cur.is_favorite = now_fav;
                cur.favorited_at = stamped_ts;
            }
        }
        for q in &mut self.queue {
            if q.id == track.id {
                q.is_favorite = now_fav;
                q.favorited_at = stamped_ts;
            }
        }
        backend.set_track_favorite_async(stamped.clone(), now_fav);
        if now_fav {
            crate::backend::wave_engine::record_wave_reaction(
                &stamped,
                crate::backend::wave_engine::WaveReaction::Like,
                true,
            );
        }
        if self.is_wave_active && now_fav {
            backend.send_wave_feedback_async(
                self.wave_settings.genre.clone(),
                "like".to_string(),
                track.id.clone(),
                self.playback.position_sec as f64,
                self.wave_feedback_artist_arg(),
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
        self.daily_mix = curated::build_daily_mix_filtered(
            &favs,
            &self.recent_tracks,
            &self.curated_playlists,
            self.daily_mix_salt,
            &self.disliked_ids,
            &self.disliked_meta,
            self.hide_ai_tracks,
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
            backend.delete_playlist_async(old_pl.id);
        }

        let Some(pos) = self.playlists.iter().position(|p| p.id == playlist_id) else {
            return;
        };
        let removed_pl = self.playlists.remove(pos);
        self.library_version = self.library_version.wrapping_add(1);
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
            self.library_version = self.library_version.wrapping_add(1);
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

    fn wave_feedback_artist_arg(&self) -> Option<String> {
        self.active_artist_wave.as_ref().map(|(id, _)| {
            id.as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| "__artist_wave__".to_string())
        })
    }

    pub fn record_wave_cooldown(&mut self, track: &TrackItem) {
        let meta = crate::backend::wave_engine::canonical_track_key(&track.artist, &track.title);
        if self
            .wave_cooldown
            .iter()
            .any(|(id, m)| id == &track.id || (!meta.is_empty() && m == &meta))
        {
            return;
        }
        self.wave_cooldown.push_back((track.id.clone(), meta));
        while self.wave_cooldown.len() > WAVE_COOLDOWN_CAPACITY {
            self.wave_cooldown.pop_front();
        }
    }

    pub fn is_in_wave_cooldown(&self, track: &TrackItem) -> bool {
        let meta = crate::backend::wave_engine::canonical_track_key(&track.artist, &track.title);
        self.wave_cooldown
            .iter()
            .any(|(id, m)| id == &track.id || (!meta.is_empty() && m == &meta))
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

    fn play_track_internal(
        &mut self,
        track: TrackItem,
        new_queue: Option<Vec<TrackItem>>,
        explicit_idx: Option<usize>,
        allow_crossfade: bool,
        from_room_sync: bool,
        backend: &Backend,
    ) {
        if let Some(mut q) = new_queue {
            if let Some(pos) = q.iter().position(|t| t.id == track.id) {
                self.queue = q;
                self.queue_index = pos;
            } else {
                q.insert(0, track.clone());
                self.queue = q;
                self.queue_index = 0;
            }
            self.shuffle_history.clear();
            self.shuffle_bag.clear();
        } else if let Some(idx) = explicit_idx {
            if self
                .queue
                .get(idx)
                .map(|t| t.id == track.id)
                .unwrap_or(false)
            {
                self.queue_index = idx;
            } else if let Some(pos) = self.queue.iter().position(|t| t.id == track.id) {
                self.queue_index = pos;
            } else {
                self.queue.push(track.clone());
                self.queue_index = self.queue.len().saturating_sub(1);
            }
        } else if let Some(pos) = self.queue.iter().position(|t| t.id == track.id) {
            self.queue_index = pos;
        } else {
            self.queue.push(track.clone());
            self.queue_index = self.queue.len().saturating_sub(1);
        }

        // Prune old played Wave queue prefix once queue_index > 40 (keep 20 previous tracks)
        if self.is_wave_active && self.queue_index > 40 {
            let drain_count = self.queue_index - 20;
            self.queue.drain(0..drain_count);
            self.queue_index -= drain_count;
        }

        if self.is_wave_active {
            self.record_wave_cooldown(&track);
        } else {
            self.active_artist_wave = None;
        }

        // Flush any batched listening time for the previous track before switching
        self.flush_pending_listening_time(backend);

        self.play_generation = self.play_generation.wrapping_add(1);
        let gen = self.play_generation;
        self.current_track = Some(track.clone());
        self.stream_loaded = true;
        self.restored_position_sec = 0;
        self.is_loading_stream = true;
        self.stream_loading_started_at = Some(Instant::now());
        self.last_finished_handled = false;
        self.crossfade_triggered_for_id = None;
        self.pending_wave_advance = false;
        self.accumulated_listen_sec = 0;
        self.wave_track_started_at = Instant::now();

        backend.play_track_async(track.clone(), allow_crossfade, gen);

        // Prefetch next track automatically for gapless/instant skip
        if let Some(next_t) = self.queue.get(self.queue_index + 1) {
            backend.prefetch_track_async(next_t.audio_url.clone());
        }

        // Load lyrics & vocal envelope in background for word-level CDF alignment
        self.lyrics_track_id = Some(track.id.clone());
        self.lyrics = ParsedLyrics::default();
        self.lyrics_loading = true;
        self.lyrics_aligned_for_track_id = None;
        backend.load_lyrics_async(track.clone());
        if !track.audio_url.trim().is_empty()
            && !self.vocal_envelopes.contains_key(&track.audio_url)
            && self.vocal_envelope_in_flight.insert(track.audio_url.clone())
        {
            if self.vocal_envelope_in_flight.len() > 64 {
                self.vocal_envelope_in_flight.clear();
                self.vocal_envelope_in_flight.insert(track.audio_url.clone());
            }
            backend.load_vocal_envelope_async(track.audio_url.clone());
        }

        // Persist queue state asynchronously (never block UI thread!)
        let qstate = QueueState {
            track_ids: self.queue.iter().map(|t| t.id.clone()).collect(),
            current_track_id: Some(track.id.clone()),
            position_sec: self.pending_seek_sec.unwrap_or(0),
            queue_tracks: self.queue.iter().take(120).cloned().collect(),
        };
        backend.save_queue_state_async(qstate);

        // Sync room playback ONLY if this change did NOT come from a room sync snapshot!
        if !from_room_sync {
            if let Some(ref snap) = self.room_snapshot {
                if snap.is_host || snap.permissions.allow_playback_control {
                    let is_local = track.source_type == "local" || !track.audio_url.contains("://");
                    if is_local {
                        self.push_toast(
                            ToastKind::Warning,
                            "Локальный файл не может воспроизводиться у гостей комнаты",
                        );
                    } else {
                        let pos_sec = self
                            .pending_seek_ms
                            .map(|ms| ms as f64 / 1000.0)
                            .or_else(|| self.pending_seek_sec.map(|s| s as f64))
                            .unwrap_or(0.0);
                        self.pending_room_local_push_until =
                            Some(Instant::now() + Duration::from_millis(1800));
                        backend.room_sync_playback_async(
                            snap.code.clone(),
                            Some(track),
                            pos_sec,
                            !self.pending_pause_after_start,
                        );
                    }
                }
            }
        }
    }

    fn flush_pending_listening_time(&mut self, backend: &Backend) {
        if self.pending_listen_sec > 0 {
            if let Some(tr) = self.pending_listen_track.take() {
                let secs = self.pending_listen_sec;
                self.pending_listen_sec = 0;
                backend.record_listening_time_async(tr, secs);
            } else {
                self.pending_listen_sec = 0;
            }
        }
    }

    pub fn play_track_in_queue(
        &mut self,
        track: TrackItem,
        new_queue: Option<Vec<TrackItem>>,
        allow_crossfade: bool,
        backend: &Backend,
    ) {
        self.play_track_internal(track, new_queue, None, allow_crossfade, false, backend);
    }

    pub fn play_queue_index(&mut self, index: usize, allow_crossfade: bool, backend: &Backend) {
        if let Some(track) = self.queue.get(index).cloned() {
            self.play_track_internal(track, None, Some(index), allow_crossfade, false, backend);
        }
    }

    pub fn sync_room_seek(&self, pos_sec: f64, backend: &Backend) {
        if let Some(ref snap) = self.room_snapshot {
            if snap.is_host || snap.permissions.allow_playback_control {
                backend.room_sync_playback_async(
                    snap.code.clone(),
                    self.current_track.clone(),
                    pos_sec.max(0.0),
                    self.playback.is_playing,
                );
            }
        }
    }

    pub fn seek_to(&mut self, pos_sec: u64, backend: &Backend) {
        let clamped = self
            .current_track
            .as_ref()
            .map(|t| {
                if t.duration_seconds > 0 {
                    pos_sec.min(t.duration_seconds)
                } else {
                    pos_sec
                }
            })
            .unwrap_or(pos_sec);

        if !self.stream_loaded || !self.playback.has_loaded_source {
            self.restored_position_sec = clamped;
            self.playback.position_sec = clamped;
            self.playback.position_ms = clamped.saturating_mul(1000);
            if self.is_loading_stream {
                self.pending_seek_sec = Some(clamped);
            }
        } else {
            backend.seek(clamped);
            self.playback.position_sec = clamped;
            self.playback.position_ms = clamped.saturating_mul(1000);
        }

        self.crossfade_triggered_for_id = None;
        if let Some(ref snap) = self.room_snapshot {
            if snap.is_host || snap.permissions.allow_playback_control {
                self.pending_room_local_push_until =
                    Some(Instant::now() + Duration::from_millis(1800));
            }
        }
        self.sync_room_seek(clamped as f64, backend);

        if self.yandex_authorized {
            self.last_handoff_push = Instant::now();
            backend.cloud_push_playback_async(
                self.current_track.clone(),
                self.queue.iter().take(30).cloned().collect(),
                clamped,
                self.playback.is_playing,
            );
        }
    }

    fn start_restored_or_finished_current(&mut self, backend: &Backend) {
        let Some(cur) = self.current_track.clone() else {
            return;
        };
        let saved_pos = if !self.stream_loaded && self.restored_position_sec > 1 {
            Some(self.restored_position_sec)
        } else if !self.playback.is_finished && self.playback.position_sec > 1 {
            Some(self.playback.position_sec)
        } else {
            None
        };
        self.restored_position_sec = 0;
        if let Some(pos) = saved_pos {
            let dur = cur.duration_seconds;
            if dur == 0 || pos + 2 < dur {
                self.pending_seek_sec = Some(pos);
            }
        }
        self.pending_pause_after_start = false;
        let idx = Some(self.queue_index);
        self.play_track_internal(cur, None, idx, false, false, backend);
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
        // If actively loading a stream: within first 3s toggle pending pause; if stuck >3s, allow instant retry!
        if self.is_loading_stream && self.stream_loaded && !self.playback.has_loaded_source {
            let stuck = self
                .stream_loading_started_at
                .map(|t| t.elapsed() >= Duration::from_secs(3))
                .unwrap_or(false);
            if stuck {
                self.is_loading_stream = false;
                self.stream_loading_started_at = None;
                self.pending_pause_after_start = false;
                self.start_restored_or_finished_current(backend);
            } else {
                self.pending_pause_after_start = !self.pending_pause_after_start;
            }
            return;
        }
        // If current_track was restored from saved queue on startup, stopped, or finished, reload stream!
        if !self.stream_loaded || !self.playback.has_loaded_source || self.playback.is_finished {
            self.start_restored_or_finished_current(backend);
            return;
        }
        if self.playback.is_playing {
            backend.pause();
            self.playback.is_playing = false;
            self.flush_pending_listening_time(backend);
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
                let pos_sec = self.playback.position_ms as f64 / 1000.0;
                self.pending_room_local_push_until =
                    Some(Instant::now() + Duration::from_millis(1800));
                backend.room_sync_playback_async(
                    snap.code.clone(),
                    self.current_track.clone(),
                    pos_sec,
                    self.playback.is_playing,
                );
            }
        }
    }

    pub fn play_next(&mut self, allow_crossfade: bool, backend: &Backend) {
        self.play_next_internal(allow_crossfade, true, backend);
    }

    fn play_next_internal(
        &mut self,
        allow_crossfade: bool,
        send_wave_feedback: bool,
        backend: &Backend,
    ) {
        if self.queue.is_empty() {
            return;
        }

        // Wave telemetry + 4-consecutive-skip tail rebuild detection
        let mut rebuild_wave_tail = false;
        if self.is_wave_active && send_wave_feedback {
            if let Some(cur) = self.current_track.clone() {
                let played_sec = if self.is_loading_stream {
                    0
                } else {
                    self.playback
                        .position_sec
                        .min(self.wave_track_started_at.elapsed().as_secs())
                };
                let wave_artist_arg = self.wave_feedback_artist_arg();
                if allow_crossfade {
                    // Natural finish resets consecutive skips
                    self.wave_consecutive_skips = 0;
                    crate::backend::wave_engine::record_wave_reaction(
                        &cur,
                        crate::backend::wave_engine::WaveReaction::Complete,
                        self.favorite_ids.contains(&cur.id),
                    );
                    backend.send_wave_feedback_async(
                        self.wave_settings.genre.clone(),
                        "trackFinished".to_string(),
                        cur.id,
                        played_sec as f64,
                        wave_artist_arg,
                    );
                } else {
                    // Manual skip
                    let reaction = if played_sec < 15 {
                        crate::backend::wave_engine::WaveReaction::FastSkip
                    } else if played_sec < 45 {
                        crate::backend::wave_engine::WaveReaction::SlowSkip
                    } else {
                        crate::backend::wave_engine::WaveReaction::Complete
                    };
                    crate::backend::wave_engine::record_wave_reaction(
                        &cur,
                        reaction,
                        self.favorite_ids.contains(&cur.id),
                    );
                    backend.send_wave_feedback_async(
                        self.wave_settings.genre.clone(),
                        "skip".to_string(),
                        cur.id,
                        played_sec as f64,
                        wave_artist_arg,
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
                let idx = Some(self.queue_index);
                self.play_track_internal(cur, None, idx, false, false, backend);
                return;
            }
        }

        // If host of an active Listening Room has tracks in the shared Room Queue, pop and play the next one!
        if let Some(ref mut snap) = self.room_snapshot {
            if snap.is_host && !snap.queue.is_empty() {
                let next_entry = snap.queue.remove(0);
                let code = snap.code.clone();
                let entry_id = next_entry.id.clone();
                let next_track = next_entry.track;
                backend.room_queue_remove_async(code, entry_id);
                self.play_track_internal(next_track, None, None, allow_crossfade, false, backend);
                return;
            }
        }

        if rebuild_wave_tail {
            // Discard stale tail beyond the next track and immediately fetch fresh Wave candidates
            let keep_len = (self.queue_index + 2).min(self.queue.len());
            self.queue.truncate(keep_len);
            let toast_msg = if let Some((_, ref art)) = self.active_artist_wave {
                format!("4 пропуска подряд — обновляем волну по «{}»...", art)
            } else {
                "4 пропуска подряд — пересобираем поток Моей волны...".to_string()
            };
            self.push_toast(ToastKind::Info, toast_msg);
            if self.queue_index + 1 < self.queue.len() {
                let next_idx = self.queue_index + 1;
                self.play_queue_index(next_idx, false, backend);
                self.start_wave(true, backend);
            } else if let Some((art_id, art_name)) = self.active_artist_wave.clone() {
                self.start_artist_wave(art_id, art_name, backend);
            } else {
                self.start_wave(false, backend);
            }
            return;
        }

        // Bypass shuffle_enabled when My Wave is active so the personalized stream order stays intact!
        let next_idx = if self.shuffle_enabled && !self.is_wave_active && self.queue.len() > 1 {
            self.next_shuffle_index().unwrap_or(0)
        } else if self.queue_index + 1 < self.queue.len() {
            self.queue_index + 1
        } else if self.repeat_mode == RepeatMode::All && !self.is_wave_active {
            0
        } else if self.is_wave_active {
            // Auto-refill My Wave when at the last track and advance once loaded
            self.pending_wave_advance = true;
            if !self.wave_loading {
                self.start_wave(true, backend);
            }
            return;
        } else {
            return;
        };

        self.play_queue_index(next_idx, allow_crossfade, backend);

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
            self.seek_to(0, backend);
            return;
        }
        if self.queue.is_empty() {
            return;
        }
        let prev_idx = if self.shuffle_enabled && !self.is_wave_active {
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
        self.play_queue_index(prev_idx, false, backend);
    }

    pub fn start_wave(&mut self, append: bool, backend: &Backend) {
        // When refilling an active Artist Wave, stay on that Artist Wave instead of hijacking into My Wave
        if append {
            if let Some((art_id, art_name)) = self.active_artist_wave.clone() {
                self.wave_generation += 1;
                let gen = self.wave_generation;
                self.is_wave_active = true;
                self.wave_loading = true;
                let q_id = self.current_track.as_ref().map(|t| t.id.clone());
                backend.load_artist_wave_with_append_async(art_id, art_name, q_id, true, gen);
                return;
            }
        }

        self.wave_settings.source = normalize_wave_source(&self.wave_settings.source);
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
            self.active_artist_wave = None;
            self.wave_consecutive_skips = 0;
            self.pending_wave_advance = false;
            self.is_loading_stream = true;
            self.pending_seek_sec = None;
            self.pending_pause_after_start = false;
            self.last_finished_handled = false;
            self.persist_wave_settings(backend);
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
            .filter(|l| !l.trim().is_empty() && l != "Любой");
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

    pub fn start_artist_wave(
        &mut self,
        artist_id: Option<String>,
        artist_name: String,
        backend: &Backend,
    ) {
        let clean_name = artist_name.trim().to_string();
        if clean_name.is_empty() {
            return;
        }
        self.wave_generation += 1;
        let gen = self.wave_generation;
        self.is_wave_active = true;
        self.active_artist_wave = Some((artist_id.clone(), clean_name.clone()));
        self.wave_loading = true;
        self.is_loading_stream = true;
        self.wave_consecutive_skips = 0;
        self.consecutive_play_errors = 0;
        self.pending_seek_sec = None;
        self.pending_pause_after_start = false;
        self.last_finished_handled = false;
        self.push_toast(
            ToastKind::Info,
            format!("Запускаем волну по «{}»...", clean_name),
        );
        backend.load_artist_wave_with_append_async(artist_id, clean_name, None, false, gen);
    }

    pub fn start_genre_wave(
        &mut self,
        genre: Option<String>,
        mood: Option<String>,
        backend: &Backend,
    ) {
        self.wave_settings.source = normalize_wave_source(&self.wave_settings.source);
        if self.wave_settings.source == "yandex" && !self.yandex_authorized {
            self.settings_tab = SettingsTab::Account;
            self.open_overlay(ActiveOverlay::Settings);
            self.push_toast(
                ToastKind::Info,
                "Войдите через Яндекс ID, чтобы запустить волну Яндекс Музыки",
            );
            return;
        }
        self.active_artist_wave = None;
        self.wave_settings.genre = genre
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.wave_settings.mood = mood
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.wave_settings.activity = None;
        self.wave_settings.character = None;
        self.wave_settings.language = None;
        self.persist_wave_settings(backend);
        backend.cloud_push_prefs_async(self.frontend_sync_prefs());
        let label = match (&self.wave_settings.genre, &self.wave_settings.mood) {
            (Some(g), Some(m)) => format!("{} · {}", g, m),
            (Some(g), None) => g.clone(),
            (None, Some(m)) => m.clone(),
            (None, None) => "Моя волна".to_string(),
        };
        self.push_toast(ToastKind::Info, format!("Запускаем волну: {}...", label));
        self.start_wave(false, backend);
    }

    pub fn dislike_track(&mut self, track: TrackItem, backend: &Backend) {
        let is_cur = self
            .current_track
            .as_ref()
            .map(|c| c.id == track.id)
            .unwrap_or(false);
        self.disliked_ids.insert(track.id.clone());
        let norm_id = track.id.trim_start_matches("ym-");
        if !norm_id.is_empty() {
            self.disliked_ids.insert(norm_id.to_string());
        }
        let ck = crate::backend::wave_engine::canonical_track_key(&track.artist, &track.title);
        if !ck.is_empty() {
            self.disliked_meta.insert(ck);
        }
        let mk = crate::backend::providers::canonical_wave_meta_key(&track.artist, &track.title);
        if !mk.is_empty() {
            self.disliked_meta.insert(mk);
        }
        self.record_wave_cooldown(&track);
        crate::backend::wave_engine::record_wave_reaction(
            &track,
            crate::backend::wave_engine::WaveReaction::Dislike,
            false,
        );
        if self.is_wave_active {
            backend.send_wave_feedback_async(
                self.wave_settings.genre.clone(),
                "dislike".to_string(),
                track.id.clone(),
                self.playback.position_sec as f64,
                self.wave_feedback_artist_arg(),
            );
        }

        let removed_before = self
            .queue
            .iter()
            .take(self.queue_index)
            .filter(|t| t.id == track.id)
            .count();
        self.queue.retain(|t| t.id != track.id);
        self.queue_index = self.queue_index.saturating_sub(removed_before);

        backend.dislike_wave_track_async(track.clone());
        self.push_toast(
            ToastKind::Info,
            format!("Трек скрыт из рекомендаций: {}", track.title),
        );
        if is_cur {
            if self.queue_index < self.queue.len() {
                self.play_queue_index(self.queue_index, false, backend);
                if self.is_wave_active
                    && !self.wave_loading
                    && self.queue.len().saturating_sub(self.queue_index) <= 2
                {
                    self.start_wave(true, backend);
                }
            } else if let Some((art_id, art_name)) = self.active_artist_wave.clone() {
                self.start_artist_wave(art_id, art_name, backend);
            } else if self.is_wave_active {
                self.start_wave(false, backend);
            } else {
                backend.stop();
                self.play_generation = self.play_generation.wrapping_add(1);
                self.last_handled_play_gen = self.play_generation;
                self.current_track = None;
                self.stream_loaded = false;
                self.is_loading_stream = false;
                self.restored_position_sec = 0;
                self.playback.is_playing = false;
                self.queue_index = self.queue.len().saturating_sub(1);
            }
        } else {
            if self.queue_index >= self.queue.len() && !self.queue.is_empty() {
                self.queue_index = self.queue.len() - 1;
            }
            if self.is_wave_active
                && !self.wave_loading
                && self.queue.len().saturating_sub(self.queue_index) <= 2
            {
                self.start_wave(true, backend);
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
            wave_settings: serde_json::to_value(&self.wave_settings).ok(),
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
                disliked_ids,
                disliked_meta,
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
                if let Some(arr) = crate::backend::audio::migrate_eq_gains(&eq_gains) {
                    self.eq_gains = arr;
                } else {
                    self.eq_gains = [0.0; 10];
                    for (i, g) in eq_gains.iter().take(10).enumerate() {
                        self.eq_gains[i] = *g;
                    }
                }
                self.crossfade_ms = crossfade_ms as u32;
                self.cache_size_mb = cache_size_mb;
                self.cache_limit_mb = cache_limit_mb;
                self.loudness_norm = loudness_norm;
                self.hide_ai_tracks = hide_ai_tracks;
                self.disliked_ids = disliked_ids;
                self.disliked_meta = disliked_meta;

                self.favorites_version = self.favorites_version.wrapping_add(1);
                self.library_version = self.library_version.wrapping_add(1);
                self.playlist_tracks_cache.clear();
                if let NavTab::Playlist(ref pid) = self.active_tab {
                    backend.load_playlist_tracks_async(pid.clone());
                }

                let favs = self.all_favorites();
                crate::backend::wave_engine::hydrate_taste_profile(&favs, &self.recent_tracks);
                self.daily_mix = curated::build_daily_mix_filtered(
                    &favs,
                    &self.recent_tracks,
                    &self.curated_playlists,
                    self.daily_mix_salt,
                    &self.disliked_ids,
                    &self.disliked_meta,
                    self.hide_ai_tracks,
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
                                    self.stream_loaded = false;
                                    self.restored_position_sec = qstate.position_sec;
                                    self.playback.position_sec = qstate.position_sec;
                                    self.playback.position_ms =
                                        qstate.position_sec.saturating_mul(1000);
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
                    if self.room_display_name.trim().is_empty()
                        || self.room_display_name == "Слушатель"
                    {
                        self.room_display_name = name.clone();
                    }
                }
                self.yandex_account_name = account_name;
                self.yandex_migrated = is_migrated;
                if became_auth {
                    self.last_handoff_pull = Instant::now();
                    self.last_cloud_lib_pull = Instant::now();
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
                self.favorites_version = self.favorites_version.wrapping_add(1);
                self.library_version = self.library_version.wrapping_add(1);
            }
            BackendEvent::PlaylistTracksLoaded {
                playlist_id,
                tracks,
            } => {
                self.playlist_tracks_cache.insert(playlist_id, tracks);
                self.library_version = self.library_version.wrapping_add(1);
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
                        self.pending_wave_advance = false;
                        if !append {
                            self.is_loading_stream = false;
                            self.push_toast(ToastKind::Warning, e);
                        }
                        return;
                    }
                };
                if raw_tracks.is_empty() {
                    self.pending_wave_advance = false;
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
                let pre_ranked = if cooled.is_empty() {
                    raw_tracks
                } else {
                    cooled
                };
                let is_allowed_track = |t: &TrackItem| -> bool {
                    let norm_id = t.id.trim_start_matches("ym-");
                    let id_disliked = self.disliked_ids.contains(&t.id)
                        || (!norm_id.is_empty() && self.disliked_ids.contains(norm_id));
                    let ck =
                        crate::backend::wave_engine::canonical_track_key(&t.artist, &t.title);
                    let mk =
                        crate::backend::providers::canonical_wave_meta_key(&t.artist, &t.title);
                    let meta_disliked = (!ck.is_empty() && self.disliked_meta.contains(&ck))
                        || (!mk.is_empty() && self.disliked_meta.contains(&mk));
                    !id_disliked
                        && !meta_disliked
                        && (!self.hide_ai_tracks
                            || !crate::backend::importer::is_ai_track_item(t))
                };
                // For Artist Wave (`active_artist_wave.is_some()`), preserve the artist station's
                // native ordering instead of pulling unrelated global taste/foreign tracks ahead!
                let tracks = if let Some((_, ref target_artist)) = self.active_artist_wave {
                    let target_lc = target_artist.trim().to_lowercase();
                    let mut filtered: Vec<TrackItem> = pre_ranked
                        .into_iter()
                        .filter(is_allowed_track)
                        .collect();
                    // On fresh Artist Wave start, ensure the very first track is by the artist
                    // themselves (if available in the batch) so the vibe starts on-target!
                    if !append && !target_lc.is_empty() {
                        if let Some(pos) = filtered
                            .iter()
                            .position(|t| t.artist.to_lowercase().contains(&target_lc))
                        {
                            if pos > 0 {
                                let first = filtered.remove(pos);
                                filtered.insert(0, first);
                            }
                        }
                    }
                    filtered
                } else {
                    let wave_ctx = crate::backend::wave_engine::WaveContext {
                        mood: self.wave_settings.mood.clone(),
                        activity: self.wave_settings.activity.clone(),
                        character: self.wave_settings.character.clone(),
                        genre: self.wave_settings.genre.clone(),
                        language: self.wave_settings.language.clone(),
                        source: self.wave_settings.source.clone(),
                        hide_ai: self.hide_ai_tracks,
                        hour_of_day: crate::backend::wave_engine::current_local_hour(),
                    };
                    let prev_art = if append {
                        self.queue
                            .last()
                            .or(self.current_track.as_ref())
                            .map(|t| t.artist.as_str())
                    } else {
                        self.current_track.as_ref().map(|t| t.artist.as_str())
                    };
                    let ranked = crate::backend::wave_engine::rerank_and_diversify_candidates(
                        pre_ranked.clone(),
                        &self.favorite_ids,
                        &self.disliked_ids,
                        &self.disliked_meta,
                        &wave_ctx,
                        prev_art,
                    );
                    if ranked.is_empty() {
                        pre_ranked.into_iter().filter(is_allowed_track).collect()
                    } else {
                        ranked
                    }
                };

                if tracks.is_empty() {
                    self.pending_wave_advance = false;
                    if !append {
                        self.is_loading_stream = false;
                        self.push_toast(
                            ToastKind::Warning,
                            "Не удалось подобрать подходящие треки для волны",
                        );
                    }
                    return;
                }

                if append {
                    let old_len = self.queue.len();
                    let mut existing_ids: HashSet<String> =
                        self.queue.iter().map(|t| t.id.clone()).collect();
                    let mut existing_meta: HashSet<String> = self
                        .queue
                        .iter()
                        .map(|t| {
                            crate::backend::wave_engine::canonical_track_key(&t.artist, &t.title)
                        })
                        .filter(|k| !k.is_empty())
                        .collect();
                    for t in tracks {
                        let meta =
                            crate::backend::wave_engine::canonical_track_key(&t.artist, &t.title);
                        let meta_dup = !meta.is_empty() && existing_meta.contains(&meta);
                        if !existing_ids.contains(&t.id) && !meta_dup {
                            existing_ids.insert(t.id.clone());
                            if !meta.is_empty() {
                                existing_meta.insert(meta);
                            }
                            self.queue.push(t);
                        }
                    }
                    // Advance if user manually pressed Next on last Wave track OR playback finished awaiting refill
                    if self.queue.len() > old_len
                        && (self.pending_wave_advance
                            || self.playback.is_finished
                            || self.last_finished_handled)
                        && self.queue_index + 1 < self.queue.len()
                    {
                        let allow_cf = !self.pending_wave_advance;
                        self.pending_wave_advance = false;
                        let next_idx = self.queue_index + 1;
                        self.play_queue_index(next_idx, allow_cf, backend);
                    } else {
                        self.pending_wave_advance = false;
                        if !self.playback.has_loaded_source && !self.playback.is_playing {
                            self.is_loading_stream = false;
                            self.stream_loading_started_at = None;
                        }
                    }
                } else {
                    let first = tracks[0].clone();
                    self.pending_seek_sec = None;
                    self.pending_pause_after_start = false;
                    self.last_finished_handled = false;
                    self.pending_wave_advance = false;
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
                    if self.lyrics.is_synced
                        && self.lyrics_aligned_for_track_id.as_deref() != Some(track_id.as_str())
                    {
                        if let Some(audio_url) =
                            self.current_track.as_ref().map(|t| t.audio_url.clone())
                        {
                            if let Some(env) = self.vocal_envelopes.get(&audio_url).cloned() {
                                self.lyrics
                                    .align_with_vocal_envelope(&env.energy, env.frame_ms);
                                self.lyrics_aligned_for_track_id = Some(track_id.clone());
                            }
                        }
                    }
                }
            }
            BackendEvent::VocalEnvelopeLoaded {
                audio_url,
                envelope,
            } => {
                self.vocal_envelope_in_flight.remove(&audio_url);
                if self.vocal_envelopes.len() >= 16 && !self.vocal_envelopes.contains_key(&audio_url)
                {
                    let cur_url = self.current_track.as_ref().map(|t| t.audio_url.as_str());
                    if let Some(evict_key) = self
                        .vocal_envelopes
                        .keys()
                        .find(|k| Some(k.as_str()) != cur_url)
                        .cloned()
                    {
                        self.vocal_envelopes.remove(&evict_key);
                    }
                }
                let cur_id = self
                    .current_track
                    .as_ref()
                    .filter(|t| t.audio_url == audio_url)
                    .map(|t| t.id.clone());
                if let Some(cid) = cur_id {
                    if self.lyrics.is_synced
                        && self.lyrics_track_id.as_deref() == Some(cid.as_str())
                        && self.lyrics_aligned_for_track_id.as_deref() != Some(cid.as_str())
                    {
                        self.lyrics
                            .align_with_vocal_envelope(&envelope.energy, envelope.frame_ms);
                        self.lyrics_aligned_for_track_id = Some(cid);
                    }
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
            BackendEvent::PlaybackStarted {
                track_id,
                generation,
                result,
            } => {
                if generation == self.play_generation
                    && self.current_track.as_ref().map(|t| t.id.as_str()) == Some(&track_id)
                    && self.last_handled_play_gen != self.play_generation
                {
                    self.last_handled_play_gen = self.play_generation;
                    self.is_loading_stream = false;
                    self.stream_loading_started_at = None;
                    match result {
                        Ok(()) => {
                            self.consecutive_play_errors = 0;
                            self.wave_track_started_at = Instant::now();
                            if let Some(mut ms) = self.pending_seek_ms.take() {
                                if let Some(started_at) = self.pending_room_seek_at.take() {
                                    if !self.pending_pause_after_start {
                                        ms = ms.saturating_add(started_at.elapsed().as_millis() as u64);
                                    }
                                }
                                let clamped_ms = self
                                    .current_track
                                    .as_ref()
                                    .map(|t| {
                                        if t.duration_seconds > 0 {
                                            ms.min(t.duration_seconds.saturating_mul(1000))
                                        } else {
                                            ms
                                        }
                                    })
                                    .unwrap_or(ms);
                                backend.seek_ms(clamped_ms);
                                self.last_room_seek_at = Some(Instant::now());
                            } else if let Some(sec) = self.pending_seek_sec.take() {
                                self.pending_room_seek_at = None;
                                backend.seek(sec);
                            } else {
                                self.pending_room_seek_at = None;
                            }
                            if self.pending_pause_after_start {
                                self.pending_pause_after_start = false;
                                backend.pause();
                                self.playback.is_playing = false;
                            } else if self.yandex_authorized {
                                self.last_handoff_push = Instant::now();
                                backend.cloud_push_playback_async(
                                    self.current_track.clone(),
                                    self.queue.iter().take(30).cloned().collect(),
                                    self.playback.position_sec,
                                    true,
                                );
                            }
                            // Retry vocal envelope analysis once track starts streaming/caching (only if not already in-flight)
                            if let Some(ref cur) = self.current_track {
                                if !cur.audio_url.trim().is_empty()
                                    && !self.vocal_envelopes.contains_key(&cur.audio_url)
                                    && self.vocal_envelope_in_flight.insert(cur.audio_url.clone())
                                {
                                    backend.load_vocal_envelope_async(cur.audio_url.clone());
                                }
                            }
                        }
                        Err(e) => {
                            self.pending_seek_sec = None;
                            self.pending_seek_ms = None;
                            self.pending_room_seek_at = None;
                            self.pending_pause_after_start = false;
                            self.consecutive_play_errors =
                                self.consecutive_play_errors.saturating_add(1);
                            if self.is_wave_active && self.consecutive_play_errors <= 3 {
                                self.play_next_internal(false, false, backend);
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
                    if self.current_track.is_none() {
                        self.toggle_play_pause(backend);
                    } else if !self.is_loading_stream
                        && (!self.stream_loaded
                            || !self.playback.has_loaded_source
                            || self.playback.is_finished)
                    {
                        self.start_restored_or_finished_current(backend);
                    } else if self.is_loading_stream && self.stream_loaded {
                        self.pending_pause_after_start = false;
                    } else {
                        backend.resume();
                        self.playback.is_playing = true;
                        if let Some(ref snap) = self.room_snapshot {
                            if snap.is_host || snap.permissions.allow_playback_control {
                                let pos_sec = self.playback.position_ms as f64 / 1000.0;
                                self.pending_room_local_push_until =
                                    Some(Instant::now() + Duration::from_millis(1800));
                                backend.room_sync_playback_async(
                                    snap.code.clone(),
                                    self.current_track.clone(),
                                    pos_sec,
                                    true,
                                );
                            }
                        }
                    }
                }
                "pause" => {
                    backend.pause();
                    self.playback.is_playing = false;
                    self.flush_pending_listening_time(backend);
                    if let Some(ref snap) = self.room_snapshot {
                        if snap.is_host || snap.permissions.allow_playback_control {
                            let pos_sec = self.playback.position_ms as f64 / 1000.0;
                            self.pending_room_local_push_until =
                                Some(Instant::now() + Duration::from_millis(1800));
                            backend.room_sync_playback_async(
                                snap.code.clone(),
                                self.current_track.clone(),
                                pos_sec,
                                false,
                            );
                        }
                    }
                }
                "toggle" => self.toggle_play_pause(backend),
                "next" => self.play_next(false, backend),
                "previous" => self.play_prev(backend),
                "stop" => {
                    backend.stop();
                    self.flush_pending_listening_time(backend);
                    self.play_generation = self.play_generation.wrapping_add(1);
                    self.last_handled_play_gen = self.play_generation;
                    self.stream_loaded = false;
                    self.is_loading_stream = false;
                    self.stream_loading_started_at = None;
                    self.restored_position_sec = 0;
                    self.playback.is_playing = false;
                }
                _ => {}
            },
            BackendEvent::MediaSeek(sec) => {
                self.seek_to(sec, backend);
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
                if let Some(ref tid) = summary.frontend_prefs.theme_id {
                    let trimmed = tid.trim();
                    if !trimmed.is_empty() {
                        self.theme_id = trimmed.to_string();
                        backend.set_setting_async("ui_theme_id".to_string(), trimmed.to_string());
                    }
                }
                if let Some(night) = summary.frontend_prefs.is_night_mode {
                    self.is_night_mode = night;
                    backend.set_setting_async(
                        "ui_night_mode".to_string(),
                        if night { "1" } else { "0" }.to_string(),
                    );
                }
                if let Some(ref ws_val) = summary.frontend_prefs.wave_settings {
                    if let Ok(mut ws) = serde_json::from_value::<WaveSettings>(ws_val.clone()) {
                        ws.source = normalize_wave_source(&ws.source);
                        if ws
                            .language
                            .as_deref()
                            .map(|l| {
                                let t = l.trim();
                                t.is_empty()
                                    || t.eq_ignore_ascii_case("любой")
                                    || t.eq_ignore_ascii_case("any")
                            })
                            .unwrap_or(false)
                        {
                            ws.language = None;
                        }
                        self.wave_settings = ws;
                        if let Ok(json_str) = serde_json::to_string(&self.wave_settings) {
                            backend.set_setting_async("abyss_wave_settings".to_string(), json_str);
                        }
                    }
                }
                self.favorites_version = self.favorites_version.wrapping_add(1);
                self.library_version = self.library_version.wrapping_add(1);
                if summary.tracks_imported > 0 || summary.playlists_imported > 0 {
                    self.push_toast(
                        ToastKind::Success,
                        format!(
                            "Импорт от {}: {} треков, {} плейлистов",
                            summary.source_device,
                            summary.tracks_imported,
                            summary.playlists_imported
                        ),
                    );
                }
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
                if stage == "error" {
                    self.update_progress = None;
                } else {
                    self.update_progress = Some((stage, percent));
                }
            }
            BackendEvent::RemoteCuratedLoaded(json_str) => {
                let parsed = curated::parse_curated_playlists_json(&json_str);
                if !parsed.is_empty() {
                    self.curated_playlists = parsed;
                    let favs = self.all_favorites();
                    self.daily_mix = curated::build_daily_mix_filtered(
                        &favs,
                        &self.recent_tracks,
                        &self.curated_playlists,
                        self.daily_mix_salt,
                        &self.disliked_ids,
                        &self.disliked_meta,
                        self.hide_ai_tracks,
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
            BackendEvent::RoomConnectionState {
                connected,
                latency_ms,
                reconnecting,
            } => {
                self.room_connected = connected;
                self.room_latency_ms = latency_ms;
                self.room_reconnecting = reconnecting;
            }
            BackendEvent::RoomError(err) => {
                self.room_loading = false;
                self.push_toast(ToastKind::Error, err);
            }
            BackendEvent::RoomUpdated {
                snapshot,
                server_now_ms,
                rtt_ms,
            } => {
                self.room_loading = false;
                let snap = *snapshot;
                if !snap.is_active {
                    self.room_snapshot = None;
                    self.room_connected = true;
                    self.room_latency_ms = None;
                    self.room_reconnecting = false;
                    self.last_room_playback_version = 0;
                    self.pending_room_local_push_until = None;
                    self.push_toast(ToastKind::Info, "Хост закрыл комнату");
                    return;
                }

                // Update EMA half-RTT server clock offset (`server_now_ms - local_now_ms`)
                let now_local_ms = crate::backend::rooms::local_now_ms();
                if server_now_ms > 0 && now_local_ms > 0 {
                    let est_server_now = server_now_ms as f64 + (rtt_ms as f64 * 0.5);
                    let sample_offset = est_server_now - now_local_ms as f64;
                    if !self.room_clock_initialized {
                        self.room_clock_offset_ms = sample_offset;
                        self.room_clock_initialized = true;
                    } else {
                        self.room_clock_offset_ms =
                            self.room_clock_offset_ms * 0.75 + sample_offset * 0.25;
                    }
                }

                let same_room = self
                    .room_snapshot
                    .as_ref()
                    .map(|prev| prev.code == snap.code)
                    .unwrap_or(false);
                if !same_room {
                    self.last_room_playback_version = 0;
                    self.pending_room_local_push_until = None;
                    self.last_room_seek_at = None;
                }

                let pb_ver_changed = snap.playback_version > self.last_room_playback_version;
                let updated_by_me =
                    !snap.playback_updated_by.is_empty() && snap.playback_updated_by == snap.my_uid;
                let local_push_in_flight = self
                    .pending_room_local_push_until
                    .map(|until| Instant::now() < until)
                    .unwrap_or(false);

                // Versioned + echo-suppressed playback sync for BOTH guests and hosts:
                // - On fresh room join (`!same_room`), guests immediately sync to extrapolated live position.
                // - While in room: never echo our own push back to ourselves, and never overwrite an
                //   in-flight local push with an older `playback_version`.
                let should_apply_remote = if !same_room {
                    !snap.is_host
                } else if updated_by_me {
                    // Own push confirmed — clear local echo guard and do not jump ourselves
                    if pb_ver_changed {
                        self.pending_room_local_push_until = None;
                    }
                    false
                } else if local_push_in_flight && !pb_ver_changed {
                    false
                } else if !snap.is_host {
                    true
                } else {
                    snap.permissions.allow_playback_control && pb_ver_changed
                };

                if should_apply_remote {
                    if let Some(ref remote_track) = snap.current_track {
                        let target_ms = crate::backend::rooms::compute_room_target_pos_ms(
                            &snap,
                            self.room_clock_offset_ms,
                            now_local_ms,
                        );
                        let cur_id = self.current_track.as_ref().map(|t| t.id.as_str());
                        let needs_reload = cur_id != Some(remote_track.id.as_str())
                            || (!self.stream_loaded
                                && !self.is_loading_stream
                                && snap.is_playing);
                        if needs_reload {
                            self.is_wave_active = false;
                            self.pending_seek_sec = None;
                            self.pending_seek_ms = if target_ms > 900 {
                                Some(target_ms)
                            } else {
                                None
                            };
                            self.pending_room_seek_at = if snap.is_playing {
                                Some(Instant::now())
                            } else {
                                None
                            };
                            self.pending_pause_after_start = !snap.is_playing;
                            self.play_track_internal(
                                remote_track.clone(),
                                None,
                                None,
                                false,
                                true,
                                backend,
                            );
                        } else if !self.is_loading_stream {
                            if snap.is_playing && !self.playback.is_playing {
                                backend.resume();
                                self.playback.is_playing = true;
                            } else if !snap.is_playing && self.playback.is_playing {
                                backend.pause();
                                self.playback.is_playing = false;
                            }

                            let local_ms = self.playback.position_ms;
                            let drift_ms = (local_ms as i64 - target_ms as i64).abs();
                            let seek_cooldown_ok = self
                                .last_room_seek_at
                                .map(|t| t.elapsed() >= Duration::from_secs(3))
                                .unwrap_or(true);

                            if snap.is_playing {
                                // Immediate jump on explicit remote seek/version change (>1.5s), or gentle drift catch-up (>1.8s with 3s cooldown)
                                let threshold = if pb_ver_changed { 1500 } else { 1800 };
                                if drift_ms > threshold && (pb_ver_changed || seek_cooldown_ok) {
                                    backend.seek_ms(target_ms);
                                    self.playback.position_ms = target_ms;
                                    self.playback.position_sec = target_ms / 1000;
                                    self.last_room_seek_at = Some(Instant::now());
                                }
                            } else if pb_ver_changed && drift_ms > 900 {
                                // Paused seek sync!
                                backend.seek_ms(target_ms);
                                self.playback.position_ms = target_ms;
                                self.playback.position_sec = target_ms / 1000;
                                self.last_room_seek_at = Some(Instant::now());
                            }
                        }
                    }
                }

                if snap.playback_version > self.last_room_playback_version {
                    self.last_room_playback_version = snap.playback_version;
                }
                self.room_snapshot = Some(snap);
            }
            BackendEvent::RoomClosed(_code) => {
                self.room_loading = false;
                self.room_snapshot = None;
                self.room_connected = true;
                self.room_latency_ms = None;
                self.room_reconnecting = false;
                self.last_room_playback_version = 0;
                self.pending_room_local_push_until = None;
                self.push_toast(ToastKind::Info, "Вы вышли из комнаты");
            }
            BackendEvent::Toast { kind, message } => {
                self.push_toast(kind, message);
            }
            _ => {}
        }
    }

    pub fn flush_before_exit(&mut self, backend: &Backend) {
        self.flush_pending_listening_time(backend);
        if let Some(snap) = self.room_snapshot.take() {
            backend.room_leave_or_close_blocking(snap.code, snap.is_host);
        }
        if let Some((pl, _, _)) = self.pending_deleted_playlist.take() {
            let _ = backend.delete_playlist(&pl.id);
        }
        if !self.queue.is_empty() || self.current_track.is_some() {
            let pos = if self.stream_loaded || self.playback.has_loaded_source {
                self.playback.position_sec
            } else {
                self.restored_position_sec.max(self.playback.position_sec)
            };
            let qstate = QueueState {
                track_ids: self.queue.iter().map(|t| t.id.clone()).collect(),
                current_track_id: self.current_track.as_ref().map(|t| t.id.clone()),
                position_sec: pos,
                queue_tracks: self.queue.iter().take(120).cloned().collect(),
            };
            backend.save_queue_state(&qstate);
        }
        backend.clear_discord_rpc();
        backend.stop();
        self.stream_loaded = false;
        self.playback.is_playing = false;
    }

    pub fn tick(&mut self, backend: &Backend) {
        self.prune_toasts();

        // Commit pending playlist deletion asynchronously after the 6-second Undo window expires
        if let Some((_, _, deleted_at)) = &self.pending_deleted_playlist {
            if deleted_at.elapsed() >= Duration::from_secs(UNDO_PLAYLIST_DELETE_SECS) {
                if let Some((pl, _, _)) = self.pending_deleted_playlist.take() {
                    backend.delete_playlist_async(pl.id);
                }
            }
        }

        // Poll direct in-process playback status (microsecond atomic reads!)
        let mut st = backend.playback_status();
        if !st.has_loaded_source
            && !self.stream_loaded
            && self.current_track.is_some()
            && self.restored_position_sec > 0
        {
            st.position_sec = self.restored_position_sec;
            st.position_ms = self.restored_position_sec.saturating_mul(1000);
        }
        self.playback = st;

        // Reset consecutive Wave skip streak once user has listened for >= 20s
        if self.is_wave_active
            && self.playback.is_playing
            && !self.is_loading_stream
            && self.playback.position_sec >= WAVE_SKIP_WINDOW_SECS
            && self.wave_track_started_at.elapsed().as_secs() >= WAVE_SKIP_WINDOW_SECS
            && self.wave_consecutive_skips > 0
        {
            self.wave_consecutive_skips = 0;
        }

        // Stream loading watchdog: never stay stuck spinning at 0:00 forever (>25s -> recover!)
        if self.is_loading_stream {
            if let Some(started) = self.stream_loading_started_at {
                if started.elapsed() >= Duration::from_secs(25) {
                    self.is_loading_stream = false;
                    self.stream_loading_started_at = None;
                    self.pending_seek_sec = None;
                    self.pending_seek_ms = None;
                    self.pending_room_seek_at = None;
                    self.pending_pause_after_start = false;
                    self.play_generation = self.play_generation.wrapping_add(1);
                    self.last_handled_play_gen = self.play_generation;
                    backend.stop();
                    self.consecutive_play_errors = self.consecutive_play_errors.saturating_add(1);
                    if self.is_wave_active && self.consecutive_play_errors <= 3 {
                        self.play_next_internal(false, false, backend);
                    } else {
                        self.push_toast(
                            ToastKind::Warning,
                            "Таймаут загрузки трека — попробуйте включить ещё раз",
                        );
                    }
                }
            }
        }

        let is_room_guest = self
            .room_snapshot
            .as_ref()
            .map(|s| !s.is_host)
            .unwrap_or(false);

        // Proactive Crossfade before track finishes (disabled for Room guests so they never hijack room!)
        if !is_room_guest
            && self.crossfade_ms > 0
            && self.playback.is_playing
            && self.playback.has_loaded_source
            && self.repeat_mode != RepeatMode::One
            && !self.is_loading_stream
        {
            if let Some(ref cur) = self.current_track {
                let duration_ms = cur.duration_seconds.saturating_mul(1000);
                let cf_ms = self.crossfade_ms as u64;
                if duration_ms > cf_ms + 1500
                    && duration_ms.saturating_sub(self.playback.position_ms) <= cf_ms
                    && self.crossfade_triggered_for_id.as_deref() != Some(cur.id.as_str())
                {
                    let has_room_queue = self
                        .room_snapshot
                        .as_ref()
                        .map(|s| s.is_host && !s.queue.is_empty())
                        .unwrap_or(false);
                    let has_next = has_room_queue
                        || (self.shuffle_enabled
                            && !self.is_wave_active
                            && self.queue.len() > 1)
                        || self.queue_index + 1 < self.queue.len()
                        || (self.repeat_mode == RepeatMode::All && !self.queue.is_empty())
                        || self.is_wave_active;
                    if has_next {
                        self.crossfade_triggered_for_id = Some(cur.id.clone());
                        self.play_next(true, backend);
                    }
                }
            }
        }

        // Auto-advance when track finishes (Room guests wait for room host/controller!)
        if self.playback.is_finished && !self.last_finished_handled && !self.is_loading_stream {
            self.last_finished_handled = true;
            if !is_room_guest {
                self.play_next(true, backend);
            }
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

        // Batch listening time writes every 30s (instead of locking SQLite every 5s!),
        // and silently refresh Stats view every 5s while viewing Stats & playing.
        if self.last_stats_tick.elapsed() >= Duration::from_secs(5) {
            self.last_stats_tick = Instant::now();
            if self.playback.is_playing {
                if let Some(ref cur) = self.current_track {
                    self.accumulated_listen_sec += 5;
                    self.pending_listen_sec += 5;
                    self.pending_listen_track = Some(cur.clone());
                    if self.pending_listen_sec >= 30 {
                        self.flush_pending_listening_time(backend);
                    }
                }
                if self.active_tab == NavTab::Stats
                    && self.last_stats_view_refresh.elapsed() >= Duration::from_secs(5)
                {
                    self.last_stats_view_refresh = Instant::now();
                    self.flush_pending_listening_time(backend);
                    backend.load_stats_async(self.stats_selected_year);
                }
            }
        }

        // Cloud Handoff & Sync: dramatically reduced DB/Supabase frequency!
        // - Playback push: every 45s while playing (immediate on track start/seek/pause)
        // - Handoff-only check: every 75s when idle & not loading a stream
        // - Full library pull: every 6 minutes when idle & not loading a stream
        if self.yandex_authorized {
            if self.playback.is_playing
                && self.current_track.is_some()
                && !self.is_loading_stream
                && self.last_handoff_push.elapsed() >= Duration::from_secs(45)
            {
                self.last_handoff_push = Instant::now();
                backend.cloud_push_playback_async(
                    self.current_track.clone(),
                    self.queue.iter().take(30).cloned().collect(),
                    self.playback.position_sec,
                    true,
                );
            }
            if !self.playback.is_playing && !self.is_loading_stream {
                if self.last_cloud_lib_pull.elapsed() >= Duration::from_secs(360) {
                    self.last_cloud_lib_pull = Instant::now();
                    self.last_handoff_pull = Instant::now();
                    backend.cloud_pull_async();
                } else if self.last_handoff_pull.elapsed() >= Duration::from_secs(75) {
                    self.last_handoff_pull = Instant::now();
                    backend.cloud_pull_handoff_async();
                }
            }
        }

        // Discord RPC: only push on track change, play/pause toggle, seek (>2s drift), or enable toggle;
        // clear once when disabled or no current track.
        if !self.discord_rpc_enabled || self.current_track.is_none() {
            if !self.discord_rpc_cleared {
                backend.clear_discord_rpc();
                self.discord_rpc_cleared = true;
                self.last_discord_track_id = None;
                self.last_discord_enabled = self.discord_rpc_enabled;
            }
        } else if let Some(ref cur) = self.current_track {
            let expected_pos = if self.last_discord_is_playing {
                self.last_discord_pos_sec
                    .saturating_add(self.last_discord_synced_at.elapsed().as_secs())
            } else {
                self.last_discord_pos_sec
            };
            let pos_drift = self.playback.position_sec.abs_diff(expected_pos);
            let track_changed = self.last_discord_track_id.as_deref() != Some(cur.id.as_str());
            let play_changed = self.last_discord_is_playing != self.playback.is_playing;
            let toggle_changed = !self.last_discord_enabled || self.discord_rpc_cleared;

            if track_changed || play_changed || toggle_changed || pos_drift > 2 {
                backend.update_discord_rpc(DiscordRpcPayload {
                    enabled: true,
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
                self.discord_rpc_cleared = false;
                self.last_discord_track_id = Some(cur.id.clone());
                self.last_discord_is_playing = self.playback.is_playing;
                self.last_discord_enabled = true;
                self.last_discord_pos_sec = self.playback.position_sec;
                self.last_discord_synced_at = Instant::now();
            }
        }
        if self.last_discord_sync.elapsed() >= Duration::from_secs(4) {
            self.last_discord_sync = Instant::now();
            self.discord_rpc_status = backend.discord_rpc_status();
        }
        // Listening Room polling & host drift heartbeat are driven by the dedicated Room Worker thread!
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
            let meta = crate::backend::wave_engine::canonical_track_key(&t.artist, &t.title);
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
