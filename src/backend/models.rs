use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackItem {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_seconds: u64,
    pub source_type: String,
    pub audio_url: String,
    pub cover_url: Option<String>,
    pub is_favorite: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorited_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin_source: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_explicit: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistItem {
    pub id: String,
    pub name: String,
    pub cover_url: Option<String>,
    pub track_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackStatus {
    pub is_playing: bool,
    pub position_sec: u64,
    pub position_ms: u64,
    pub volume: f32,
    pub is_muted: bool,
    pub is_finished: bool,
    pub audio_level: f32,
    #[serde(default)]
    pub has_loaded_source: bool,
}

impl Default for PlaybackStatus {
    fn default() -> Self {
        Self {
            is_playing: false,
            position_sec: 0,
            position_ms: 0,
            volume: 0.75,
            is_muted: false,
            is_finished: false,
            audio_level: 0.0,
            has_loaded_source: false,
        }
    }
}
