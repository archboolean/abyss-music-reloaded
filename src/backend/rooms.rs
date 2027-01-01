use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::models::TrackItem;

const EDGE_API_URL: &str = "https://qahvmioaytmvuguxrrdk.supabase.co/functions/v1/abyss-cloud-api";
const SUPABASE_KEY: &str = "sb_publishable_QthZ0YbTQU-HLVaZUj6rNA_REY1sOsE";

static ROOM_HTTP_CLIENT: OnceLock<RwLock<reqwest::blocking::Client>> = OnceLock::new();

fn build_room_http_client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(6))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(4)
        .tcp_nodelay(true)
        .user_agent("AbyssMusic/2.2")
        .build()
        .unwrap_or_else(|_| reqwest::blocking::Client::new())
}

fn room_http_client() -> reqwest::blocking::Client {
    let lock = ROOM_HTTP_CLIENT.get_or_init(|| RwLock::new(build_room_http_client()));
    lock.read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn rebuild_room_http_client() {
    let lock = ROOM_HTTP_CLIENT.get_or_init(|| RwLock::new(build_room_http_client()));
    if let Ok(mut guard) = lock.write() {
        *guard = build_room_http_client();
    }
}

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
    #[serde(default)]
    pub playback_updated_at: String,
    #[serde(default)]
    pub playback_updated_by: String,
    #[serde(default)]
    pub playback_version: i64,
    #[serde(default)]
    pub room_version: i64,
    #[serde(default)]
    pub last_message_id: i64,
    #[serde(default)]
    pub server_now_ms: i64,
    pub members: Vec<RoomMemberInfo>,
    pub messages: Vec<RoomChatMessage>,
}

#[derive(Debug, Clone)]
pub struct RoomSyncReply {
    pub snapshot: RoomSnapshot,
    pub server_now_ms: i64,
    pub rtt_ms: u32,
    pub messages_delta: bool,
}

#[derive(Debug, Clone)]
pub enum RoomPollReply {
    Unchanged {
        is_active: bool,
        room_version: i64,
        playback_version: i64,
        last_message_id: i64,
        members: Vec<RoomMemberInfo>,
        server_now_ms: i64,
        rtt_ms: u32,
    },
    Full(RoomSyncReply),
}

pub fn local_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Parses an ISO-8601 / RFC3339 UTC timestamp (e.g. `2027-01-01T10:15:30.123456+00:00` or `...Z`)
/// into Unix epoch milliseconds.
pub fn parse_rfc3339_ms(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 19 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes[4] != b'-' || bytes[7] != b'-' || (bytes[10] != b'T' && bytes[10] != b' ') {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let min: i64 = s.get(14..16)?.parse().ok()?;
    let sec: i64 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || min > 59
        || sec > 60
    {
        return None;
    }

    let mut rest = &s[19..];
    let mut frac_ms: i64 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let digits_len = after_dot
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();
        let digits = &after_dot[..digits_len];
        if !digits.is_empty() {
            let mut val: i64 = 0;
            for i in 0..3 {
                let d = digits
                    .as_bytes()
                    .get(i)
                    .map(|b| (b - b'0') as i64)
                    .unwrap_or(0);
                val = val * 10 + d;
            }
            frac_ms = val;
        }
        rest = &after_dot[digits_len..];
    }

    let tz_offset_sec: i64 = if rest.is_empty() || rest == "Z" || rest == "z" {
        0
    } else if rest.len() >= 6 && (rest.starts_with('+') || rest.starts_with('-')) {
        let sign = if rest.starts_with('-') { -1 } else { 1 };
        let th: i64 = rest.get(1..3)?.parse().ok()?;
        let tm: i64 = rest.get(4..6)?.parse().ok()?;
        sign * (th * 3600 + tm * 60)
    } else {
        0
    };

    // Howard Hinnant civil-from-days inverse algorithm (exact for all Gregorian dates)
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    let total_sec = days * 86_400 + hour * 3600 + min * 60 + sec - tz_offset_sec;
    Some(total_sec * 1000 + frac_ms)
}

/// Computes the live target playback position in milliseconds for a room snapshot,
/// extrapolating elapsed time since `playback_updated_at` using the EMA-smoothed
/// `clock_offset_ms = server_now_ms - local_now_ms`.
pub fn compute_room_target_pos_ms(
    snap: &RoomSnapshot,
    clock_offset_ms: f64,
    now_local_ms: i64,
) -> u64 {
    let base_ms = (snap.position_sec.max(0.0) * 1000.0).round() as i64;
    let dur_ms = snap
        .current_track
        .as_ref()
        .map(|t| t.duration_seconds.saturating_mul(1000) as i64)
        .unwrap_or(0);

    let mut target_ms = base_ms;
    if snap.is_playing {
        let ts_str = if !snap.playback_updated_at.is_empty() {
            snap.playback_updated_at.as_str()
        } else {
            snap.updated_at.as_str()
        };
        if let Some(updated_ms) = parse_rfc3339_ms(ts_str) {
            let est_server_now = now_local_ms as f64 + clock_offset_ms;
            let age_ms = (est_server_now - updated_ms as f64).clamp(0.0, 600_000.0);
            target_ms = base_ms.saturating_add(age_ms.round() as i64);
        }
    }

    let clamped = target_ms.max(0);
    if dur_ms > 0 {
        clamped.min(dur_ms) as u64
    } else {
        clamped as u64
    }
}

