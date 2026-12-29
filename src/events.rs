use crossbeam_channel::{Receiver, Sender};

use crate::backend::audio::VocalEnvelope;
use crate::backend::db::{ListeningStatsOverview, SyncImportSummary};
use crate::backend::importer::ExternalImportResult;
use crate::backend::models::{PlaylistItem, TrackItem};
use crate::backend::providers::{
    AlbumDetails, ArtistProfile, TrackLyrics, YandexSearchResult,
};
use crate::backend::rooms::RoomSnapshot;
use crate::backend::sync::{CloudPlaybackState, DiscoveredSyncDevice, LanSyncHostInfo};
use crate::backend::updater::AppUpdateInfo;

#[derive(Debug, Clone)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub enum BackendEvent {
    // OS / Hardware / System events
    MediaControl(String),
    MediaSeek(u64),
    TrayShow,
    TrayToggleMenu { x: f32, y: f32 },
    TrayQuit,

    // Auth & Sync & Updater
    YandexAuthStatus {
        is_authorized: bool,
        account_name: Option<String>,
        is_migrated: bool,
    },
    YandexAuthError(String),
    YandexMigrationDone {
        liked_count: usize,
        playlists_created: usize,
        playlist_tracks_added: usize,
    },
    LanSyncStatus {
        state: String,
        peer: String,
    },
    LanHostStarted(LanSyncHostInfo),
    LanDevicesDiscovered(Vec<DiscoveredSyncDevice>),
    SyncImported(SyncImportSummary),
    CloudPlaybackPulled(Option<CloudPlaybackState>),
    AppUpdateChecked(AppUpdateInfo),
    AppUpdateProgress {
        stage: String,
        percent: u8,
        downloaded_bytes: u64,
        total_bytes: u64,
    },

    // Core data loading
    InitialDataLoaded {
        tracks: Vec<TrackItem>,
        favorite_online: Vec<TrackItem>,
        playlists: Vec<PlaylistItem>,
        recent: Vec<TrackItem>,
        top: Vec<TrackItem>,
        eq_gains: Vec<f32>,
        crossfade_ms: u64,
        cache_size_mb: f64,
        cache_limit_mb: u64,
        loudness_norm: bool,
        hide_ai_tracks: bool,
    },
    FolderScanned(Vec<TrackItem>),
    PlaylistTracksLoaded {
        playlist_id: String,
        tracks: Vec<TrackItem>,
    },
    SearchResults {
        generation: u64,
        result: YandexSearchResult,
    },
    WaveTracksLoaded {
        generation: u64,
        append: bool,
        result: Result<Vec<TrackItem>, String>,
    },
    ArtistProfileLoaded {
        generation: u64,
        profile: Result<ArtistProfile, String>,
    },
    AlbumDetailsLoaded {
        generation: u64,
        details: Result<AlbumDetails, String>,
    },
    LyricsLoaded {
        track_id: String,
        lyrics: TrackLyrics,
    },
    VocalEnvelopeLoaded {
        audio_url: String,
        envelope: VocalEnvelope,
    },
    StatsLoaded(ListeningStatsOverview),
    ExternalImportDone(Result<ExternalImportResult, String>),
    CacheSizeUpdated(f64),
    PlaybackStarted {
        track_id: String,
        ok: Result<(), String>,
    },

    // Collaborative Rooms
    RoomSnapshotUpdated(Result<RoomSnapshot, String>),
    RoomClosed,

    // Curated & Playlist Share
    RemoteCuratedLoaded(String),
    PlaylistShareCreated(Result<String, String>),
    DeepLinkReceived(String),

    // Generic UI notification
    Toast {
        kind: ToastKind,
        message: String,
    },
}

#[derive(Clone)]
pub struct EventBus {
    tx: Sender<BackendEvent>,
    repaint: std::sync::Arc<std::sync::Mutex<Option<egui::Context>>>,
}

impl EventBus {
    pub fn new() -> (Self, Receiver<BackendEvent>) {
        let (tx, rx) = crossbeam_channel::unbounded();
        let bus = Self {
            tx,
            repaint: std::sync::Arc::new(std::sync::Mutex::new(None)),
        };
        (bus, rx)
    }

    pub fn attach_egui(&self, ctx: egui::Context) {
        if let Ok(mut guard) = self.repaint.lock() {
            *guard = Some(ctx);
        }
    }

    pub fn send(&self, event: BackendEvent) {
        let is_tray_show = matches!(event, BackendEvent::TrayShow);
        let _ = self.tx.send(event);
        if let Ok(guard) = self.repaint.lock() {
            if let Some(ctx) = guard.as_ref() {
                if is_tray_show {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                ctx.request_repaint();
            }
        }
    }
}
