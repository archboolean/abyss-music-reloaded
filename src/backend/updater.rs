use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;
use crate::events::{BackendEvent, EventBus};

use crate::providers;

const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/Hyvest48/Abyss-Music/releases/latest";
const GITHUB_RAW_MANIFEST: &str =
    "https://raw.githubusercontent.com/Hyvest48/Abyss-Music/main/latest.json";
const GITHUB_RAW_PKG: &str =
    "https://raw.githubusercontent.com/Hyvest48/Abyss-Music/main/package.json";
const GITHUB_RAW_EXE: &str =
    "https://github.com/Hyvest48/Abyss-Music/raw/main/AbyssMusic.exe";
const GITHUB_RAW_APK: &str =
    "https://github.com/Hyvest48/Abyss-Music/raw/main/AbyssMusic.apk";
const SUPABASE_URL: &str = "https://qahvmioaytmvuguxrrdk.supabase.co";
const SUPABASE_KEY: &str = "sb_publishable_QthZ0YbTQU-HLVaZUj6rNA_REY1sOsE";

pub const CURRENT_APP_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateInfo {
    pub has_update: bool,
    pub current_version: String,
    pub latest_version: String,
    pub release_notes: Option<String>,
    pub download_url: Option<String>,
    pub is_android: bool,
    pub is_ios: bool,
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateProgress {
    pub stage: String,
    pub percent: u8,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone)]
struct UpdateCandidate {
    version: String,
    notes: Option<String>,
    download_url: String,
    source: &'static str,
}

#[derive(Debug, Deserialize)]
struct RemoteManifestJson {
    version: Option<String>,
    notes: Option<String>,
    #[serde(alias = "releaseNotes")]
    release_notes: Option<String>,
    #[serde(alias = "windowsUrl", alias = "windows_url")]
    windows_url: Option<String>,
    #[serde(alias = "androidUrl", alias = "android_url")]
    android_url: Option<String>,
    #[serde(alias = "iosUrl", alias = "ios_url")]
    ios_url: Option<String>,
}

pub fn parse_semver(raw: &str) -> (u64, u64, u64) {
    let cleaned = raw.trim().trim_start_matches(['v', 'V']);
    let core = cleaned.split(['-', '+']).next().unwrap_or("");
    let mut parts = core.split('.');
    let major = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let minor = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let patch = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    (major, minor, patch)
}

pub fn is_newer_version(candidate: &str, current: &str) -> bool {
    parse_semver(candidate) > parse_semver(current)
}

fn clean_version_label(raw: &str) -> String {
    raw.trim().trim_start_matches(['v', 'V']).to_string()
}

const MAX_UPDATE_BYTES: u64 = 250 * 1024 * 1024; // 250 МБ

