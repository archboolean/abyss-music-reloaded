pub mod curated;
pub mod lyrics;

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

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

const WAVE_HISTORY_CAP: usize = 2500;
const WAVE_REPEAT_COOLDOWN: usize = 60;
const WAVE_PLAYED_QUEUE_KEEP: usize = 30;

fn default_wave_source() -> String {
    "all".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

impl WaveSettings {
    pub fn normalized(&self) -> Self {
        let src = match self.source.trim().to_lowercase().as_str() {
            "yandex" => "yandex",
            "spotify" => "spotify",
            "soundcloud" => "soundcloud",
            _ => "all",
        };
        let clean_opt = |opt: &Option<String>| -> Option<String> {
            opt.as_ref()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let language = clean_opt(&self.language).filter(|l| l != "Любой");
        Self {
            mood: clean_opt(&self.mood),
            activity: clean_opt(&self.activity),
            character: clean_opt(&self.character),
            genre: clean_opt(&self.genre),
            language,
            source: src.to_string(),
        }
    }
}

fn push_bounded_history(deque: &mut VecDeque<String>, raw: &str, cap: usize) {
    let val = raw.trim();
    if val.is_empty() {
        return;
    }
    if let Some(pos) = deque.iter().position(|x| x == val) {
        deque.remove(pos);
    }
    deque.push_back(val.to_string());
    while deque.len() > cap {
        deque.pop_front();
    }
}

fn stripped_ym_id(track_id: &str) -> &str {
    track_id
        .trim()
        .trim_start_matches("ym-")
        .trim_start_matches("ym://")
}

pub fn extract_primary_artist_display(artist_raw: &str) -> String {
    let trimmed = artist_raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.eq_ignore_ascii_case("tyler, the creator") {
        return trimmed.to_string();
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
    normalized
        .split(',')
        .next()
        .unwrap_or(trimmed)
        .trim()
        .to_string()
}

fn primary_artist_norm_key(artist_raw: &str) -> String {
    let primary = extract_primary_artist_display(artist_raw);
    crate::backend::providers::normalize_artist_key(if primary.is_empty() {
        artist_raw
    } else {
        &primary
    })
}

fn spread_consecutive_artists(tracks: Vec<TrackItem>, prev_artist: Option<&str>) -> Vec<TrackItem> {
    if tracks.len() <= 1 {
        return tracks;
    }
    let mut pool = VecDeque::from(tracks);
    let mut out = Vec::with_capacity(pool.len());
    let mut last_artist = prev_artist.map(primary_artist_norm_key).unwrap_or_default();

    while let Some(first) = pool.pop_front() {
        let first_artist = primary_artist_norm_key(&first.artist);
        if !last_artist.is_empty() && !first_artist.is_empty() && first_artist == last_artist {
            if let Some(pos) = pool.iter().position(|t| {
                let k = primary_artist_norm_key(&t.artist);
                k.is_empty() || k != last_artist
            }) {
                if let Some(alt) = pool.remove(pos) {
                    last_artist = primary_artist_norm_key(&alt.artist);
                    out.push(alt);
                    pool.push_front(first);
                    continue;
                }
            }
        }
        last_artist = first_artist;
        out.push(first);
    }
    out
}

fn dedup_preserve_order(items: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let clean = item.trim();
        if !clean.is_empty() && seen.insert(clean.to_lowercase()) {
            out.push(clean.to_string());
        }
    }
    out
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
    pub liked_artists: Vec<String>,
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
    pub stream_loaded_for_current: bool,
    pub repeat_mode: RepeatMode,
    pub shuffle_enabled: bool,
    pub is_wave_active: bool,
    pub wave_settings: WaveSettings,
    pub wave_modal_draft: WaveSettings,
    pub wave_loading: bool,
    pub wave_refill_in_flight: bool,
    pub wave_generation: u64,
    pub pending_wave_advance: bool,
    pub pending_wave_crossfade: bool,
    pub wave_empty_retry_done: bool,
    pub last_refill_had_anchor: bool,
    pub active_artist_wave: Option<(Option<String>, String)>,
    pub pending_artist_wave: Option<(Option<String>, String)>,
    pub disliked_wave_ids: HashSet<String>,
    pub disliked_wave_meta: HashSet<String>,
    pub played_wave_ids: VecDeque<String>,
    pub played_wave_meta: VecDeque<String>,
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
        let wave_settings = backend
            .get_setting("wave_settings")
            .and_then(|raw| serde_json::from_str::<WaveSettings>(&raw).ok())
            .map(|ws| ws.normalized())
            .unwrap_or_default();
        let wave_modal_draft = wave_settings.clone();
        let liked_artists = backend
            .get_setting("liked_artists")
            .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
            .map(|v| dedup_preserve_order(&v))
            .unwrap_or_default();

        let mut disliked_wave_ids = HashSet::new();
        let mut disliked_wave_meta = HashSet::new();
        let mut played_wave_ids = VecDeque::new();
        let mut played_wave_meta = VecDeque::new();
        if let Ok(conn) = backend.db.lock() {
            let (d_ids, d_meta) = crate::backend::db::load_disliked_tracks(&conn);
            disliked_wave_ids = d_ids;
            disliked_wave_meta = d_meta;
            if let Ok(mut stmt) = conn.prepare(
                "SELECT track_id, meta_key FROM wave_seen_history ORDER BY seen_at DESC LIMIT 2500",
            ) {
                if let Ok(rows) = stmt.query_map([], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                }) {
                    let mut pairs: Vec<(String, String)> = rows.flatten().collect();
                    pairs.reverse();
                    for (tid, mk) in pairs {
                        push_bounded_history(&mut played_wave_ids, &tid, WAVE_HISTORY_CAP);
                        push_bounded_history(&mut played_wave_meta, &mk, WAVE_HISTORY_CAP);
                    }
                }
            }
        }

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
            liked_artists,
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
            stream_loaded_for_current: false,
            repeat_mode: RepeatMode::Off,
            shuffle_enabled: false,
            is_wave_active: false,
            wave_settings,
            wave_modal_draft,
            wave_loading: false,
            wave_refill_in_flight: false,
            wave_generation: 0,
            pending_wave_advance: false,
            pending_wave_crossfade: false,
            wave_empty_retry_done: false,
            last_refill_had_anchor: false,
            active_artist_wave: None,
            pending_artist_wave: None,
            disliked_wave_ids,
            disliked_wave_meta,
            played_wave_ids,
            played_wave_meta,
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
        if overlay.is_wave() {
            self.wave_modal_draft = self.wave_settings.clone();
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

    pub fn save_wave_settings(&self, backend: &Backend) {
        if let Ok(json) = serde_json::to_string(&self.wave_settings.normalized()) {
            backend.set_setting("wave_settings", &json);
        }
    }

    pub fn save_liked_artists(&self, backend: &Backend) {
        if let Ok(json) = serde_json::to_string(&self.liked_artists) {
            backend.set_setting("liked_artists", &json);
        }
    }

    pub fn is_artist_liked(&self, artist_name: &str) -> bool {
        let key = primary_artist_norm_key(artist_name);
        if key.is_empty() {
            return false;
        }
        self.liked_artists
            .iter()
            .any(|a| primary_artist_norm_key(a) == key)
    }

    pub fn toggle_liked_artist(&mut self, artist_name: &str, backend: &Backend) {
        let clean = artist_name.trim();
        let key = primary_artist_norm_key(clean);
        if clean.is_empty() || key.is_empty() {
            return;
        }
        let existed = self.is_artist_liked(clean);
        if existed {
            self.liked_artists
                .retain(|a| primary_artist_norm_key(a) != key);
        } else {
            self.liked_artists.push(clean.to_string());
        }
        self.save_liked_artists(backend);
        self.push_toast(
            ToastKind::Info,
            if existed {
                format!("Исполнитель удалён из любимых: {}", clean)
            } else {
                format!("Исполнитель добавлен в любимые: {}", clean)
            },
        );
    }

    /// Cancels any active or in-flight wave mode when switching to normal library/playlist/album playback.
    pub fn deactivate_wave(&mut self) {
        self.wave_generation = self.wave_generation.wrapping_add(1);
        self.is_wave_active = false;
        self.wave_loading = false;
        self.wave_refill_in_flight = false;
        self.pending_wave_advance = false;
        self.pending_wave_crossfade = false;
        self.wave_empty_retry_done = false;
        self.last_refill_had_anchor = false;
        self.active_artist_wave = None;
        self.pending_artist_wave = None;
    }

    pub fn reset_local_wave_and_library_state(
        &mut self,
        clear_library: bool,
        reset_prefs: bool,
        backend: &Backend,
    ) {
        if clear_library {
            self.deactivate_wave();
            backend.stop();
            self.playback.is_playing = false;
            self.stream_loaded_for_current = false;
            self.is_loading_stream = false;
            self.current_track = None;
            self.queue.clear();
            self.queue_index = 0;
            self.disliked_wave_ids.clear();
            self.disliked_wave_meta.clear();
            self.played_wave_ids.clear();
            self.played_wave_meta.clear();
            self.liked_artists.clear();
            self.save_liked_artists(backend);
        }
        if reset_prefs {
            self.wave_settings = WaveSettings::default();
            self.wave_modal_draft = self.wave_settings.clone();
            self.save_wave_settings(backend);
        }
    }

    pub fn sync_queue_index_to_current(&mut self) {
        if let Some(ref cur) = self.current_track {
            let matches_at_idx = self
                .queue
                .get(self.queue_index)
                .map(|t| t.id == cur.id)
                .unwrap_or(false);
            if !matches_at_idx {
                if let Some(pos) = self.queue.iter().position(|t| t.id == cur.id) {
                    self.queue_index = pos;
                } else if !self.queue.is_empty() && self.queue_index >= self.queue.len() {
                    self.queue_index = self.queue.len() - 1;
                }
            }
        }
    }

    pub fn next_wave_track(&self) -> Option<&TrackItem> {
        let cur = self.current_track.as_ref()?;
        if self
            .queue
            .get(self.queue_index)
            .map(|t| t.id == cur.id)
            .unwrap_or(false)
        {
            return self.queue.get(self.queue_index + 1);
        }
        if let Some(pos) = self.queue.iter().position(|t| t.id == cur.id) {
            self.queue.get(pos + 1)
        } else {
            self.queue.get(self.queue_index)
        }
    }

    fn is_wave_track_disliked(&self, track: &TrackItem, meta_key: &str) -> bool {
        if self.disliked_wave_ids.contains(&track.id) {
            return true;
        }
        let stripped = stripped_ym_id(&track.id);
        if !stripped.is_empty() && self.disliked_wave_ids.contains(stripped) {
            return true;
        }
        !meta_key.is_empty() && self.disliked_wave_meta.contains(meta_key)
    }

    fn filter_and_spread_wave_batch(
        &self,
        raw_batch: Vec<TrackItem>,
        is_append: bool,
    ) -> Vec<TrackItem> {
        if raw_batch.is_empty() {
            return Vec::new();
        }

        let existing_queue_ids: HashSet<&str> = if is_append {
            self.queue.iter().map(|t| t.id.as_str()).collect()
        } else {
            HashSet::new()
        };
        let existing_queue_metas: HashSet<String> = if is_append {
            self.queue
                .iter()
                .map(|t| crate::backend::providers::canonical_wave_meta_key(&t.artist, &t.title))
                .filter(|mk| !mk.is_empty())
                .collect()
        } else {
            HashSet::new()
        };

        // 1. Always strip disliked tracks, tracks already in wave queue, and intra-batch duplicates
        let mut batch_ids: HashSet<String> = HashSet::new();
        let mut batch_metas: HashSet<String> = HashSet::new();
        let mut candidates: Vec<(TrackItem, String)> = Vec::with_capacity(raw_batch.len());

        for t in raw_batch {
            let tid = t.id.trim();
            if tid.is_empty() {
                continue;
            }
            if self.hide_ai_tracks && crate::backend::importer::is_ai_track_item(&t) {
                continue;
            }
            let mk = crate::backend::providers::canonical_wave_meta_key(&t.artist, &t.title);
            if self.is_wave_track_disliked(&t, &mk) {
                continue;
            }
            if is_append {
                if existing_queue_ids.contains(tid)
                    || (!mk.is_empty() && existing_queue_metas.contains(&mk))
                {
                    continue;
                }
            }
            if !batch_ids.insert(t.id.clone()) {
                continue;
            }
            if !mk.is_empty() && !batch_metas.insert(mk.clone()) {
                continue;
            }
            candidates.push((t, mk));
        }

        if candidates.is_empty() {
            return Vec::new();
        }

        let all_played_ids: HashSet<&str> =
            self.played_wave_ids.iter().map(|s| s.as_str()).collect();
        let all_played_metas: HashSet<&str> =
            self.played_wave_meta.iter().map(|s| s.as_str()).collect();

        let is_seen = |t: &TrackItem, mk: &str| -> bool {
            let stripped = stripped_ym_id(&t.id);
            all_played_ids.contains(t.id.as_str())
                || (!stripped.is_empty() && all_played_ids.contains(stripped))
                || (!mk.is_empty() && all_played_metas.contains(mk))
        };

        // Tier 1: Strictly unseen tracks
        let strict_unseen: Vec<TrackItem> = candidates
            .iter()
            .filter(|(t, mk)| !is_seen(t, mk))
            .map(|(t, _)| t.clone())
            .collect();

        let cur_id = self.current_track.as_ref().map(|t| t.id.as_str());
        let cur_mk = self
            .current_track
            .as_ref()
            .map(|t| crate::backend::providers::canonical_wave_meta_key(&t.artist, &t.title))
            .unwrap_or_default();

        let is_current = |t: &TrackItem, mk: &str| -> bool {
            Some(t.id.as_str()) == cur_id || (!cur_mk.is_empty() && mk == cur_mk)
        };

        let selected: Vec<TrackItem> = if !strict_unseen.is_empty() {
            strict_unseen
        } else {
            // Tier 2: Allow repeats ONLY if NOT played within the last 60 tracks (WAVE_REPEAT_COOLDOWN)
            let recent_ids: HashSet<&str> = self
                .played_wave_ids
                .iter()
                .rev()
                .take(WAVE_REPEAT_COOLDOWN)
                .map(|s| s.as_str())
                .collect();
            let recent_metas: HashSet<&str> = self
                .played_wave_meta
                .iter()
                .rev()
                .take(WAVE_REPEAT_COOLDOWN)
                .map(|s| s.as_str())
                .collect();

            let in_cooldown = |t: &TrackItem, mk: &str| -> bool {
                let stripped = stripped_ym_id(&t.id);
                recent_ids.contains(t.id.as_str())
                    || (!stripped.is_empty() && recent_ids.contains(stripped))
                    || (!mk.is_empty() && recent_metas.contains(mk))
            };

            let cooldown_usable: Vec<TrackItem> = candidates
                .iter()
                .filter(|(t, mk)| !is_current(t, mk) && !in_cooldown(t, mk))
                .map(|(t, _)| t.clone())
                .collect();

            if !cooldown_usable.is_empty() {
                cooldown_usable
            } else {
                // Tier 3: Non-disliked != current track so the wave doesn't stall
                let fallback: Vec<TrackItem> = candidates
                    .iter()
                    .filter(|(t, mk)| !is_current(t, mk))
                    .map(|(t, _)| t.clone())
                    .collect();
                if !fallback.is_empty() || is_append {
                    fallback
                } else {
                    candidates.into_iter().map(|(t, _)| t).collect()
                }
            }
        };

        let prev_artist = if is_append {
            self.queue
                .last()
                .or(self.current_track.as_ref())
                .map(|t| t.artist.as_str())
        } else if self.is_wave_active {
            self.current_track.as_ref().map(|t| t.artist.as_str())
        } else {
            None
        };

        spread_consecutive_artists(selected, prev_artist)
    }

    pub fn maybe_refill_wave(&mut self, backend: &Backend) {
        if !self.is_wave_active || self.wave_loading || self.wave_refill_in_flight {
            return;
        }
        self.sync_queue_index_to_current();
        let remaining_after = if self.queue.is_empty() {
            0
        } else {
            self.queue.len().saturating_sub(1).saturating_sub(self.queue_index)
        };
        if remaining_after <= 3 {
            self.request_wave_refill(false, backend);
        }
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
        } else if self
            .queue
            .get(self.queue_index)
            .map(|t| t.id == track.id)
            .unwrap_or(false)
        {
            // Keep caller-selected queue_index intact
        } else if let Some(pos) = self.queue.iter().position(|t| t.id == track.id) {
            self.queue_index = pos;
        } else {
            self.queue.push(track.clone());
            self.queue_index = self.queue.len().saturating_sub(1);
        }

        self.current_track = Some(track.clone());
        self.is_loading_stream = true;
        self.stream_loaded_for_current = true;
        self.pending_wave_advance = false;
        self.last_finished_handled = false;
        self.accumulated_listen_sec = 0;

        if self.is_wave_active {
            push_bounded_history(&mut self.played_wave_ids, &track.id, WAVE_HISTORY_CAP);
            let mk = crate::backend::providers::canonical_wave_meta_key(&track.artist, &track.title);
            if !mk.is_empty() {
                push_bounded_history(&mut self.played_wave_meta, &mk, WAVE_HISTORY_CAP);
            }
        }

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

        // Proactive My Wave refill whenever <= 3 tracks remain after current track
        if self.is_wave_active {
            self.maybe_refill_wave(backend);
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
        if !self.stream_loaded_for_current
            || (!self.playback.is_playing && self.playback.position_ms == 0 && self.playback.is_finished)
        {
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
        if self.repeat_mode == RepeatMode::One && allow_crossfade {
            if let Some(cur) = self.current_track.clone() {
                self.play_track_in_queue(cur, None, false, backend);
                return;
            }
        }

        if self.is_wave_active {
            self.sync_queue_index_to_current();
            if !self.queue.is_empty() && self.queue_index + 1 < self.queue.len() {
                let next_idx = self.queue_index + 1;
                if let Some(next_track) = self.queue.get(next_idx).cloned() {
                    self.queue_index = next_idx;
                    self.play_track_in_queue(next_track, None, allow_crossfade, backend);
                }
            } else {
                // Reached end of wave buffer: mark pending_wave_advance so WaveTracksLoaded starts playback immediately!
                self.pending_wave_advance = true;
                self.pending_wave_crossfade = allow_crossfade;
                self.is_loading_stream = true;
                self.request_wave_refill(false, backend);
            }
            return;
        }

        if self.queue.is_empty() {
            return;
        }
        self.sync_queue_index_to_current();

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
        } else {
            return;
        };

        if let Some(next_track) = self.queue.get(next_idx).cloned() {
            self.queue_index = next_idx;
            self.play_track_in_queue(next_track, None, allow_crossfade, backend);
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
        self.sync_queue_index_to_current();
        let prev_idx = if self.queue_index > 0 {
            self.queue_index - 1
        } else if !self.is_wave_active && self.repeat_mode == RepeatMode::All {
            self.queue.len() - 1
        } else {
            0
        };
        if let Some(prev_track) = self.queue.get(prev_idx).cloned() {
            self.queue_index = prev_idx;
            self.play_track_in_queue(prev_track, None, false, backend);
        }
    }

    fn request_wave_refill(&mut self, force_no_anchor: bool, backend: &Backend) {
        if !self.is_wave_active || self.wave_loading || self.wave_refill_in_flight {
            return;
        }
        let gen = self.wave_generation;
        let q_id = if force_no_anchor {
            None
        } else {
            self.queue
                .last()
                .or(self.current_track.as_ref())
                .map(|t| t.id.trim().to_string())
                .filter(|s| !s.is_empty())
        };

        if let Some((ref artist_id, ref artist_name)) = self.active_artist_wave {
            self.wave_refill_in_flight = true;
            self.last_refill_had_anchor = q_id.is_some();
            backend.load_artist_wave_async(
                artist_id.clone(),
                artist_name.clone(),
                q_id,
                gen,
            );
            return;
        }

        if self.wave_settings.source == "yandex" && !self.yandex_authorized {
            self.pending_wave_advance = false;
            self.is_loading_stream = false;
            return;
        }

        self.wave_refill_in_flight = true;
        self.last_refill_had_anchor = q_id.is_some();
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
            true,
            gen,
        );
    }

    pub fn start_wave(&mut self, append: bool, backend: &Backend) {
        if append {
            self.request_wave_refill(false, backend);
            return;
        }

        if self.wave_settings.source == "yandex" && !self.yandex_authorized {
            self.settings_tab = SettingsTab::Account;
            self.open_overlay(ActiveOverlay::Settings);
            self.push_toast(
                ToastKind::Info,
                "Войдите через Яндекс ID, чтобы запустить волну Яндекс Музыки",
            );
            return;
        }

        // Fresh start: bump wave_generation to cancel stale fetches, but DO NOT wipe queue or stop existing playback
        // until fresh WaveTracksLoaded actually arrives!
        self.wave_generation = self.wave_generation.wrapping_add(1);
        let gen = self.wave_generation;
        self.wave_loading = true;
        self.wave_refill_in_flight = false;
        self.pending_wave_advance = false;
        self.wave_empty_retry_done = false;
        self.last_refill_had_anchor = false;
        self.pending_artist_wave = None;
        self.consecutive_play_errors = 0;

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
            None,
            false,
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
        let clean_id = artist_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        self.wave_generation = self.wave_generation.wrapping_add(1);
        let gen = self.wave_generation;
        self.wave_loading = true;
        self.wave_refill_in_flight = false;
        self.pending_wave_advance = false;
        self.wave_empty_retry_done = false;
        self.last_refill_had_anchor = false;
        self.pending_artist_wave = Some((clean_id.clone(), clean_name.clone()));
        self.consecutive_play_errors = 0;

        backend.load_artist_wave_async(clean_id, clean_name, None, gen);
    }

    pub fn dislike_track(&mut self, track: TrackItem, backend: &Backend) {
        let disliked_mk =
            crate::backend::providers::canonical_wave_meta_key(&track.artist, &track.title);

        let tid = track.id.trim().to_string();
        if !tid.is_empty() {
            let stripped = stripped_ym_id(&tid).to_string();
            self.disliked_wave_ids.insert(tid);
            if !stripped.is_empty() {
                self.disliked_wave_ids.insert(stripped);
            }
        }
        if !disliked_mk.is_empty() {
            self.disliked_wave_meta.insert(disliked_mk.clone());
        }

        self.sync_queue_index_to_current();
        let is_cur = self
            .current_track
            .as_ref()
            .map(|c| {
                c.id == track.id
                    || (!disliked_mk.is_empty()
                        && crate::backend::providers::canonical_wave_meta_key(&c.artist, &c.title)
                            == disliked_mk)
            })
            .unwrap_or(false);

        let matches_disliked = |t: &TrackItem| -> bool {
            if t.id == track.id {
                return true;
            }
            if !disliked_mk.is_empty() {
                let mk = crate::backend::providers::canonical_wave_meta_key(&t.artist, &t.title);
                if mk == disliked_mk {
                    return true;
                }
            }
            false
        };

        let removed_before = self
            .queue
            .iter()
            .take(self.queue_index)
            .filter(|t| matches_disliked(t))
            .count();

        self.queue.retain(|t| !matches_disliked(t));
        self.queue_index = self.queue_index.saturating_sub(removed_before);

        backend.dislike_wave_track_async(track.clone());
        self.push_toast(
            ToastKind::Info,
            format!("Трек скрыт из рекомендаций: {}", track.title),
        );

        if is_cur {
            // Since the current track at queue_index was removed, self.queue.get(self.queue_index)
            // is the immediate NEXT buffered track (not the previous played track!).
            if let Some(next) = self.queue.get(self.queue_index).cloned() {
                self.play_track_in_queue(next, None, false, backend);
            } else if self.is_wave_active {
                self.queue_index = self.queue.len().saturating_sub(1);
                self.pending_wave_advance = true;
                self.pending_wave_crossfade = false;
                self.is_loading_stream = true;
                self.request_wave_refill(false, backend);
            } else if self.repeat_mode == RepeatMode::All && !self.queue.is_empty() {
                self.queue_index = 0;
                if let Some(first) = self.queue.first().cloned() {
                    self.play_track_in_queue(first, None, false, backend);
                }
            } else {
                self.queue_index = self.queue.len().saturating_sub(1);
                backend.stop();
                self.playback.is_playing = false;
                self.stream_loaded_for_current = false;
                self.is_loading_stream = false;
                self.current_track = None;
            }
        } else {
            self.sync_queue_index_to_current();
            if let Some(next_t) = self.queue.get(self.queue_index + 1) {
                backend.prefetch_track_async(next_t.audio_url.clone());
            }
            if self.is_wave_active {
                self.maybe_refill_wave(backend);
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
            wave_settings: serde_json::to_value(self.wave_settings.normalized()).ok(),
            online_favs: self.favorite_online.clone(),
            liked_artists: self.liked_artists.clone(),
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
                // `load_artist_wave_async` in backend sends `append: false`; resolve true mode from our state machine!
                let is_append = if self.wave_loading {
                    false
                } else if self.wave_refill_in_flight {
                    true
                } else {
                    append
                };

                if is_append {
                    self.wave_refill_in_flight = false;
                    self.sync_queue_index_to_current();
                    if self.queue_index > WAVE_PLAYED_QUEUE_KEEP {
                        let drop_n = self.queue_index - WAVE_PLAYED_QUEUE_KEEP;
                        self.queue.drain(0..drop_n);
                        self.queue_index -= drop_n;
                    }

                    let usable = match result {
                        Ok(raw) => self.filter_and_spread_wave_batch(raw, true),
                        Err(_) => Vec::new(),
                    };

                    if usable.is_empty() {
                        // Automatic single retry with anchor = None when an anchored refill returns empty!
                        if !self.wave_empty_retry_done && self.last_refill_had_anchor {
                            self.wave_empty_retry_done = true;
                            self.request_wave_refill(true, backend);
                            return;
                        }
                        self.wave_empty_retry_done = false;
                        if self.pending_wave_advance {
                            self.pending_wave_advance = false;
                            self.is_loading_stream = false;
                            self.push_toast(
                                ToastKind::Error,
                                "Не удалось загрузить следующий трек волны — попробуйте ещё раз",
                            );
                        }
                        return;
                    }

                    self.wave_empty_retry_done = false;
                    let prev_len = self.queue.len();
                    self.queue.extend(usable);

                    let qstate = QueueState {
                        track_ids: self.queue.iter().map(|t| t.id.clone()).collect(),
                        current_track_id: self.current_track.as_ref().map(|t| t.id.clone()),
                        position_sec: self.playback.position_sec,
                        queue_tracks: self.queue.iter().take(120).cloned().collect(),
                    };
                    backend.save_queue_state(&qstate);

                    let should_advance = self.pending_wave_advance
                        || (self.playback.is_finished
                            && self.stream_loaded_for_current
                            && !self.is_loading_stream
                            && self.queue_index + 1 < self.queue.len());

                    if should_advance {
                        let crossfade = self.pending_wave_crossfade;
                        self.pending_wave_advance = false;
                        let target_idx = if prev_len == 0 {
                            0
                        } else {
                            (self.queue_index + 1).min(self.queue.len() - 1)
                        };
                        if let Some(next_track) = self.queue.get(target_idx).cloned() {
                            self.queue_index = target_idx;
                            self.play_track_in_queue(next_track, None, crossfade, backend);
                        }
                    } else if prev_len == self.queue_index + 1 {
                        if let Some(next_t) = self.queue.get(self.queue_index + 1) {
                            backend.prefetch_track_async(next_t.audio_url.clone());
                        }
                    }
                } else {
                    self.wave_loading = false;
                    let staged_artist = self.pending_artist_wave.take();
                    let raw_tracks = match result {
                        Ok(t) => t,
                        Err(e) => {
                            self.push_toast(ToastKind::Warning, e);
                            return;
                        }
                    };
                    let usable = self.filter_and_spread_wave_batch(raw_tracks, false);
                    if usable.is_empty() {
                        self.push_toast(
                            ToastKind::Warning,
                            "Не удалось подобрать треки для Моей волны",
                        );
                        return;
                    }

                    self.is_wave_active = true;
                    self.active_artist_wave = staged_artist;
                    self.wave_empty_retry_done = false;
                    self.pending_wave_advance = false;
                    let first = usable[0].clone();
                    self.play_track_in_queue(first, Some(usable), false, backend);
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
                    self.stream_loaded_for_current = false;
                    self.pending_wave_advance = false;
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
                let prefs = &summary.frontend_prefs;
                if let Some(ref tid) = prefs.theme_id {
                    let clean = tid.trim();
                    if !clean.is_empty() {
                        self.theme_id = clean.to_string();
                        backend.set_setting("ui_theme_id", clean);
                    }
                }
                if let Some(nm) = prefs.is_night_mode {
                    self.is_night_mode = nm;
                    backend.set_setting("ui_night_mode", if nm { "1" } else { "0" });
                }
                if let Some(ref ws_val) = prefs.wave_settings {
                    if let Ok(ws) = serde_json::from_value::<WaveSettings>(ws_val.clone()) {
                        self.wave_settings = ws.normalized();
                        self.wave_modal_draft = self.wave_settings.clone();
                        self.save_wave_settings(backend);
                    }
                }

                // Replace (NOT union-merge!) liked_artists from cloud/sync snapshot so unliking syncs properly!
                let prefs_present = summary.source_device != "Supabase Cloud"
                    || prefs.theme_id.is_some()
                    || prefs.is_night_mode.is_some()
                    || prefs.wave_settings.is_some()
                    || !prefs.liked_artists.is_empty();
                if prefs_present {
                    self.liked_artists = dedup_preserve_order(&prefs.liked_artists);
                    self.save_liked_artists(backend);
                }

                if summary.replace_online_favs {
                    self.favorite_online = prefs.online_favs.clone();
                    self.favorite_ids.clear();
                    for t in &self.tracks {
                        if t.is_favorite {
                            self.favorite_ids.insert(t.id.clone());
                        }
                    }
                    for t in &self.favorite_online {
                        self.favorite_ids.insert(t.id.clone());
                    }
                } else if !prefs.online_favs.is_empty() {
                    let mut seen_ids: HashSet<String> =
                        self.favorite_online.iter().map(|t| t.id.clone()).collect();
                    for t in &prefs.online_favs {
                        self.favorite_ids.insert(t.id.clone());
                        if seen_ids.insert(t.id.clone()) {
                            let mut cloned = t.clone();
                            cloned.is_favorite = true;
                            self.favorite_online.push(cloned);
                        }
                    }
                }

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
                        // If guest and track changed on host, follow host playback
                        if !snap.is_host {
                            if let Some(ref host_track) = snap.current_track {
                                let cur_id = self.current_track.as_ref().map(|t| t.id.as_str());
                                if cur_id != Some(host_track.id.as_str()) {
                                    self.deactivate_wave();
                                    self.play_track_in_queue(host_track.clone(), None, false, backend);
                                }
                            }
                        }
                        self.room_snapshot = Some(snap);
                    }
                    Err(e) => self.push_toast(ToastKind::Error, e),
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
        if self.playback.is_finished
            && self.stream_loaded_for_current
            && !self.last_finished_handled
            && !self.is_loading_stream
            && !self.pending_wave_advance
        {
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

        // Poll listening room every 3 seconds when active
        if self.last_room_poll.elapsed() >= Duration::from_secs(3) {
            if let Some(ref snap) = self.room_snapshot {
                self.last_room_poll = Instant::now();
                backend.room_poll_async(
                    snap.code.clone(),
                    self.room_display_name.clone(),
                    snap.is_host,
                );
            }
        }
    }
}
