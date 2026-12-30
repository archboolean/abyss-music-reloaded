use std::time::Duration;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use crate::models::TrackItem;
use crate::providers;

const EDGE_API_URL: &str = "https://qahvmioaytmvuguxrrdk.supabase.co/functions/v1/abyss-cloud-api";
const SUPABASE_KEY: &str = "sb_publishable_QthZ0YbTQU-HLVaZUj6rNA_REY1sOsE";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomPermissions {
    pub allow_add_tracks: bool,
    pub allow_reorder_delete: bool,
    pub allow_playback_control: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomQueueEntry {
    pub id: String,
    pub track: TrackItem,
    pub added_by: String,
    pub added_by_uid: String,
    pub added_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomMemberInfo {
    pub member_uid: String,
    pub display_name: String,
    pub is_host: bool,
    pub last_seen_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomChatMessage {
    pub id: i64,
    pub sender_uid: String,
    pub sender_name: String,
    pub text: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomSnapshot {
    pub code: String,
    pub name: String,
    pub host_uid: String,
    pub host_name: String,
    pub my_uid: String,
    pub is_host: bool,
    pub is_active: bool,
    pub permissions: RoomPermissions,
    pub current_track: Option<TrackItem>,
    pub queue: Vec<RoomQueueEntry>,
    pub position_sec: f64,
    pub is_playing: bool,
    pub updated_at: String,
    pub members: Vec<RoomMemberInfo>,
    pub messages: Vec<RoomChatMessage>,
}

fn edge_room_post(body: &Value) -> Result<Value, String> {
    let resp = providers::shared_http_client()
        .post(EDGE_API_URL)
        .header("apikey", SUPABASE_KEY)
        .header("Content-Type", "application/json")
        .timeout(Duration::from_secs(14))
        .json(body)
        .send()
        .map_err(|e| format!("Ошибка сети (комнаты): {}", e))?;

    let status = resp.status();
    let text = resp.text().map_err(|e| e.to_string())?;
    if !status.is_success() {
        let val: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&text);
        return Err(msg.to_string());
    }
    serde_json::from_str(&text)
        .map_err(|e| format!("Некорректный JSON от сервера комнат: {}", e))
}

fn sanitize_pos_sec(position_sec: f64) -> f64 {
    if !position_sec.is_finite() || position_sec <= 0.0 {
        0.0
    } else {
        (position_sec.min(86_400.0) * 100.0).round() / 100.0
    }
}

fn validate_code(raw: &str) -> Result<String, String> {
    let clean = sanitize_code(raw);
    if clean.len() < 4 {
        return Err("Введите корректный код комнаты".to_string());
    }
    Ok(clean)
}

fn sanitize_code(raw: &str) -> String {
    raw.trim()
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(12)
        .collect()
}

fn extract_snapshot(val: Value) -> Result<RoomSnapshot, String> {
    let snap_val = val
        .get("snapshot")
        .filter(|v| !v.is_null())
        .ok_or_else(|| "Комната не найдена".to_string())?;
    serde_json::from_value(snap_val.clone())
        .map_err(|e| format!("Ошибка разбора комнаты: {}", e))
}

#[allow(clippy::too_many_arguments)]
pub fn create_room(
    name: &str,
    host_uid: &str,
    host_name: &str,
    permissions: RoomPermissions,
    current_track: Option<TrackItem>,
    position_sec: f64,
    is_playing: bool,
) -> Result<RoomSnapshot, String> {
    let body = json!({
        "action": "room_create",
        "memberUid": host_uid,
        "name": name.trim(),
        "hostName": host_name.trim(),
        "permissions": permissions,
        "currentTrack": current_track,
        "positionSec": sanitize_pos_sec(position_sec),
        "isPlaying": is_playing,
    });
    let resp = edge_room_post(&body)?;
    extract_snapshot(resp)
}

pub fn join_room(code: &str, my_uid: &str, display_name: &str) -> Result<RoomSnapshot, String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_join",
        "memberUid": my_uid,
        "code": clean_code,
        "displayName": display_name.trim(),
    });
    let resp = edge_room_post(&body)?;
    extract_snapshot(resp)
}

pub fn poll_room(
    code: &str,
    my_uid: &str,
    display_name: &str,
    _is_host: bool,
) -> Result<RoomSnapshot, String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_poll",
        "memberUid": my_uid,
        "code": clean_code,
        "displayName": display_name.trim(),
    });
    let resp = edge_room_post(&body)?;
    extract_snapshot(resp)
}

pub fn update_room_permissions(
    code: &str,
    host_uid: &str,
    permissions: RoomPermissions,
) -> Result<(), String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_update_permissions",
        "memberUid": host_uid,
        "code": clean_code,
        "permissions": permissions,
    });
    let _ = edge_room_post(&body)?;
    Ok(())
}

pub fn sync_room_playback(
    code: &str,
    my_uid: &str,
    current_track: Option<TrackItem>,
    position_sec: f64,
    is_playing: bool,
) -> Result<(), String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_sync_playback",
        "memberUid": my_uid,
        "code": clean_code,
        "currentTrack": current_track,
        "positionSec": sanitize_pos_sec(position_sec),
        "isPlaying": is_playing,
    });
    let _ = edge_room_post(&body)?;
    Ok(())
}

pub fn update_room_queue(
    code: &str,
    my_uid: &str,
    queue: &[RoomQueueEntry],
) -> Result<(), String> {
    let clean_code = validate_code(code)?;
    let capped: Vec<&RoomQueueEntry> = queue.iter().take(120).collect();
    let body = json!({
        "action": "room_update_queue",
        "memberUid": my_uid,
        "code": clean_code,
        "queue": capped,
    });
    let _ = edge_room_post(&body)?;
    Ok(())
}

pub fn send_room_message(
    code: &str,
    sender_uid: &str,
    sender_name: &str,
    text: &str,
) -> Result<(), String> {
    let clean_code = validate_code(code)?;
    if text.trim().is_empty() {
        return Ok(());
    }
    let body = json!({
        "action": "room_send_message",
        "memberUid": sender_uid,
        "code": clean_code,
        "senderName": sender_name.trim(),
        "text": text.trim(),
    });
    let _ = edge_room_post(&body)?;
    Ok(())
}

pub fn leave_or_close_room(code: &str, my_uid: &str, _is_host: bool) -> Result<(), String> {
    let clean_code = validate_code(code)?;
    if clean_code.is_empty() {
        return Ok(());
    }
    let body = json!({
        "action": "room_leave_or_close",
        "memberUid": my_uid,
        "code": clean_code,
    });
    let _ = edge_room_post(&body)?;
    Ok(())
}