fn is_allowed_update_url_with_cdn(url: &str, allow_cdn_redirect: bool) -> bool {
    let Ok(parsed) = reqwest::Url::parse(url.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    if let Some(port) = parsed.port() {
        if port != 443 {
            return false;
        }
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host_lower = host.to_ascii_lowercase();
    let path_lower = parsed.path().to_ascii_lowercase();
    if path_lower.contains("..") || path_lower.contains("%2e") || path_lower.contains('\\') {
        return false;
    }
    match host_lower.as_str() {
        "github.com" | "raw.githubusercontent.com" => {
            path_lower.starts_with("/hyvest48/abyss-music/")
        }
        "api.github.com" => path_lower.starts_with("/repos/hyvest48/abyss-music/"),
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => {
            allow_cdn_redirect
        }
        "qahvmioaytmvuguxrrdk.supabase.co" => {
            path_lower.starts_with("/storage/v1/object/public/releases/")
        }
        _ => false,
    }
}

fn is_allowed_update_url(url: &str) -> bool {
    is_allowed_update_url_with_cdn(url, false)
}

fn check_github_release(client: &reqwest::blocking::Client) -> Option<UpdateCandidate> {
    let resp = client
        .get(GITHUB_RELEASES_API)
        .timeout(Duration::from_secs(5))
        .header("User-Agent", format!("AbyssMusic/{}", CURRENT_APP_VERSION))
        .header("Accept", "application/vnd.github+json")
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    let tag = val.get("tag_name").and_then(|v| v.as_str())?;
    let version = clean_version_label(tag);
    if version.is_empty() {
        return None;
    }

    let notes = val
        .get("body")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(240).collect::<String>());

    let assets = val.get("assets").and_then(|v| v.as_array());
    let mut picked_url: Option<String> = None;

    if let Some(arr) = assets {
        let target_ext = if cfg!(target_os = "android") {
            ".apk"
        } else if cfg!(target_os = "ios") {
            ".ipa"
        } else {
            ".exe"
        };
        let preferred_name = if cfg!(target_os = "android") {
            "abyssmusic.apk"
        } else if cfg!(target_os = "ios") {
            "abyssmusic.ipa"
        } else {
            "abyssmusic.exe"
        };

        for asset in arr {
            let name = asset
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let dl = asset
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if name == preferred_name && is_allowed_update_url(dl) {
                picked_url = Some(dl.to_string());
                break;
            }
        }
        if picked_url.is_none() {
            for asset in arr {
                let name = asset
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let dl = asset
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if name.ends_with(target_ext) && is_allowed_update_url(dl) {
                    picked_url = Some(dl.to_string());
                    break;
                }
            }
        }
    }

    let download_url = match picked_url {
        Some(url) => url,
        None if cfg!(target_os = "ios") => return None,
        None if cfg!(target_os = "android") => GITHUB_RAW_APK.to_string(),
        None => GITHUB_RAW_EXE.to_string(),
    };

    Some(UpdateCandidate {
        version,
        notes,
        download_url,
        source: "github-release",
    })
}

fn check_manifest_url(
    client: &reqwest::blocking::Client,
    url: &str,
    source: &'static str,
) -> Option<UpdateCandidate> {
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(4))
        .header("User-Agent", format!("AbyssMusic/{}", CURRENT_APP_VERSION))
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let manifest: RemoteManifestJson = resp.json().ok()?;
    let version = clean_version_label(manifest.version.as_deref()?);
    if version.is_empty() {
        return None;
    }

    let dl_opt = if cfg!(target_os = "android") {
        manifest.android_url
    } else if cfg!(target_os = "ios") {
        manifest.ios_url
    } else {
        manifest.windows_url
    };
    let valid_url = dl_opt
        .map(|u| u.trim().to_string())
        .filter(|u| is_allowed_update_url(u));
    let download_url = match valid_url {
        Some(u) => u,
        None if cfg!(target_os = "ios") => return None,
        None if cfg!(target_os = "android") => GITHUB_RAW_APK.to_string(),
        None => GITHUB_RAW_EXE.to_string(),
    };

    let notes = manifest
        .notes
        .or(manifest.release_notes)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    Some(UpdateCandidate {
        version,
        notes,
        download_url,
        source,
    })
}

fn check_github_package_json(client: &reqwest::blocking::Client) -> Option<UpdateCandidate> {
    if cfg!(target_os = "ios") {
        return None;
    }
    let resp = client
        .get(GITHUB_RAW_PKG)
        .timeout(Duration::from_secs(4))
        .header("User-Agent", format!("AbyssMusic/{}", CURRENT_APP_VERSION))
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let val: Value = resp.json().ok()?;
    let version = clean_version_label(val.get("version").and_then(|v| v.as_str())?);
    if version.is_empty() {
        return None;
    }
    Some(UpdateCandidate {
        version,
        notes: None,
        download_url: if cfg!(target_os = "android") {
            GITHUB_RAW_APK.to_string()
        } else {
            GITHUB_RAW_EXE.to_string()
        },
        source: "github-main",
    })
}

fn check_supabase_releases(client: &reqwest::blocking::Client) -> Option<UpdateCandidate> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let storage_manifest = format!(
        "{}/storage/v1/object/public/releases/latest.json?t={}",
        SUPABASE_URL, ts
    );
    if let Some(c) = check_manifest_url(client, &storage_manifest, "supabase-storage") {
        return Some(c);
    }

    let table_url = format!("{}/rest/v1/abyss_app_releases", SUPABASE_URL);
    let resp = client
        .get(&table_url)
        .timeout(Duration::from_secs(4))
        .header("apikey", SUPABASE_KEY)
        .header("Authorization", format!("Bearer {}", SUPABASE_KEY))
        .query(&[
            ("select", "version,notes,windows_url,android_url,ios_url"),
            ("order", "created_at.desc"),
            ("limit", "1"),
        ])
        .send()
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let rows: Vec<RemoteManifestJson> = resp.json().ok()?;
    let row = rows.into_iter().next()?;
    let version = clean_version_label(row.version.as_deref()?);
    if version.is_empty() {
        return None;
    }
    let dl = if cfg!(target_os = "android") {
        row.android_url
    } else if cfg!(target_os = "ios") {
        row.ios_url
    } else {
        row.windows_url
    }?;
    if !is_allowed_update_url(&dl) {
        return None;
    }
    Some(UpdateCandidate {
        version,
        notes: row.notes.filter(|s| !s.trim().is_empty()),
        download_url: dl.trim().to_string(),
        source: "supabase-db",
    })
}