fn edge_room_post_with_rtt(body: &Value) -> Result<(Value, u32), String> {
    let started = Instant::now();
    let res = room_http_client()
        .post(EDGE_API_URL)
        .header("apikey", SUPABASE_KEY)
        .header("Content-Type", "application/json")
        .json(body)
        .send();

    let resp = match res {
        Ok(r) => r,
        Err(e) => {
            if e.is_connect() || e.is_timeout() || e.is_request() {
                rebuild_room_http_client();
            }
            return Err(format!("Ошибка сети (комнаты): {}", e));
        }
    };

    let status = resp.status();
    let text = resp.text().map_err(|e| e.to_string())?;
    let rtt_ms = started.elapsed().as_millis().min(u32::MAX as u128) as u32;

    if !status.is_success() {
        let val: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&text);
        return Err(msg.to_string());
    }

    let val: Value = serde_json::from_str(&text)
        .map_err(|e| format!("Некорректный JSON от сервера комнат: {}", e))?;
    Ok((val, rtt_ms))
}

fn sanitize_pos_sec(position_sec: f64) -> f64 {
    if !position_sec.is_finite() || position_sec <= 0.0 {
        0.0
    } else {
        (position_sec.min(86_400.0) * 1000.0).round() / 1000.0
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

fn extract_sync_reply(val: Value, rtt_ms: u32) -> Result<RoomSyncReply, String> {
    let server_now_ms = val
        .get("serverNowMs")
        .and_then(|v| v.as_i64())
        .unwrap_or_else(local_now_ms);
    let messages_delta = val
        .get("messagesDelta")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let snap_val = val
        .get("snapshot")
        .filter(|v| !v.is_null())
        .ok_or_else(|| "Комната не найдена".to_string())?;
    let mut snapshot: RoomSnapshot = serde_json::from_value(snap_val.clone())
        .map_err(|e| format!("Ошибка разбора комнаты: {}", e))?;
    if snapshot.server_now_ms <= 0 {
        snapshot.server_now_ms = server_now_ms;
    }
    Ok(RoomSyncReply {
        snapshot,
        server_now_ms,
        rtt_ms,
        messages_delta,
    })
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
) -> Result<RoomSyncReply, String> {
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
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    extract_sync_reply(resp, rtt_ms)
}

pub fn join_room(code: &str, my_uid: &str, display_name: &str) -> Result<RoomSyncReply, String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_join",
        "memberUid": my_uid,
        "code": clean_code,
        "displayName": display_name.trim(),
    });
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    extract_sync_reply(resp, rtt_ms)
}

pub fn poll_room_delta(
    code: &str,
    my_uid: &str,
    display_name: &str,
    since_room_version: i64,
    since_message_id: i64,
) -> Result<RoomPollReply, String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_poll",
        "memberUid": my_uid,
        "code": clean_code,
        "displayName": display_name.trim(),
        "sinceRoomVersion": since_room_version,
        "sinceMessageId": since_message_id,
    });
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    if resp.get("unchanged").and_then(|v| v.as_bool()).unwrap_or(false) {
        let members: Vec<RoomMemberInfo> = resp
            .get("members")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        return Ok(RoomPollReply::Unchanged {
            is_active: resp.get("isActive").and_then(|v| v.as_bool()).unwrap_or(true),
            room_version: resp.get("roomVersion").and_then(|v| v.as_i64()).unwrap_or(since_room_version),
            playback_version: resp.get("playbackVersion").and_then(|v| v.as_i64()).unwrap_or(0),
            last_message_id: resp.get("lastMessageId").and_then(|v| v.as_i64()).unwrap_or(since_message_id),
            members,
            server_now_ms: resp
                .get("serverNowMs")
                .and_then(|v| v.as_i64())
                .unwrap_or_else(local_now_ms),
            rtt_ms,
        });
    }
    Ok(RoomPollReply::Full(extract_sync_reply(resp, rtt_ms)?))
}

pub fn update_room_permissions(
    code: &str,
    host_uid: &str,
    permissions: RoomPermissions,
) -> Result<RoomSyncReply, String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_update_permissions",
        "memberUid": host_uid,
        "code": clean_code,
        "permissions": permissions,
    });
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    extract_sync_reply(resp, rtt_ms)
}

#[allow(clippy::too_many_arguments)]
pub fn sync_room_playback(
    code: &str,
    my_uid: &str,
    current_track: Option<TrackItem>,
    position_sec: f64,
    is_playing: bool,
    is_heartbeat: bool,
    since_message_id: i64,
) -> Result<RoomSyncReply, String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_sync_playback",
        "memberUid": my_uid,
        "code": clean_code,
        "currentTrack": current_track,
        "positionSec": sanitize_pos_sec(position_sec),
        "isPlaying": is_playing,
        "isHeartbeat": is_heartbeat,
        "sinceMessageId": since_message_id,
    });
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    extract_sync_reply(resp, rtt_ms)
}