pub fn check_app_update_sync() -> AppUpdateInfo {
    let client = providers::shared_http_client();
    let current = CURRENT_APP_VERSION.to_string();

    let (gh_rel, gh_manifest, gh_pkg, supa) = std::thread::scope(|s| {
        let h1 = s.spawn(|| check_github_release(client));
        let h2 = s.spawn(|| check_manifest_url(client, GITHUB_RAW_MANIFEST, "github-manifest"));
        let h3 = s.spawn(|| check_github_package_json(client));
        let h4 = s.spawn(|| check_supabase_releases(client));
        (
            h1.join().unwrap_or(None),
            h2.join().unwrap_or(None),
            h3.join().unwrap_or(None),
            h4.join().unwrap_or(None),
        )
    });

    let mut best: Option<UpdateCandidate> = None;
    for cand in [gh_rel, supa, gh_manifest, gh_pkg].into_iter().flatten() {
        if !is_newer_version(&cand.version, &current) {
            continue;
        }
        let replace = match &best {
            None => true,
            Some(prev) => parse_semver(&cand.version) > parse_semver(&prev.version),
        };
        if replace {
            best = Some(cand);
        }
    }

    match best {
        Some(winner) => AppUpdateInfo {
            has_update: true,
            current_version: current,
            latest_version: winner.version,
            release_notes: winner.notes,
            download_url: Some(winner.download_url),
            is_android: cfg!(target_os = "android"),
            is_ios: cfg!(target_os = "ios"),
            source: Some(winner.source.to_string()),
        },
        None => AppUpdateInfo {
            has_update: false,
            current_version: current.clone(),
            latest_version: current,
            release_notes: None,
            download_url: None,
            is_android: cfg!(target_os = "android"),
            is_ios: cfg!(target_os = "ios"),
            source: None,
        },
    }
}

#[cfg(target_os = "windows")]
pub fn download_and_install_windows_update(
    bus: &EventBus,
    download_url: &str,
    latest_version: &str,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    if !is_allowed_update_url(download_url) {
        return Err("Недопустимый источник обновления".to_string());
    }

    let target_exe: PathBuf = std::env::current_exe()
        .map_err(|e| format!("Не удалось определить путь приложения: {}", e))?;

    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Слишком много редиректов при скачивании обновления");
        }
        if !is_allowed_update_url_with_cdn(attempt.url().as_str(), true) {
            return attempt.error("Редирект на недопустимый источник обновления");
        }
        attempt.follow()
    });

    let dl_client = reqwest::blocking::Client::builder()
        .redirect(redirect_policy)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(240))
        .build()
        .map_err(|e| format!("Ошибка HTTP-клиента: {}", e))?;

    bus.send(BackendEvent::AppUpdateProgress {
        stage: "downloading".to_string(),
        percent: 0,
        downloaded_bytes: 0,
        total_bytes: 0,
    });

    let mut resp = dl_client
        .get(download_url.trim())
        .header("User-Agent", format!("AbyssMusic/{}", CURRENT_APP_VERSION))
        .send()
        .map_err(|e| format!("Ошибка скачивания обновления: {}", e))?;

    if !is_allowed_update_url_with_cdn(resp.url().as_str(), true) {
        return Err("Итоговый URL обновления не прошёл проверку безопасности".to_string());
    }

    if !resp.status().is_success() {
        return Err(format!("Сервер вернул HTTP {}", resp.status().as_u16()));
    }

    let total_bytes = resp.content_length().unwrap_or(0);
    if total_bytes > MAX_UPDATE_BYTES {
        return Err("Файл обновления превышает допустимый размер (250 МБ)".to_string());
    }
    let safe_ver: String = latest_version
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();

    let temp_dir = std::env::temp_dir();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let downloaded_exe = temp_dir.join(format!(
        "AbyssMusic_update_{}_{}_{}.exe",
        safe_ver,
        std::process::id(),
        nonce
    ));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&downloaded_exe)
        .map_err(|e| format!("Не удалось создать временный файл обновления: {}", e))?;

    let mut downloaded_bytes: u64 = 0;
    let mut last_percent: u8 = 0;
    let mut header_check = [0u8; 2];
    let mut header_read: usize = 0;
    let mut buf = [0u8; 65536];

    loop {
        let n = match resp.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(&downloaded_exe);
                return Err(format!("Ошибка чтения потока обновления: {}", e));
            }
        };
        if n == 0 {
            break;
        }
        if header_read < 2 {
            let take = (2 - header_read).min(n);
            header_check[header_read..header_read + take].copy_from_slice(&buf[..take]);
            header_read += take;
        }
        if let Err(e) = file.write_all(&buf[..n]) {
            drop(file);
            let _ = fs::remove_file(&downloaded_exe);
            return Err(format!("Ошибка записи файла обновления: {}", e));
        }
        downloaded_bytes += n as u64;
        if downloaded_bytes > MAX_UPDATE_BYTES {
            drop(file);
            let _ = fs::remove_file(&downloaded_exe);
            return Err("Файл обновления превысил лимит 250 МБ".to_string());
        }

        let pct = if total_bytes > 0 {
            ((downloaded_bytes.saturating_mul(100)) / total_bytes).min(99) as u8
        } else {
            ((downloaded_bytes / (512 * 1024)).min(95)) as u8
        };
        if pct != last_percent {
            last_percent = pct;
            bus.send(BackendEvent::AppUpdateProgress {
                stage: "downloading".to_string(),
                percent: pct,
                downloaded_bytes,
                total_bytes,
            });
        }
    }
    file.flush()
        .map_err(|e| format!("Ошибка сохранения файла обновления: {}", e))?;
    drop(file);

    if header_read < 2 || &header_check != b"MZ" || downloaded_bytes < 2 * 1024 * 1024 {
        let _ = fs::remove_file(&downloaded_exe);
        return Err("Скачанный файл не является корректной сборкой AbyssMusic.exe".to_string());
    }

    bus.send(BackendEvent::AppUpdateProgress {
        stage: "installing".to_string(),
        percent: 100,
        downloaded_bytes,
        total_bytes: downloaded_bytes,
    });

    let pid = std::process::id();
    let script_path = temp_dir.join(format!("abyss_self_update_{}.ps1", pid));
    let ps_script = format!(
        r#"
$ErrorActionPreference = 'Stop'
$pidToWait = {pid}
$src = $env:ABYSS_UPD_SRC
$dst = $env:ABYSS_UPD_DST
$self = $env:ABYSS_UPD_SELF

try {{
  Wait-Process -Id $pidToWait -Timeout 25 -ErrorAction SilentlyContinue
}} catch {{}}

Start-Sleep -Milliseconds 350

$replaced = $false
$needsElevation = $false
$unauthCount = 0
for ($i = 0; $i -lt 25; $i++) {{
  try {{
    Move-Item -LiteralPath $src -Destination $dst -Force -ErrorAction Stop
    $replaced = $true
    break
  }} catch [System.UnauthorizedAccessException] {{
    $unauthCount++
    if ($unauthCount -ge 4) {{
      $needsElevation = $true
      break
    }}
    Start-Sleep -Milliseconds 350
  }} catch {{
    Start-Sleep -Milliseconds 300
  }}
}}

if (-not $replaced -and $needsElevation) {{
  try {{
    $srcEsc = $src.Replace("'", "''")
    $dstEsc = $dst.Replace("'", "''")
    $elevScript = "Move-Item -LiteralPath '$srcEsc' -Destination '$dstEsc' -Force"
    $elevB64 = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($elevScript))
    $proc = Start-Process -FilePath 'powershell.exe' -Verb RunAs -PassThru -Wait -WindowStyle Hidden -ArgumentList @('-NoProfile','-NonInteractive','-EncodedCommand',$elevB64)
    if ($proc -and $proc.ExitCode -eq 0) {{
      $replaced = $true
    }}
  }} catch {{}}
}}

if (-not $replaced) {{
  Remove-Item -LiteralPath $src -Force -ErrorAction SilentlyContinue
}}

if (Test-Path -LiteralPath $dst) {{
  Start-Process -FilePath $dst
}}

Remove-Item -LiteralPath $self -Force -ErrorAction SilentlyContinue
"#,
        pid = pid,
    );

    // Пишем с UTF-8 BOM, чтобы Windows PowerShell 5.1 корректно прочитал даже пути с кириллицей
    let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
    utf8_bom.extend_from_slice(ps_script.as_bytes());
    fs::write(&script_path, &utf8_bom)
        .map_err(|e| format!("Не удалось подготовить скрипт обновления: {}", e))?;

    const CREATE_NO_WINDOW: u32 = 0x08000000;
    std::process::Command::new("powershell.exe")
        .env("ABYSS_UPD_SRC", &downloaded_exe)
        .env("ABYSS_UPD_DST", &target_exe)
        .env("ABYSS_UPD_SELF", &script_path)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            &script_path.to_string_lossy(),
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Не удалось запустить установку обновления: {}", e))?;

    Ok(())
}