pub fn queue_add_room(
    code: &str,
    my_uid: &str,
    entry: &RoomQueueEntry,
) -> Result<RoomSyncReply, String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_queue_add",
        "memberUid": my_uid,
        "code": clean_code,
        "entry": entry,
    });
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    extract_sync_reply(resp, rtt_ms)
}

pub fn queue_remove_room(
    code: &str,
    my_uid: &str,
    entry_id: &str,
) -> Result<RoomSyncReply, String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_queue_remove",
        "memberUid": my_uid,
        "code": clean_code,
        "entryId": entry_id,
    });
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    extract_sync_reply(resp, rtt_ms)
}

pub fn queue_reorder_room(
    code: &str,
    my_uid: &str,
    entry_id: &str,
    delta: i32,
) -> Result<RoomSyncReply, String> {
    let clean_code = validate_code(code)?;
    let body = json!({
        "action": "room_queue_reorder",
        "memberUid": my_uid,
        "code": clean_code,
        "entryId": entry_id,
        "delta": delta,
    });
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    extract_sync_reply(resp, rtt_ms)
}

pub fn update_room_queue(
    code: &str,
    my_uid: &str,
    queue: &[RoomQueueEntry],
) -> Result<RoomSyncReply, String> {
    let clean_code = validate_code(code)?;
    let capped: Vec<&RoomQueueEntry> = queue.iter().take(120).collect();
    let body = json!({
        "action": "room_update_queue",
        "memberUid": my_uid,
        "code": clean_code,
        "queue": capped,
    });
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    extract_sync_reply(resp, rtt_ms)
}

pub fn send_room_message(
    code: &str,
    sender_uid: &str,
    sender_name: &str,
    text: &str,
    since_message_id: i64,
) -> Result<RoomSyncReply, String> {
    let clean_code = validate_code(code)?;
    if text.trim().is_empty() {
        return Err("Пустое сообщение".to_string());
    }
    let body = json!({
        "action": "room_send_message",
        "memberUid": sender_uid,
        "code": clean_code,
        "senderName": sender_name.trim(),
        "text": text.trim(),
        "sinceMessageId": since_message_id,
    });
    let (resp, rtt_ms) = edge_room_post_with_rtt(&body)?;
    extract_sync_reply(resp, rtt_ms)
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
    let _ = edge_room_post_with_rtt(&body)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rfc3339_utc_and_offset() {
        let a = parse_rfc3339_ms("2027-01-01T10:00:00.250Z").unwrap();
        let b = parse_rfc3339_ms("2027-01-01T10:00:05.750+00:00").unwrap();
        assert_eq!(b - a, 5500);

        let c = parse_rfc3339_ms("2027-01-01T13:00:00.000+03:00").unwrap();
        assert_eq!(c, a - 250);
    }

    #[test]
    fn extrapolates_playing_position_with_clock_offset() {
        let ts = "2027-01-01T10:00:00.000Z";
        let updated_ms = parse_rfc3339_ms(ts).unwrap();
        let snap = RoomSnapshot {
            code: "ABYSS1".to_string(),
            name: "Test".to_string(),
            host_uid: "h".to_string(),
            host_name: "Host".to_string(),
            my_uid: "g".to_string(),
            is_host: false,
            is_active: true,
            permissions: RoomPermissions {
                allow_add_tracks: true,
                allow_reorder_delete: false,
                allow_playback_control: true,
            },
            current_track: Some(TrackItem {
                id: "t1".to_string(),
                title: "Song".to_string(),
                artist: "Artist".to_string(),
                album: "Alb".to_string(),
                duration_seconds: 200,
                source_type: "yandex".to_string(),
                audio_url: "ym://1".to_string(),
                cover_url: None,
                is_favorite: false,
                favorited_at: None,
                artist_id: None,
                origin_source: None,
                is_explicit: false,
            }),
            queue: vec![],
            position_sec: 12.5,
            is_playing: true,
            updated_at: ts.to_string(),
            playback_updated_at: ts.to_string(),
            playback_updated_by: "h".to_string(),
            playback_version: 2,
            room_version: 2,
            last_message_id: 0,
            server_now_ms: updated_ms + 3000,
            members: vec![],
            messages: vec![],
        };

        // Server is 3.5s ahead of updated_at (local clock 500ms behind server -> offset +500ms)
        let target = compute_room_target_pos_ms(&snap, 500.0, updated_ms + 3000);
        assert_eq!(target, 16_000);

        // When paused, position MUST NOT extrapolate
        let mut paused = snap.clone();
        paused.is_playing = false;
        assert_eq!(
            compute_room_target_pos_ms(&paused, 500.0, updated_ms + 3000),
            12_500
        );
    }
}