/// Скачивает APK-обновление на Android с отправкой прогресса `app-update-progress`
/// в `filesDir`, проверяет ZIP/APK-сигнатуру `PK` и возвращает путь для системного установщика.
#[cfg(target_os = "android")]
pub fn download_android_update(
    app: &AppHandle,
    download_url: &str,
    latest_version: &str,
    app_dir: &std::path::Path,
) -> Result<PathBuf, String> {
    if !is_allowed_update_url(download_url) {
        return Err("Недопустимый источник обновления".to_string());
    }

    let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
        if attempt.previous().len() >= 5 {
            return attempt.error("Слишком много редиректов при скачивании обновления");
        }
        if !is_allowed_update_url_with_cdn(attempt.url().as_str(), true) {
            return attempt.error("Редирект на недопустимый источник обновления");
        }
        attempt.follow()
    });

    let dl_client = reqwest::blocking::Client::builder()
        .redirect(redirect_policy)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(240))
        .build()
        .map_err(|e| format!("Ошибка HTTP-клиента: {}", e))?;

    bus.send(BackendEvent::AppUpdateProgress {
        stage: "downloading".to_string(),
        percent: 0,
        downloaded_bytes: 0,
        total_bytes: 0,
    });

    let mut resp = dl_client
        .get(download_url.trim())
        .header("User-Agent", format!("AbyssMusic/{}", CURRENT_APP_VERSION))
        .send()
        .map_err(|e| format!("Ошибка скачивания APK: {}", e))?;

    if !is_allowed_update_url_with_cdn(resp.url().as_str(), true) {
        return Err("Итоговый URL обновления не прошёл проверку безопасности".to_string());
    }

    if !resp.status().is_success() {
        return Err(format!("Сервер вернул HTTP {}", resp.status().as_u16()));
    }

    let total_bytes = resp.content_length().unwrap_or(0);
    if total_bytes > MAX_UPDATE_BYTES {
        return Err("APK превышает допустимый размер (250 МБ)".to_string());
    }

    let safe_ver: String = latest_version
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .collect();

    fs::create_dir_all(app_dir).map_err(|e| e.to_string())?;
    let downloaded_apk = app_dir.join(format!("AbyssMusic_update_{}.apk", safe_ver));
    let mut file = fs::File::create(&downloaded_apk)
        .map_err(|e| format!("Не удалось создать файл APK: {}", e))?;

    let mut downloaded_bytes: u64 = 0;
    let mut last_percent: u8 = 0;
    let mut header_check = [0u8; 2];
    let mut header_read: usize = 0;
    let mut buf = [0u8; 65536];

    loop {
        let n = match resp.read(&mut buf) {
            Ok(n) => n,
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(&downloaded_apk);
                return Err(format!("Ошибка чтения APK: {}", e));
            }
        };
        if n == 0 {
            break;
        }
        if header_read < 2 {
            let take = (2 - header_read).min(n);
            header_check[header_read..header_read + take].copy_from_slice(&buf[..take]);
            header_read += take;
        }
        if let Err(e) = file.write_all(&buf[..n]) {
            drop(file);
            let _ = fs::remove_file(&downloaded_apk);
            return Err(format!("Ошибка записи APK: {}", e));
        }
        downloaded_bytes += n as u64;
        if downloaded_bytes > MAX_UPDATE_BYTES {
            drop(file);
            let _ = fs::remove_file(&downloaded_apk);
            return Err("APK превысил лимит 250 МБ".to_string());
        }

        let pct = if total_bytes > 0 {
            ((downloaded_bytes.saturating_mul(100)) / total_bytes).min(99) as u8
        } else {
            ((downloaded_bytes / (512 * 1024)).min(95)) as u8
        };
        if pct != last_percent {
            last_percent = pct;
            bus.send(BackendEvent::AppUpdateProgress {
                stage: "downloading".to_string(),
                percent: pct,
                downloaded_bytes,
                total_bytes,
            });
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if header_read < 2 || &header_check != b"PK" || downloaded_bytes < 1024 * 1024 {
        let _ = fs::remove_file(&downloaded_apk);
        return Err("Скачанный файл не является корректным APK-пакетом".to_string());
    }

    bus.send(BackendEvent::AppUpdateProgress {
        stage: "installing".to_string(),
        percent: 100,
        downloaded_bytes,
        total_bytes: downloaded_bytes,
    });

    Ok(downloaded_apk)
}
