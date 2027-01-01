use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::fs::{self, File};
use std::io::{self, BufReader, Cursor, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};
use rodio::source::SeekError;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use rodio::cpal::traits::{DeviceTrait, HostTrait};
use serde::Serialize;
use crate::models::PlaybackStatus;
use crate::providers;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VocalEnvelope {
    pub frame_ms: u32,
    pub duration_sec: f32,
    pub energy: Vec<u8>,
}

static VOCAL_ENVELOPE_CACHE: OnceLock<Mutex<HashMap<String, VocalEnvelope>>> = OnceLock::new();

/// Анализирует вокальную полосу (300–3400 Гц) декодированного аудиофайла с шагом 50 мс (20 Гц),
/// чтобы движок караоке точно привязывал каждое слово к реальному вступлению, паузам и окончанию вокала.
pub fn analyze_track_vocal_envelope(
    cache_dir: &Path,
    source_path: &str,
) -> Result<VocalEnvelope, String> {
    let key = source_path.trim();
    if key.is_empty() {
        return Err("Пустой путь трека".to_string());
    }
    let cache = VOCAL_ENVELOPE_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(key) {
            return Ok(hit.clone());
        }
    }

    let is_remote = key.starts_with("http://")
        || key.starts_with("https://")
        || key.starts_with("ym://")
        || key.starts_with("sc://")
        || key.starts_with("sp://");
    let target_file = if is_remote {
        let p = cache_key_path(cache_dir, key);
        // Если прогрессивный стриминг ещё дописывает файл в кэш — ждём до 3 сек
        for _ in 0..15 {
            if p.exists() && fs::metadata(&p).map(|m| m.len() > 24_000).unwrap_or(false) {
                break;
            }
            thread::sleep(Duration::from_millis(200));
        }
        p
    } else {
        PathBuf::from(key)
    };

    if !target_file.exists() {
        return Err("Аудиофайл ещё не закэширован для вокального анализа".to_string());
    }

    let file = File::open(&target_file).map_err(|e| e.to_string())?;
    let decoder = Decoder::new(BufReader::with_capacity(64 * 1024, file))
        .map_err(|e| format!("Ошибка декодирования для DSP-анализа: {}", e))?;

    let sample_rate = decoder.sample_rate().max(8000);
    let channels = decoder.channels().max(1) as usize;
    let frame_ms: u32 = 50;
    let samples_per_frame = ((sample_rate as u64 * frame_ms as u64) / 1000).max(1) as usize;

    // Полосовой фильтр 1-го порядка 300 Гц – 3400 Гц (выделяем вокальные форманты, давим бас и хай-хэты)
    let sr = sample_rate as f32;
    let dt = 1.0 / sr;
    let rc_hp = 1.0 / (2.0 * PI * 300.0);
    let alpha_hp = rc_hp / (rc_hp + dt);
    let rc_lp = 1.0 / (2.0 * PI * 3400.0);
    let alpha_lp = dt / (rc_lp + dt);

    let mut hp_prev_in = 0.0f32;
    let mut hp_prev_out = 0.0f32;
    let mut lp_prev_out = 0.0f32;

    let mut raw_rms: Vec<f32> = Vec::with_capacity(4096);
    let mut frame_sum_sq = 0.0f64;
    let mut frame_count = 0usize;
    let mut ch_idx = 0usize;
    let mut mono_acc = 0.0f32;
    let max_frames = 18_000usize; // до 15 минут

    for sample_i16 in decoder {
        let s = (sample_i16 as f32) / 32768.0;
        mono_acc += s;
        ch_idx += 1;
        if ch_idx < channels {
            continue;
        }
        let mono = mono_acc / (channels as f32);
        mono_acc = 0.0;
        ch_idx = 0;

        // High-pass @ 300Hz -> Low-pass @ 3400Hz
        let hp = alpha_hp * (hp_prev_out + mono - hp_prev_in);
        hp_prev_in = mono;
        hp_prev_out = hp;
        let bp = lp_prev_out + alpha_lp * (hp - lp_prev_out);
        lp_prev_out = bp;

        frame_sum_sq += (bp as f64) * (bp as f64);
        frame_count += 1;

        if frame_count >= samples_per_frame {
            let rms = (frame_sum_sq / (frame_count as f64)).sqrt() as f32;
            raw_rms.push(rms);
            frame_sum_sq = 0.0;
            frame_count = 0;
            if raw_rms.len() >= max_frames {
                break;
            }
        }
    }
    if frame_count > 0 && raw_rms.len() < max_frames {
        let rms = (frame_sum_sq / (frame_count as f64)).sqrt() as f32;
        raw_rms.push(rms);
    }

    if raw_rms.is_empty() {
        return Err("Пустая аудиодорожка".to_string());
    }

    // Нормализация по 95-му перцентилю (чтобы одиночный пик не «сплющил» тихие куплеты)
    let mut sorted = raw_rms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let p95 = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)].max(1e-5);

    // Лёгкое 3-точечное сглаживание для устойчивого детектирования начала/конца фраз
    let n = raw_rms.len();
    let mut energy: Vec<u8> = Vec::with_capacity(n);
    for i in 0..n {
        let prev = if i > 0 { raw_rms[i - 1] } else { raw_rms[i] };
        let cur = raw_rms[i];
        let next = if i + 1 < n { raw_rms[i + 1] } else { raw_rms[i] };
        let smooth = prev * 0.25 + cur * 0.5 + next * 0.25;
        let norm = (smooth / p95).clamp(0.0, 1.0);
        // Небольшая компрессия sqrt, чтобы различать шёпот/тихий вокал от инструментальной тишины
        let q = (norm.sqrt() * 255.0).round().clamp(0.0, 255.0) as u8;
        energy.push(q);
    }

    let env = VocalEnvelope {
        frame_ms,
        duration_sec: (energy.len() as f32) * (frame_ms as f32) / 1000.0,
        energy,
    };

    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 24 {
            if let Some(first_key) = guard.keys().next().cloned() {
                guard.remove(&first_key);
            }
        }
        guard.insert(key.to_string(), env.clone());
    }

    Ok(env)
}

static CURRENT_AUDIO_LEVEL: AtomicU32 = AtomicU32::new(0);
static MAX_CACHE_BYTES_LIMIT: AtomicU64 = AtomicU64::new(512 * 1024 * 1024); // 512 МБ по умолчанию
static LOUDNESS_NORM_ENABLED: AtomicBool = AtomicBool::new(false);
const MAX_REMOTE_AUDIO_BYTES: u64 = 150 * 1024 * 1024; // 150 МБ на один трек

/// Перцептивная калибровка громкости (степенная кривая gamma=2.2 + headroom 0.58 ≈ -4.7 dB),
/// чтобы на 100% в Windows и 100% в приложении звук соответствовал уровню Spotify/ЯМ и не резал уши,
/// а 50% ползунка ощущалось как комфортная середина, а 10–25% — как плавный тихий фон.
fn effective_sink_volume(ui_vol: f32, is_muted: bool) -> f32 {
    if is_muted || !ui_vol.is_finite() {
        return 0.0;
    }
    let v = ui_vol.clamp(0.0, 1.0);
    if v <= 0.0001 {
        return 0.0;
    }
    v.powf(2.2) * 0.58
}

#[derive(Clone)]
struct ActiveTrackSource {
    path: String,
    ym_token: Option<String>,
    fallback_meta: Option<(String, String, u64)>,
}

/// Возвращает имя текущего системного устройства аудиовывода по умолчанию (для автопереключения на Bluetooth-наушники и обратно).
fn current_default_output_device_name() -> Option<String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        std::panic::catch_unwind(|| {
            rodio::cpal::default_host()
                .default_output_device()
                .and_then(|d| d.name().ok())
        })
        .ok()
        .flatten()
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        None
    }
}

/// Открывает `OutputStream` на актуальном системном устройстве вывода с несколькими попытками
/// (Bluetooth-наушники на Windows могут 200-400 мс переключаться из Hands-Free в Stereo A2DP).
fn open_default_output_stream() -> Option<(OutputStream, OutputStreamHandle, Option<String>)> {
    #[cfg(target_os = "ios")]
    crate::ios_bridge::ensure_audio_session();

    for attempt in 0..3 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(160));
        }
        let dev_name = current_default_output_device_name();
        if let Ok(Ok((stream, handle))) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(OutputStream::try_default))
        {
            return Some((stream, handle, dev_name));
        }
    }
    None
}

fn open_resolved_audio_reader(
    resolved: crate::importer::ResolvedAudioSource,
    source_path: &str,
    cache_dir: &Path,
    play_gen: &Arc<AtomicU64>,
    generation: u64,
    probe_done: &Arc<AtomicBool>,
    err_prefix: &str,
) -> Result<Box<dyn ReadSeek>, String> {
    match resolved {
        crate::importer::ResolvedAudioSource::ProgressiveUrl(url) => {
            if generation != play_gen.load(Ordering::Acquire) {
                return Err("cancelled".to_string());
            }
            let resp = providers::stream_http_client()
                .get(&url)
                .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36")
                .header("Accept-Encoding", "identity")
                .send()
                .map_err(|e| {
                    if e.is_timeout() || e.is_connect() || e.is_request() {
                        providers::rebuild_shared_http_client();
                    }
                    format!("{}: {}", err_prefix, e)
                })?
                .error_for_status()
                .map_err(|e| format!("Сервер вернул ошибку потока: {}", e))?;
            let cache_target = Some((
                cache_dir.to_path_buf(),
                cache_key_path(cache_dir, source_path),
            ));
            Ok(Box::new(ProgressiveHttpReader::new(
                resp,
                MAX_REMOTE_AUDIO_BYTES,
                Arc::clone(play_gen),
                generation,
                cache_target,
                Arc::clone(probe_done),
            )?))
        }
        crate::importer::ResolvedAudioSource::Bytes(bytes) => {
            if generation != play_gen.load(Ordering::Acquire) {
                return Err("cancelled".to_string());
            }
            if !bytes.is_empty() {
                let cached_path = cache_key_path(cache_dir, source_path);
                let cache_dir_bg = cache_dir.to_path_buf();
                let bytes_clone = bytes.clone();
                thread::spawn(move || {
                    save_to_cache_lru(&cache_dir_bg, &cached_path, &bytes_clone);
                });
            }
            Ok(Box::new(Cursor::new(bytes)))
        }
    }
}

fn decode_track_source(
    source_path: &str,
    token_opt: Option<&str>,
    fallback_meta: Option<&(String, String, u64)>,
    cache_dir: &Path,
    in_flight: &Arc<(Mutex<HashSet<String>>, Condvar)>,
    play_gen: &Arc<AtomicU64>,
    generation: u64,
    eq_gains: Arc<Mutex<[f32; EQ_BANDS]>>,
) -> Result<EqualizerSource<Decoder<Box<dyn ReadSeek>>>, String> {
    let is_remote = source_path.starts_with("ym://")
        || source_path.starts_with("sc://")
        || source_path.starts_with("sp://")
        || source_path.starts_with("http://")
        || source_path.starts_with("https://");

    // 1. Сначала пробуем офлайн-кэш (и при активном prefetch ждём его завершения вместо дублирования скачивания MP3)
    if is_remote {
        let cached_path = cache_key_path(cache_dir, source_path);
        if !cached_path.exists() {
            if let Ok(mut set) = in_flight.0.lock() {
                let wait_start = Instant::now();
                // Не блокируем старт трека на 15 сек из-за медленного фонового prefetch — максимум 1.5 сек, затем сразу стримим!
                while set.contains(source_path) && wait_start.elapsed() < Duration::from_millis(1500) {
                    if generation != play_gen.load(Ordering::Acquire) {
                        return Err("cancelled".to_string());
                    }
                    let (next_set, _) = in_flight
                        .1
                        .wait_timeout(set, Duration::from_millis(60))
                        .unwrap_or_else(|e| e.into_inner());
                    set = next_set;
                }
            }
        }
        if cached_path.exists() {
            if let Ok(file) = File::open(&cached_path) {
                if let Ok(decoded) = Decoder::new(
                    Box::new(BufReader::with_capacity(64 * 1024, file)) as Box<dyn ReadSeek>,
                ) {
                    touch_file(&cached_path);
                    return Ok(EqualizerSource::new(decoded, eq_gains));
                }
            }
            let _ = fs::remove_file(&cached_path);
        }
    }

    if generation != play_gen.load(Ordering::Acquire) {
        return Err("cancelled".to_string());
    }

    let probe_done = Arc::new(AtomicBool::new(false));
    let reader: Box<dyn ReadSeek> = if source_path.starts_with("sc://") {
        let resolved = crate::importer::resolve_soundcloud_audio_source_cancellable(
            source_path,
            Some((play_gen, generation)),
        )?;
        open_resolved_audio_reader(
            resolved,
            source_path,
            cache_dir,
            play_gen,
            generation,
            &probe_done,
            "Ошибка загрузки аудио SoundCloud",
        )?
    } else if source_path.starts_with("sp://") {
        let fb_ref = fallback_meta.map(|(a, t, d)| (a.as_str(), t.as_str(), *d));
        let detailed = crate::importer::resolve_spotify_catalog_audio_source_detailed_cancellable(
            source_path,
            token_opt,
            fb_ref,
            Some((play_gen, generation)),
        )?;

        match (detailed.yandex_audio_url, detailed.source) {
            (Some(ym_key), crate::importer::ResolvedAudioSource::ProgressiveUrl(initial_url)) => {
            let mut last_sp_err = String::new();
            let mut cur_url = Some(initial_url);

            for attempt in 0..2 {
                if generation != play_gen.load(Ordering::Acquire) {
                    return Err("cancelled".to_string());
                }
                let url = match cur_url.take() {
                    Some(u) => u,
                    None => {
                        let Some(tok) = token_opt.map(str::trim).filter(|t| !t.is_empty()) else {
                            break;
                        };
                        match providers::resolve_yandex_stream_url(tok, &ym_key) {
                            Ok(u) => u,
                            Err(e) => {
                                last_sp_err = e;
                                break;
                            }
                        }
                    }
                };
                if generation != play_gen.load(Ordering::Acquire) {
                    return Err("cancelled".to_string());
                }
                match providers::stream_http_client()
                    .get(&url)
                    .header("Accept-Encoding", "identity")
                    .send()
                {
                    Ok(resp) => {
                        let code = resp.status().as_u16();
                        if matches!(code, 401 | 403 | 404 | 410) {
                            providers::invalidate_yandex_stream_url(&ym_key);
                            last_sp_err = format!("Сервер вернул ошибку потока: HTTP {}", code);
                            if matches!(code, 401 | 403 | 410) && attempt == 0 {
                                continue;
                            }
                            break;
                        }
                        match resp.error_for_status() {
                            Ok(ok_resp) => {
                                let attempt_probe_done = Arc::new(AtomicBool::new(false));
                                let cache_target = Some((
                                    cache_dir.to_path_buf(),
                                    cache_key_path(cache_dir, source_path),
                                ));
                                match ProgressiveHttpReader::new(
                                    ok_resp,
                                    MAX_REMOTE_AUDIO_BYTES,
                                    Arc::clone(play_gen),
                                    generation,
                                    cache_target,
                                    Arc::clone(&attempt_probe_done),
                                ) {
                                    Ok(stream_reader) => {
                                        match Decoder::new(
                                            Box::new(stream_reader) as Box<dyn ReadSeek>,
                                        ) {
                                            Ok(decoded) => {
                                                attempt_probe_done.store(true, Ordering::Release);
                                                return Ok(EqualizerSource::new(decoded, eq_gains));
                                            }
                                            Err(e) => {
                                                if generation != play_gen.load(Ordering::Acquire) {
                                                    return Err("cancelled".to_string());
                                                }
                                                providers::invalidate_yandex_stream_url(&ym_key);
                                                last_sp_err =
                                                    format!("Ошибка декодирования аудио: {}", e);
                                                break;
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        providers::invalidate_yandex_stream_url(&ym_key);
                                        last_sp_err = e;
                                        break;
                                    }
                                }
                            }
                            Err(e) => {
                                providers::invalidate_yandex_stream_url(&ym_key);
                                last_sp_err = format!("Сервер вернул ошибку потока: {}", e);
                                break;
                            }
                        }
                    }
                    Err(e) => {
                        if e.is_timeout() || e.is_connect() || e.is_request() {
                            providers::rebuild_shared_http_client();
                        }
                        providers::invalidate_yandex_stream_url(&ym_key);
                        last_sp_err = format!("Ошибка загрузки аудиопотока: {}", e);
                        if attempt == 0 {
                            continue;
                        }
                        break;
                    }
                }
            }

            if generation != play_gen.load(Ordering::Acquire) {
                return Err("cancelled".to_string());
            }

            // Яндекс CDN недоступен / протух / завис — автоматически переключаемся на SoundCloud fallback
            let sc_meta = fallback_meta
                .cloned()
                .or_else(|| crate::importer::parse_sp_audio_url(source_path));
            if let Some((fb_artist, fb_title, fb_dur)) = sc_meta {
                let sc_resolved = crate::importer::resolve_soundcloud_fallback_for_meta_cancellable(
                    &fb_artist,
                    &fb_title,
                    fb_dur,
                    Some((play_gen, generation)),
                )
                .map_err(|_| {
                    if last_sp_err.is_empty() {
                        format!("Не удалось загрузить поток для «{} — {}»", fb_artist, fb_title)
                    } else {
                        last_sp_err.clone()
                    }
                })?;
                open_resolved_audio_reader(
                    sc_resolved,
                    source_path,
                    cache_dir,
                    play_gen,
                    generation,
                    &probe_done,
                    "Ошибка загрузки аудио SoundCloud",
                )?
            } else {
                return Err(if last_sp_err.is_empty() {
                    "Ошибка загрузки аудиопотока".to_string()
                } else {
                    last_sp_err
                });
            }
            }
            (_, other_source) => open_resolved_audio_reader(
                other_source,
                source_path,
                cache_dir,
                play_gen,
                generation,
                &probe_done,
                "Ошибка загрузки аудиопотока",
            )?,
        }
    } else if source_path.starts_with("ym://") {
        let token = token_opt
            .filter(|t| !t.trim().is_empty())
            .ok_or_else(|| "Для воспроизведения треков Яндекс Музыки войдите в Яндекс ID".to_string());

        let mut ym_reader_opt: Option<Box<dyn ReadSeek>> = None;
        let mut last_ym_err = String::new();
        for attempt in 0..2 {
            if generation != play_gen.load(Ordering::Acquire) {
                return Err("cancelled".to_string());
            }
            let resolved_url = match token
                .as_ref()
                .map_err(|e| e.clone())
                .and_then(|t| providers::resolve_yandex_stream_url(t, source_path))
            {
                Ok(u) => u,
                Err(e) => {
                    last_ym_err = e;
                    break;
                }
            };
            if generation != play_gen.load(Ordering::Acquire) {
                return Err("cancelled".to_string());
            }
            match providers::stream_http_client()
                .get(&resolved_url)
                .header("Accept-Encoding", "identity")
                .send()
            {
                Ok(resp) => {
                    let code = resp.status().as_u16();
                    if matches!(code, 401 | 403 | 404 | 410) && attempt == 0 {
                        providers::invalidate_yandex_stream_url(source_path);
                        continue;
                    }
                    match resp.error_for_status() {
                        Ok(ok_resp) => {
                            let cache_target = Some((
                                cache_dir.to_path_buf(),
                                cache_key_path(cache_dir, source_path),
                            ));
                            let stream_reader = ProgressiveHttpReader::new(
                                ok_resp,
                                MAX_REMOTE_AUDIO_BYTES,
                                Arc::clone(play_gen),
                                generation,
                                cache_target,
                                Arc::clone(&probe_done),
                            )?;
                            ym_reader_opt = Some(Box::new(stream_reader));
                            break;
                        }
                        Err(e) => {
                            last_ym_err = format!("Сервер вернул ошибку потока: {}", e);
                            break;
                        }
                    }
                }
                Err(e) => {
                    if e.is_timeout() || e.is_connect() || e.is_request() {
                        providers::rebuild_shared_http_client();
                    }
                    last_ym_err = format!("Ошибка загрузки потока: {}", e);
                    if attempt == 0 {
                        continue;
                    }
                    break;
                }
            }
        }

        match ym_reader_opt {
            Some(r) => r,
            None => {
                // Если трек удалён/недоступен на Яндекс Музыке — автоматически подбираем оригинал на SoundCloud
                if let Some((fb_artist, fb_title, fb_dur)) = fallback_meta {
                    if generation != play_gen.load(Ordering::Acquire) {
                        return Err("cancelled".to_string());
                    }
                    if let Some(sc_url) = crate::importer::find_sc_fallback_for_track_cancellable(
                        fb_artist,
                        fb_title,
                        *fb_dur,
                        Some((play_gen, generation)),
                    ) {
                        let resolved = crate::importer::resolve_soundcloud_audio_source_cancellable(
                            &sc_url,
                            Some((play_gen, generation)),
                        )?;
                        open_resolved_audio_reader(
                            resolved,
                            source_path,
                            cache_dir,
                            play_gen,
                            generation,
                            &probe_done,
                            "Ошибка загрузки аудио SoundCloud",
                        )?
                    } else {
                        return Err(last_ym_err);
                    }
                } else {
                    return Err(last_ym_err);
                }
            }
        }
    } else if source_path.starts_with("http://") || source_path.starts_with("https://") {
        let resp = providers::stream_http_client()
            .get(source_path)
            .header("Accept-Encoding", "identity")
            .send()
            .map_err(|e| {
                if e.is_timeout() || e.is_connect() || e.is_request() {
                    providers::rebuild_shared_http_client();
                }
                format!("Ошибка загрузки потока: {}", e)
            })?
            .error_for_status()
            .map_err(|e| format!("Сервер вернул ошибку потока: {}", e))?;

        let cache_target = Some((cache_dir.to_path_buf(), cache_key_path(cache_dir, source_path)));
        let stream_reader = ProgressiveHttpReader::new(
            resp,
            MAX_REMOTE_AUDIO_BYTES,
            Arc::clone(play_gen),
            generation,
            cache_target,
            Arc::clone(&probe_done),
        )?;
        Box::new(stream_reader)
    } else {
        let file = File::open(source_path)
            .map_err(|e| format!("Не удалось открыть файл: {}", e))?;
        Box::new(BufReader::with_capacity(64 * 1024, file))
    };

    if generation != play_gen.load(Ordering::Acquire) {
        return Err("cancelled".to_string());
    }

    let decoded =
        Decoder::new(reader).map_err(|e| format!("Ошибка декодирования аудио: {}", e))?;
    probe_done.store(true, Ordering::Release);
    Ok(EqualizerSource::new(decoded, eq_gains))
}

struct StreamBufferState {
    data: Vec<u8>,
    total_len: Option<u64>,
    eof: bool,
    err: Option<String>,
    cancelled: bool,
    last_progress: Instant,
}

/// Прогрессивный потоковый reader: декодер стартует с первых ~16-32 КБ, пока остаток файла качается в фоне и кэшируется на диск.
struct ProgressiveHttpReader {
    shared: Arc<(Mutex<StreamBufferState>, Condvar)>,
    pos: u64,
    play_gen: Arc<AtomicU64>,
    generation: u64,
    probe_done: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for ProgressiveHttpReader {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        if let Ok(mut st) = self.shared.0.lock() {
            st.cancelled = true;
            self.shared.1.notify_all();
        }
    }
}

impl ProgressiveHttpReader {
    fn new(
        mut resp: reqwest::blocking::Response,
        max_bytes: u64,
        play_gen: Arc<AtomicU64>,
        generation: u64,
        cache_target: Option<(PathBuf, PathBuf)>,
        probe_done: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let total_len = resp.content_length();
        if let Some(len) = total_len {
            if len > max_bytes {
                return Err(format!(
                    "Аудиофайл слишком большой ({} МБ, лимит {} МБ)",
                    len / (1024 * 1024),
                    max_bytes / (1024 * 1024)
                ));
            }
        }

        let initial_cap = total_len
            .map(|l| (l as usize).min(4 * 1024 * 1024))
            .unwrap_or(256 * 1024);
        let shared = Arc::new((
            Mutex::new(StreamBufferState {
                data: Vec::with_capacity(initial_cap),
                total_len,
                eof: false,
                err: None,
                cancelled: false,
                last_progress: Instant::now(),
            }),
            Condvar::new(),
        ));
        let cancelled = Arc::new(AtomicBool::new(false));

        let shared_bg = Arc::clone(&shared);
        let gen_bg = Arc::clone(&play_gen);
        let probe_done_bg = Arc::clone(&probe_done);
        let cancelled_bg = Arc::clone(&cancelled);
        thread::spawn(move || {
            let mut chunk = [0u8; 16 * 1024];
            // Пишем кэш потоково во временный файл, чтобы не дублировать до 150 МБ в RAM при EOF
            let mut tmp_cache: Option<(PathBuf, PathBuf, PathBuf, fs::File)> =
                cache_target.and_then(|(cache_dir, cached_path)| {
                    let _ = fs::create_dir_all(&cache_dir);
                    let unique = format!(
                        "{}-{}-{}.stream.tmp",
                        cached_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("track"),
                        std::process::id(),
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_nanos())
                            .unwrap_or(0)
                    );
                    let tmp_path = cache_dir.join(unique);
                    fs::File::create(&tmp_path)
                        .ok()
                        .map(|f| (cache_dir, cached_path, tmp_path, f))
                });

            let cleanup_tmp = |tc: &mut Option<(PathBuf, PathBuf, PathBuf, fs::File)>| {
                if let Some((_, _, tmp_path, f)) = tc.take() {
                    drop(f);
                    let _ = fs::remove_file(&tmp_path);
                }
            };

            let stop_download_if_obsolete =
                |tc: &mut Option<(PathBuf, PathBuf, PathBuf, fs::File)>| -> bool {
                    if cancelled_bg.load(Ordering::Acquire) {
                        cleanup_tmp(tc);
                        if let Ok(mut st) = shared_bg.0.lock() {
                            st.cancelled = true;
                            shared_bg.1.notify_all();
                        }
                        return true;
                    }
                    if gen_bg.load(Ordering::Acquire) != generation {
                        cleanup_tmp(tc);
                        if let Ok(mut st) = shared_bg.0.lock() {
                            if probe_done_bg.load(Ordering::Acquire) {
                                // Трек уже играет (например, доигрывает 500мс кроссфейд):
                                // не рвём чтение ошибкой, а просто закрываем поток по EOF на уже скачанных байтах.
                                st.eof = true;
                            } else {
                                st.cancelled = true;
                            }
                            shared_bg.1.notify_all();
                        }
                        return true;
                    }
                    false
                };

            loop {
                if stop_download_if_obsolete(&mut tmp_cache) {
                    return;
                }
                match resp.read(&mut chunk) {
                    Ok(0) => {
                        if stop_download_if_obsolete(&mut tmp_cache) {
                            return;
                        }
                        let non_empty = if let Ok(mut st) = shared_bg.0.lock() {
                            st.eof = true;
                            st.total_len = Some(st.data.len() as u64);
                            shared_bg.1.notify_all();
                            !st.data.is_empty()
                        } else {
                            false
                        };
                        if non_empty {
                            if let Some((cache_dir, cached_path, tmp_path, mut f)) = tmp_cache.take() {
                                use std::io::Write;
                                if f.flush().is_ok() {
                                    drop(f);
                                    if !cached_path.exists() {
                                        if fs::rename(&tmp_path, &cached_path).is_err() {
                                            let _ = fs::remove_file(&tmp_path);
                                        }
                                    } else {
                                        let _ = fs::remove_file(&tmp_path);
                                    }
                                    prune_cache_dir(&cache_dir);
                                } else {
                                    drop(f);
                                    let _ = fs::remove_file(&tmp_path);
                                }
                            }
                        } else {
                            cleanup_tmp(&mut tmp_cache);
                        }
                        return;
                    }
                    Ok(n) => {
                        if stop_download_if_obsolete(&mut tmp_cache) {
                            return;
                        }
                        if let Some((_, _, _, ref mut f)) = tmp_cache {
                            use std::io::Write;
                            if f.write_all(&chunk[..n]).is_err() {
                                cleanup_tmp(&mut tmp_cache);
                            }
                        }
                        if let Ok(mut st) = shared_bg.0.lock() {
                            if (st.data.len() as u64) + (n as u64) > max_bytes {
                                cleanup_tmp(&mut tmp_cache);
                                st.err = Some(format!(
                                    "Превышен лимит размера аудиофайла ({} МБ)",
                                    max_bytes / (1024 * 1024)
                                ));
                                shared_bg.1.notify_all();
                                return;
                            }
                            st.data.extend_from_slice(&chunk[..n]);
                            if n > 0 {
                                st.last_progress = Instant::now();
                            }
                            shared_bg.1.notify_all();
                        } else {
                            cleanup_tmp(&mut tmp_cache);
                            return;
                        }
                    }
                    Err(e) => {
                        cleanup_tmp(&mut tmp_cache);
                        if !cancelled_bg.load(Ordering::Acquire)
                            && gen_bg.load(Ordering::Acquire) == generation
                        {
                            providers::rebuild_shared_http_client();
                        }
                        if let Ok(mut st) = shared_bg.0.lock() {
                            st.err = Some(format!("Ошибка чтения потока: {}", e));
                            shared_bg.1.notify_all();
                        }
                        return;
                    }
                }
            }
        });

        Ok(Self {
            shared,
            pos: 0,
            play_gen,
            generation,
            probe_done,
            cancelled,
        })
    }

    #[cfg(test)]
    fn from_buffer_for_test(
        data: Vec<u8>,
        eof: bool,
        play_gen: Arc<AtomicU64>,
        generation: u64,
        probe_done: Arc<AtomicBool>,
    ) -> Self {
        let total_len = if eof { Some(data.len() as u64) } else { None };
        let shared = Arc::new((
            Mutex::new(StreamBufferState {
                data,
                total_len,
                eof,
                err: None,
                cancelled: false,
                last_progress: Instant::now(),
            }),
            Condvar::new(),
        ));
        Self {
            shared,
            pos: 0,
            play_gen,
            generation,
            probe_done,
            cancelled: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Read for ProgressiveHttpReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut st = self
            .shared
            .0
            .lock()
            .map_err(|_| io::Error::new(io::ErrorKind::Other, "stream lock poisoned"))?;
        loop {
            let probe_done = self.probe_done.load(Ordering::Acquire);
            let superseded = self.play_gen.load(Ordering::Acquire) != self.generation;
            // КРИТИЧНО: НИКОГДА не возвращать io::ErrorKind::Interrupted!
            // symphonia::core::io::MediaSourceStream считает Interrupted сигналом EINTR
            // и бесконечно крутит read() в tight-loop на 100% CPU, вешая cpal_wasapi_out намертво.
            if st.cancelled || (!probe_done && superseded) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "cancelled"));
            }
            if let Some(ref err) = st.err {
                return Err(io::Error::new(io::ErrorKind::Other, err.clone()));
            }
            let pos = self.pos as usize;
            if pos < st.data.len() {
                let avail = st.data.len() - pos;
                let to_copy = buf.len().min(avail);
                buf[..to_copy].copy_from_slice(&st.data[pos..pos + to_copy]);
                self.pos += to_copy as u64;
                return Ok(to_copy);
            }
            if st.eof || (probe_done && superseded) {
                // Если трек уже заменён новым (кроссфейд) и буфер закончился — завершаем поток по EOF без ожидания сети.
                return Ok(0);
            }
            // Во время инициализации декодера symphonia проверяет ID3v1-тег в самом конце MP3 (последние ~8 КБ).
            // Пропускаем tail-чтение только для не-MP4 контейнеров (у M4A/MP4 атом moov может лежать в конце файла).
            if !probe_done {
                let is_mp4 = st.data.len() >= 8 && &st.data[4..8] == b"ftyp";
                if !is_mp4 {
                    if let Some(total) = st.total_len {
                        if total > 16 * 1024 && self.pos >= total.saturating_sub(8192) {
                            return Ok(0);
                        }
                    }
                }
            }
            let stall_limit = Duration::from_secs(if !probe_done { 12 } else { 20 });
            if st.last_progress.elapsed() > stall_limit {
                st.err = Some("Таймаут загрузки аудиопотока".to_string());
                st.cancelled = true;
                self.cancelled.store(true, Ordering::Release);
                self.shared.1.notify_all();
                return Err(io::Error::new(io::ErrorKind::TimedOut, "stream stalled"));
            }
            let (next_st, _) = self
                .shared
                .1
                .wait_timeout(st, Duration::from_millis(50))
                .map_err(|_| io::Error::new(io::ErrorKind::Other, "stream condvar poisoned"))?;
            st = next_st;
        }
    }
}

impl Seek for ProgressiveHttpReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(p) => p,
            SeekFrom::Current(d) => (self.pos as i128 + d as i128).max(0) as u64,
            SeekFrom::End(d) => {
                let mut st = self
                    .shared
                    .0
                    .lock()
                    .map_err(|_| io::Error::new(io::ErrorKind::Other, "stream lock poisoned"))?;
                if !self.probe_done.load(Ordering::Acquire) && st.total_len.is_none() && !st.eof {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "unknown length during probe",
                    ));
                }
                let total = loop {
                    let probe_done = self.probe_done.load(Ordering::Acquire);
                    let superseded = self.play_gen.load(Ordering::Acquire) != self.generation;
                    if st.cancelled || (!probe_done && superseded) {
                        return Err(io::Error::new(
                            io::ErrorKind::ConnectionAborted,
                            "cancelled",
                        ));
                    }
                    if let Some(ref err) = st.err {
                        return Err(io::Error::new(io::ErrorKind::Other, err.clone()));
                    }
                    if let Some(len) = st.total_len {
                        break len;
                    }
                    if st.eof || (probe_done && superseded) {
                        break st.data.len() as u64;
                    }
                    let stall_limit = Duration::from_secs(if !probe_done { 12 } else { 20 });
                    if st.last_progress.elapsed() > stall_limit {
                        st.err = Some("Таймаут загрузки аудиопотока".to_string());
                        st.cancelled = true;
                        self.cancelled.store(true, Ordering::Release);
                        self.shared.1.notify_all();
                        return Err(io::Error::new(io::ErrorKind::TimedOut, "stream stalled"));
                    }
                    let (next_st, _) = self
                        .shared
                        .1
                        .wait_timeout(st, Duration::from_millis(50))
                        .map_err(|_| {
                            io::Error::new(io::ErrorKind::Other, "stream condvar poisoned")
                        })?;
                    st = next_st;
                };
                (total as i128 + d as i128).max(0) as u64
            }
        };
        self.pos = next;
        Ok(next)
    }
}

fn read_response_bounded(
    resp: reqwest::blocking::Response,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    if let Some(len) = resp.content_length() {
        if len > max_bytes {
            return Err(format!(
                "Аудиофайл слишком большой ({} МБ, лимит {} МБ)",
                len / (1024 * 1024),
                max_bytes / (1024 * 1024)
            ));
        }
    }
    let cap = resp
        .content_length()
        .map(|l| (l as usize).min(4 * 1024 * 1024))
        .unwrap_or(256 * 1024);
    let mut buf = Vec::with_capacity(cap);
    let mut limited = resp.take(max_bytes + 1);
    limited
        .read_to_end(&mut buf)
        .map_err(|e| format!("Ошибка чтения аудиопотока: {}", e))?;
    if (buf.len() as u64) > max_bytes {
        return Err(format!(
            "Аудиопоток превысил лимит {} МБ",
            max_bytes / (1024 * 1024)
        ));
    }
    Ok(buf)
}

pub fn set_max_cache_mb(mb: u64) {
    let clamped = mb.clamp(100, 10240);
    MAX_CACHE_BYTES_LIMIT.store(clamped * 1024 * 1024, Ordering::Relaxed);
}

pub fn get_max_cache_mb() -> u64 {
    MAX_CACHE_BYTES_LIMIT.load(Ordering::Relaxed) / (1024 * 1024)
}

pub fn set_loudness_norm(enabled: bool) {
    LOUDNESS_NORM_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn get_loudness_norm() -> bool {
    LOUDNESS_NORM_ENABLED.load(Ordering::Relaxed)
}

trait ReadSeek: Read + Seek + Send + Sync {}
impl<T: Read + Seek + Send + Sync> ReadSeek for T {}

pub const EQ_BANDS: usize = 10;
const EQ_FREQS: [f32; EQ_BANDS] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
const EQ_Q: f32 = 1.4;

/// Converts persisted EQ gains (10-band or legacy 5-band) into 10-band gains.
pub fn migrate_eq_gains(raw: &[f32]) -> Option<[f32; EQ_BANDS]> {
    let clean = |v: f32| if v.is_finite() { v.clamp(-12.0, 12.0) } else { 0.0 };
    if raw.len() == EQ_BANDS {
        let mut out = [0.0_f32; EQ_BANDS];
        for (dst, &src) in out.iter_mut().zip(raw.iter()) {
            *dst = clean(src);
        }
        Some(out)
    } else if raw.len() == 5 {
        let g0 = clean(raw[0]);
        let g1 = clean(raw[1]);
        let g2 = clean(raw[2]);
        let g3 = clean(raw[3]);
        let g4 = clean(raw[4]);
        Some([
            g0,
            g0,
            (g0 + g1) * 0.5,
            g1,
            (g1 + g2) * 0.5,
            g2,
            (g2 + g3) * 0.5,
            g3,
            (g3 + g4) * 0.5,
            g4,
        ])
    } else {
        None
    }
}

#[derive(Clone, Copy)]
struct BiquadCoeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl BiquadCoeffs {
    /// Рассчитывает коэффициенты параметрического peaking-фильтра (Audio EQ Cookbook)
    fn peaking(sample_rate: f32, freq: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.05 || sample_rate <= 0.0 {
            return Self {
                b0: 1.0,
                b1: 0.0,
                b2: 0.0,
                a1: 0.0,
                a2: 0.0,
            };
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq.min(sample_rate * 0.45)) / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q);

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct BiquadState {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl BiquadState {
    #[inline]
    fn process(&mut self, x: f32, c: &BiquadCoeffs) -> f32 {
        let y = c.b0 * x + c.b1 * self.x1 + c.b2 * self.x2 - c.a1 * self.y1 - c.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

struct EqualizerSource<S> {
    inner: S,
    gains_db: Arc<Mutex<[f32; EQ_BANDS]>>,
    target_gains: [f32; EQ_BANDS],
    cached_gains: [f32; EQ_BANDS],
    coeffs: [BiquadCoeffs; EQ_BANDS],
    states: Vec<[BiquadState; EQ_BANDS]>,
    was_eq_active: bool,
    is_primary: Arc<AtomicBool>,
    channel_idx: usize,
    sample_counter: u32,
    local_level: f32,
    sample_rate: u32,
    channels: u16,
    norm_rms: f32,
    norm_gain: f32,
}

impl<S> EqualizerSource<S>
where
    S: Source<Item = i16>,
{
    fn new(inner: S, gains_db: Arc<Mutex<[f32; EQ_BANDS]>>) -> Self {
        let sample_rate = inner.sample_rate().max(8000);
        let channels = inner.channels().max(1);
        let initial_gains = gains_db.lock().map(|g| *g).unwrap_or([0.0; EQ_BANDS]);
        let coeffs = Self::compute_coeffs(sample_rate as f32, &initial_gains);
        let was_eq_active = initial_gains.iter().any(|g| g.abs() >= 0.05);

        Self {
            inner,
            gains_db,
            target_gains: initial_gains,
            cached_gains: initial_gains,
            coeffs,
            states: vec![[BiquadState::default(); EQ_BANDS]; channels as usize],
            was_eq_active,
            is_primary: Arc::new(AtomicBool::new(true)),
            channel_idx: 0,
            sample_counter: 0,
            local_level: 0.0,
            sample_rate,
            channels,
            norm_rms: 0.04,
            norm_gain: 1.0,
        }
    }

    fn primary_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.is_primary)
    }

    #[inline]
    fn soft_clip(x: f32) -> f32 {
        let ax = x.abs();
        if ax <= 0.85 {
            x
        } else {
            let excess = (ax - 0.85) / 0.15;
            x.signum() * (0.85 + 0.15 * excess.tanh())
        }
    }

    fn compute_coeffs(sr: f32, gains: &[f32; EQ_BANDS]) -> [BiquadCoeffs; EQ_BANDS] {
        std::array::from_fn(|i| BiquadCoeffs::peaking(sr, EQ_FREQS[i], EQ_Q, gains[i]))
    }
}

impl<S> Iterator for EqualizerSource<S>
where
    S: Source<Item = i16>,
{
    type Item = i16;

    fn next(&mut self) -> Option<Self::Item> {
        let raw = self.inner.next()?;

        if self.channel_idx == 0 && (self.sample_counter & 0xFF == 0) {
            if let Ok(g) = self.gains_db.try_lock() {
                self.target_gains = *g;
            }
            let mut moved = false;
            const MAX_SLEW_STEP_DB: f32 = 0.35;
            for i in 0..EQ_BANDS {
                let diff = self.target_gains[i] - self.cached_gains[i];
                if diff.abs() > 1e-4 {
                    let step = diff.clamp(-MAX_SLEW_STEP_DB, MAX_SLEW_STEP_DB);
                    self.cached_gains[i] += step;
                    if (self.target_gains[i] - self.cached_gains[i]).abs() <= 1e-4 {
                        self.cached_gains[i] = self.target_gains[i];
                    }
                    moved = true;
                }
            }
            if moved {
                self.coeffs = Self::compute_coeffs(self.sample_rate as f32, &self.cached_gains);
            }
        }

        let ch = self.channel_idx;
        self.channel_idx = (self.channel_idx + 1) % (self.channels as usize);

        let abs_val = (raw as f32).abs() / 32768.0;
        self.local_level = if abs_val > self.local_level {
            self.local_level * 0.85 + abs_val * 0.15
        } else {
            self.local_level * 0.9992 + abs_val * 0.0008
        };
        // Обновляем атомарный уровень раз в 64 сэмпла, только если этот sink активный (не затухает в crossfade)
        self.sample_counter = self.sample_counter.wrapping_add(1);
        if self.sample_counter & 63 == 0 && self.is_primary.load(Ordering::Relaxed) {
            CURRENT_AUDIO_LEVEL.store(self.local_level.to_bits(), Ordering::Relaxed);
        }

        let eq_active = self.cached_gains.iter().any(|g| g.abs() >= 0.05);
        if eq_active && !self.was_eq_active {
            for ch_state in &mut self.states {
                *ch_state = [BiquadState::default(); EQ_BANDS];
            }
        }
        self.was_eq_active = eq_active;

        let norm_active = LOUDNESS_NORM_ENABLED.load(Ordering::Relaxed);
        if !eq_active && !norm_active {
            return Some(raw);
        }

        if ch >= self.states.len() {
            self.states.resize(ch + 1, [BiquadState::default(); EQ_BANDS]);
        }

        let mut sample = raw as f32 / 32768.0;
        if eq_active {
            // Автоматический headroom preamp для предотвращения клиппинга при положительном усилении полос
            let max_pos_gain_db = self
                .cached_gains
                .iter()
                .copied()
                .fold(0.0_f32, f32::max);
            if max_pos_gain_db > 0.05 {
                let preamp = 10.0_f32.powf((-max_pos_gain_db * 0.45) / 20.0);
                sample *= preamp;
            }
            for band in 0..EQ_BANDS {
                sample = self.states[ch][band].process(sample, &self.coeffs[band]);
            }
        }
        if norm_active {
            // Медленные временные константы (RMS tau ~2.5s, gain tau ~1.2s) + silence gate (<0.0056) без пампинга
            let sr_total = (self.sample_rate.max(8000) as f32) * (self.channels.max(1) as f32);
            let rms_alpha = (1.0 / (2.5 * sr_total)).clamp(1e-6, 0.01);
            let gain_alpha = (1.0 / (1.2 * sr_total)).clamp(1e-6, 0.02);
            self.norm_rms = self.norm_rms * (1.0 - rms_alpha) + (sample * sample) * rms_alpha;
            let rms = self.norm_rms.sqrt();
            if rms >= 0.0056 {
                let target_gain = (0.18 / rms.max(0.035)).clamp(0.45, 1.85);
                self.norm_gain = self.norm_gain * (1.0 - gain_alpha) + target_gain * gain_alpha;
            }
            sample *= self.norm_gain;
        }

        let out = (Self::soft_clip(sample) * 32767.0).clamp(-32768.0, 32767.0) as i16;
        Some(out)
    }
}

impl<S> Source for EqualizerSource<S>
where
    S: Source<Item = i16>,
{
    fn current_frame_len(&self) -> Option<usize> {
        self.inner.current_frame_len()
    }

    fn channels(&self) -> u16 {
        self.inner.channels()
    }

    fn sample_rate(&self) -> u32 {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        for ch_state in &mut self.states {
            *ch_state = [BiquadState::default(); EQ_BANDS];
        }
        self.channel_idx = 0;
        self.norm_rms = 0.04;
        self.norm_gain = 1.0;
        self.local_level = 0.0;
        self.inner.try_seek(pos)
    }
}

fn cache_key_path(cache_dir: &Path, source_key: &str) -> PathBuf {
    let digest = format!("{:x}", md5::compute(source_key.as_bytes()));
    cache_dir.join(format!("{}.audio", digest))
}

fn touch_file(path: &Path) {
    if let Ok(f) = fs::OpenOptions::new().write(true).open(path) {
        let _ = f.set_modified(SystemTime::now());
    }
}

fn save_to_cache_lru(cache_dir: &Path, key_path: &Path, bytes: &[u8]) {
    if fs::create_dir_all(cache_dir).is_err() {
        return;
    }
    if key_path.exists() {
        touch_file(key_path);
        return;
    }
    let nonce = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = key_path.with_extension(format!("tmp.{}.{}", std::process::id(), nonce));
    if let Ok(mut f) = File::create(&tmp_path) {
        if f.write_all(bytes).is_ok() && f.flush().is_ok() {
            drop(f);
            if fs::rename(&tmp_path, key_path).is_err() {
                let _ = fs::remove_file(&tmp_path);
            }
        } else {
            let _ = fs::remove_file(&tmp_path);
            return;
        }
    }
    prune_cache_dir(cache_dir);
}

fn prune_cache_dir(cache_dir: &Path) {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if file_name.ends_with(".tmp") || file_name.contains(".tmp.") {
            // Удаляем только зависшие временные файлы старше 5 минут, не трогая активные загрузки
            let is_stale = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .map(|age| age > Duration::from_secs(300))
                .unwrap_or(false);
            if is_stale {
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("audio") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            let size = meta.len();
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total = total.saturating_add(size);
            files.push((path, size, modified));
        }
    }

    let limit_bytes = MAX_CACHE_BYTES_LIMIT.load(Ordering::Relaxed);
    if total <= limit_bytes {
        return;
    }

    files.sort_by_key(|item| item.2);
    for (path, size, _) in files {
        if total <= limit_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

pub fn prune_cache(cache_dir: &Path) {
    prune_cache_dir(cache_dir);
}

pub fn get_cache_size_bytes(cache_dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| e.path().extension().and_then(|ext| ext.to_str()) == Some("audio"))
        .filter_map(|e| e.metadata().ok())
        .map(|m| m.len())
        .sum()
}

pub fn clear_cache_dir(cache_dir: &Path) -> Result<(), String> {
    if !cache_dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(cache_dir).map_err(|e| e.to_string())?.flatten() {
        let p = entry.path();
        if p.is_file() {
            let _ = fs::remove_file(p);
        }
    }
    Ok(())
}

enum AudioCommand {
    LoadDecoded {
        generation: u64,
        source: Box<EqualizerSource<Decoder<Box<dyn ReadSeek>>>>,
        allow_crossfade: bool,
        reply: Sender<Result<bool, String>>,
    },
    RestoreOnNewDevice {
        generation: u64,
        source: Box<EqualizerSource<Decoder<Box<dyn ReadSeek>>>>,
        seek_pos: Duration,
        was_paused: bool,
    },
    RebindFailed(u64),
    OutputDeviceChanged(Option<String>),
    FadeStep(u64),
    PrepareDuck,
    RestoreVolume,
    StopForNewPlay,
    Pause,
    Resume,
    Seek(u64),
    SeekMs(u64),
    SetVolume(f32),
    SetMuted(bool),
    Shutdown,
}

#[derive(Clone)]
pub struct PrefetchHandle {
    cache_dir: PathBuf,
    in_flight_prefetch: Arc<(Mutex<HashSet<String>>, Condvar)>,
}

impl PrefetchHandle {
    pub fn prefetch_blocking(&self, path: &str, ym_token: Option<&str>) {
        let is_remote = path.starts_with("ym://")
            || path.starts_with("sc://")
            || path.starts_with("sp://")
            || path.starts_with("http://")
            || path.starts_with("https://");
        if !is_remote {
            return;
        }
        let cached_path = cache_key_path(&self.cache_dir, path);
        if cached_path.exists() {
            return;
        }
        if let Ok(mut set) = self.in_flight_prefetch.0.lock() {
            if !set.insert(path.to_string()) {
                return;
            }
        } else {
            return;
        }

        struct PrefetchGuard {
            pair: Arc<(Mutex<HashSet<String>>, Condvar)>,
            key: String,
        }
        impl Drop for PrefetchGuard {
            fn drop(&mut self) {
                if let Ok(mut s) = self.pair.0.lock() {
                    s.remove(&self.key);
                }
                self.pair.1.notify_all();
            }
        }
        let _cleanup = PrefetchGuard {
            pair: Arc::clone(&self.in_flight_prefetch),
            key: path.to_string(),
        };

        if path.starts_with("sc://") {
            if let Ok(bytes) = crate::importer::download_soundcloud_audio_bytes(path) {
                if !bytes.is_empty() {
                    save_to_cache_lru(&self.cache_dir, &cached_path, &bytes);
                }
            }
            return;
        }
        if path.starts_with("sp://") {
            if let Ok(bytes) = crate::importer::download_spotify_catalog_audio_bytes(
                path,
                ym_token,
                None,
            ) {
                if !bytes.is_empty() {
                    save_to_cache_lru(&self.cache_dir, &cached_path, &bytes);
                }
            }
            return;
        }

        let resolved = if path.starts_with("ym://") {
            let Some(token) = ym_token.filter(|t| !t.trim().is_empty()) else {
                return;
            };
            match providers::resolve_yandex_stream_url(token, path) {
                Ok(u) => u,
                Err(_) => return,
            }
        } else {
            path.to_string()
        };

        if resolved.starts_with("http://") || resolved.starts_with("https://") {
            match providers::stream_http_client()
                .get(&resolved)
                .header("Accept-Encoding", "identity")
                .send()
            {
                Ok(resp) => {
                    if matches!(resp.status().as_u16(), 401 | 403 | 404 | 410) && path.starts_with("ym://") {
                        providers::invalidate_yandex_stream_url(path);
                        return;
                    }
                    if let Ok(ok_resp) = resp.error_for_status() {
                        if let Ok(bytes) = read_response_bounded(ok_resp, MAX_REMOTE_AUDIO_BYTES) {
                            if !bytes.is_empty() {
                                save_to_cache_lru(&self.cache_dir, &cached_path, &bytes);
                            }
                        }
                    }
                }
                Err(e) => {
                    if e.is_timeout() || e.is_connect() || e.is_request() {
                        providers::rebuild_shared_http_client();
                    }
                }
            }
        }
    }
}

pub struct AudioPlayer {
    tx: Sender<AudioCommand>,
    eq_gains: Arc<Mutex<[f32; EQ_BANDS]>>,
    crossfade_ms: Arc<AtomicU32>,
    play_generation: Arc<AtomicU64>,
    cache_dir: PathBuf,
    in_flight_prefetch: Arc<(Mutex<HashSet<String>>, Condvar)>,
    status_snapshot: Arc<RwLock<PlaybackStatus>>,
    is_muted_atomic: Arc<AtomicBool>,
    watcher_shutdown: Arc<AtomicBool>,
    active_source: Arc<Mutex<Option<ActiveTrackSource>>>,
}

impl AudioPlayer {
    pub fn new(cache_dir: PathBuf) -> Result<Self, String> {
        let _ = fs::create_dir_all(&cache_dir);
        let (cmd_tx, cmd_rx) = mpsc::channel::<AudioCommand>();
        let eq_gains = Arc::new(Mutex::new([0.0_f32; EQ_BANDS]));
        let crossfade_ms = Arc::new(AtomicU32::new(500));
        let play_generation = Arc::new(AtomicU64::new(0));
        let in_flight_prefetch = Arc::new((Mutex::new(HashSet::new()), Condvar::new()));
        let status_snapshot = Arc::new(RwLock::new(PlaybackStatus::default()));
        let is_muted_atomic = Arc::new(AtomicBool::new(false));
        let watcher_shutdown = Arc::new(AtomicBool::new(false));
        let latest_default_device: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));

        // Выносим опрос WASAPI default_output_device() в отдельный низкоприоритетный фоновый поток (каждые 1.5с),
        // чтобы полностью убрать 15-80мс COM/WASAPI задержки из цикла аудиокоманд!
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            let dev_tx = cmd_tx.clone();
            let dev_shutdown = Arc::clone(&watcher_shutdown);
            let dev_latest = Arc::clone(&latest_default_device);
            thread::spawn(move || {
                let mut prev = current_default_output_device_name();
                if let Ok(mut g) = dev_latest.lock() {
                    *g = prev.clone();
                }
                while !dev_shutdown.load(Ordering::Acquire) {
                    for _ in 0..15 {
                        if dev_shutdown.load(Ordering::Acquire) {
                            return;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    let cur = current_default_output_device_name();
                    if cur != prev {
                        prev = cur.clone();
                        if let Ok(mut g) = dev_latest.lock() {
                            *g = cur.clone();
                        }
                        if dev_tx.send(AudioCommand::OutputDeviceChanged(cur)).is_err() {
                            return;
                        }
                    }
                }
            });
        }

        let play_gen_thread = Arc::clone(&play_generation);
        let crossfade_thread = Arc::clone(&crossfade_ms);
        let status_snapshot_thread = Arc::clone(&status_snapshot);
        let latest_dev_thread = Arc::clone(&latest_default_device);
        let active_source = Arc::new(Mutex::new(None::<ActiveTrackSource>));
        let active_source_thread = Arc::clone(&active_source);
        let eq_gains_thread = Arc::clone(&eq_gains);
        let cache_dir_thread = cache_dir.clone();
        let in_flight_thread = Arc::clone(&in_flight_prefetch);
        let cmd_tx_fade = cmd_tx.clone();

        thread::spawn(move || {
            let mut _stream_guard: Option<OutputStream> = None;
            let mut stream_handle: Option<OutputStreamHandle> = None;
            let mut active_device_name: Option<String> = None;
            let mut last_stall_check = Instant::now();
            let mut last_pos_watch: Option<(Duration, Instant)> = None;
            let mut rebinding_until: Option<(u64, Instant)> = None;
            let mut pending_rebind_pos: Option<Duration> = None;

            let mut sink: Option<Sink> = None;
            let mut primary_level_flag: Option<Arc<AtomicBool>> = None;
            let mut volume: f32 = 0.75;
            let mut is_muted = false;
            let mut has_started = false;
            let mut fade_in_started: Option<(u64, Instant, u32)> = None;
            let fade_cancel = Arc::new(AtomicBool::new(false));

            let publish_status = |sink_ref: &Option<Sink>,
                                  rebinding_ref: &mut Option<(u64, Instant)>,
                                  pending_pos_ref: &mut Option<Duration>,
                                  has_started_val: bool,
                                  volume_val: f32,
                                  is_muted_val: bool| {
                let cur_gen = play_gen_thread.load(Ordering::Acquire);
                let is_rebinding = match *rebinding_ref {
                    Some((r_gen, until)) if r_gen == cur_gen && Instant::now() < until => true,
                    Some(_) => {
                        *rebinding_ref = None;
                        *pending_pos_ref = None;
                        false
                    }
                    None => false,
                };
                let status = if is_rebinding && sink_ref.is_none() {
                    let pos = pending_pos_ref.unwrap_or(Duration::ZERO);
                    PlaybackStatus {
                        is_playing: true,
                        position_sec: pos.as_secs(),
                        position_ms: pos.as_millis() as u64,
                        volume: volume_val,
                        is_muted: is_muted_val,
                        is_finished: false,
                        audio_level: 0.0,
                        has_loaded_source: true,
                    }
                } else {
                    match sink_ref {
                        Some(s) => {
                            let empty = s.empty();
                            let paused = s.is_paused();
                            let pos = s.get_pos();
                            PlaybackStatus {
                                is_playing: !empty && !paused,
                                position_sec: pos.as_secs(),
                                position_ms: pos.as_millis() as u64,
                                volume: volume_val,
                                is_muted: is_muted_val,
                                is_finished: has_started_val && empty,
                                audio_level: if !empty && !paused {
                                    f32::from_bits(CURRENT_AUDIO_LEVEL.load(Ordering::Relaxed))
                                } else {
                                    0.0
                                },
                                has_loaded_source: true,
                            }
                        }
                        None => PlaybackStatus {
                            is_playing: false,
                            position_sec: 0,
                            position_ms: 0,
                            volume: volume_val,
                            is_muted: is_muted_val,
                            is_finished: false,
                            audio_level: 0.0,
                            has_loaded_source: false,
                        },
                    }
                };
                if let Ok(mut st) = status_snapshot_thread.write() {
                    *st = status;
                }
            };

            // Вспомогательная процедура: пересоздать OutputStream на новом устройстве и бесшовно продолжить трек
            let trigger_rebind = |sink_opt: &mut Option<Sink>,
                                  primary_flag_opt: &mut Option<Arc<AtomicBool>>,
                                  stream_guard: &mut Option<OutputStream>,
                                  handle_opt: &mut Option<OutputStreamHandle>,
                                  active_dev: &mut Option<String>,
                                  has_started_flag: &mut bool,
                                  rebinding_flag: &mut Option<(u64, Instant)>,
                                  pending_pos: &mut Option<Duration>,
                                  last_watch: &mut Option<(Duration, Instant)>,
                                  force_resume: bool| {
                let saved_state = sink_opt.as_ref().and_then(|s| {
                    if !s.empty() {
                        Some((s.get_pos(), if force_resume { false } else { s.is_paused() }))
                    } else {
                        None
                    }
                });

                if let Some(old_flag) = primary_flag_opt.take() {
                    old_flag.store(false, Ordering::Release);
                }
                if let Some(old_s) = sink_opt.take() {
                    old_s.stop();
                }
                // Полностью освобождаем старый WASAPI-поток до открытия нового устройства
                *handle_opt = None;
                *stream_guard = None;
                *active_dev = None;
                *last_watch = None;

                if let Some((saved_pos, was_paused)) = saved_state {
                    let track_info = active_source_thread
                        .lock()
                        .ok()
                        .and_then(|g| g.clone());
                    if let Some((s, h, dev_name)) = open_default_output_stream() {
                        *stream_guard = Some(s);
                        *handle_opt = Some(h);
                        *active_dev = dev_name;
                    }
                    if let Some(info) = track_info {
                        let gen_id = play_gen_thread.load(Ordering::Acquire);
                        *has_started_flag = false;
                        *rebinding_flag = Some((gen_id, Instant::now() + Duration::from_secs(20)));
                        *pending_pos = Some(saved_pos);
                        let tx_bg = cmd_tx_fade.clone();
                        let cache_bg = cache_dir_thread.clone();
                        let in_flight_bg = Arc::clone(&in_flight_thread);
                        let play_gen_bg = Arc::clone(&play_gen_thread);
                        let eq_bg = Arc::clone(&eq_gains_thread);
                        thread::spawn(move || {
                            match decode_track_source(
                                &info.path,
                                info.ym_token.as_deref(),
                                info.fallback_meta.as_ref(),
                                &cache_bg,
                                &in_flight_bg,
                                &play_gen_bg,
                                gen_id,
                                eq_bg,
                            ) {
                                Ok(eq_src) => {
                                    let _ = tx_bg.send(AudioCommand::RestoreOnNewDevice {
                                        generation: gen_id,
                                        source: Box::new(eq_src),
                                        seek_pos: saved_pos,
                                        was_paused,
                                    });
                                }
                                Err(_) => {
                                    let _ = tx_bg.send(AudioCommand::RebindFailed(gen_id));
                                }
                            }
                        });
                    }
                }
            };

            let mut pending_cmd: Option<AudioCommand> = None;

            loop {
                let tick_timeout = if sink.is_some() || rebinding_until.is_some() {
                    Duration::from_millis(16)
                } else {
                    Duration::from_millis(60)
                };

                let cmd_opt = if let Some(pending) = pending_cmd.take() {
                    Some(pending)
                } else {
                    match cmd_rx.recv_timeout(tick_timeout) {
                        Ok(cmd) => Some(cmd),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                };

                // Проверка зависания аудиопотока (без COM/WASAPI вызовов — только чтение позиции Sink)
                #[cfg(not(target_os = "ios"))]
                if last_stall_check.elapsed() >= Duration::from_millis(1100) {
                    last_stall_check = Instant::now();
                    let cur_gen = play_gen_thread.load(Ordering::Acquire);
                    let is_rebinding = rebinding_until
                        .map(|(r_gen, until)| r_gen == cur_gen && Instant::now() < until)
                        .unwrap_or(false);
                    if !is_rebinding && stream_handle.is_some() {
                        let mut stalled = false;
                        let mut remote_stalled = false;
                        if let Some(ref s) = sink {
                            if !s.empty() && !s.is_paused() {
                                let pos = s.get_pos();
                                match last_pos_watch {
                                    Some((prev_pos, prev_at)) => {
                                        if pos > prev_pos {
                                            last_pos_watch = Some((pos, Instant::now()));
                                        } else if prev_at.elapsed() >= Duration::from_millis(2400) {
                                            let is_cached_or_local = active_source_thread
                                                .lock()
                                                .ok()
                                                .and_then(|g| g.as_ref().map(|i| i.path.clone()))
                                                .map(|p| {
                                                    let is_rem = p.starts_with("ym://")
                                                        || p.starts_with("sc://")
                                                        || p.starts_with("sp://")
                                                        || p.starts_with("http://")
                                                        || p.starts_with("https://");
                                                    !is_rem || cache_key_path(&cache_dir_thread, &p).exists()
                                                })
                                                .unwrap_or(false);
                                            let cur_dev = latest_dev_thread.lock().ok().and_then(|g| g.clone());
                                            #[cfg(target_os = "android")]
                                            let android_stalled = true;
                                            #[cfg(not(target_os = "android"))]
                                            let android_stalled = false;
                                            if !is_cached_or_local && prev_at.elapsed() >= Duration::from_secs(8) {
                                                remote_stalled = true;
                                            }
                                            if is_cached_or_local
                                                || cur_dev != active_device_name
                                                || android_stalled
                                                || remote_stalled
                                            {
                                                stalled = true;
                                            }
                                        }
                                    }
                                    None => {
                                        last_pos_watch = Some((pos, Instant::now()));
                                    }
                                }
                            } else {
                                last_pos_watch = None;
                            }
                        } else {
                            last_pos_watch = None;
                        }

                        if stalled {
                            if remote_stalled {
                                providers::rebuild_shared_http_client();
                            }
                            fade_cancel.store(true, Ordering::Release);
                            fade_in_started = None;
                            trigger_rebind(
                                &mut sink,
                                &mut primary_level_flag,
                                &mut _stream_guard,
                                &mut stream_handle,
                                &mut active_device_name,
                                &mut has_started,
                                &mut rebinding_until,
                                &mut pending_rebind_pos,
                                &mut last_pos_watch,
                                false,
                            );
                        }
                    }
                }

                let Some(cmd) = cmd_opt else {
                    publish_status(
                        &sink,
                        &mut rebinding_until,
                        &mut pending_rebind_pos,
                        has_started,
                        volume,
                        is_muted,
                    );
                    continue;
                };

                match cmd {
                    AudioCommand::OutputDeviceChanged(new_dev) => {
                        let cur_gen = play_gen_thread.load(Ordering::Acquire);
                        let is_rebinding = rebinding_until
                            .map(|(r_gen, until)| r_gen == cur_gen && Instant::now() < until)
                            .unwrap_or(false);
                        if !is_rebinding
                            && stream_handle.is_some()
                            && new_dev.is_some()
                            && new_dev != active_device_name
                        {
                            fade_cancel.store(true, Ordering::Release);
                            fade_in_started = None;
                            trigger_rebind(
                                &mut sink,
                                &mut primary_level_flag,
                                &mut _stream_guard,
                                &mut stream_handle,
                                &mut active_device_name,
                                &mut has_started,
                                &mut rebinding_until,
                                &mut pending_rebind_pos,
                                &mut last_pos_watch,
                                false,
                            );
                        }
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::PrepareDuck => {
                        if let Some(ref s) = sink {
                            if !s.empty() && !s.is_paused() && !is_muted {
                                s.set_volume(effective_sink_volume(volume, false) * 0.45);
                            }
                        }
                    }
                    AudioCommand::RestoreVolume => {
                        if fade_in_started.is_none() {
                            if let Some(ref s) = sink {
                                if !s.empty() && !s.is_paused() {
                                    s.set_volume(effective_sink_volume(volume, is_muted));
                                }
                            }
                        }
                    }
                    AudioCommand::StopForNewPlay => {
                        fade_cancel.store(true, Ordering::Release);
                        if let Some(old_flag) = primary_level_flag.take() {
                            old_flag.store(false, Ordering::Release);
                        }
                        if let Some(old_sink) = sink.take() {
                            old_sink.stop();
                        }
                        fade_in_started = None;
                        has_started = false;
                        rebinding_until = None;
                        pending_rebind_pos = None;
                        last_pos_watch = None;
                        CURRENT_AUDIO_LEVEL.store(0.0_f32.to_bits(), Ordering::Relaxed);
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::LoadDecoded {
                        generation,
                        source,
                        allow_crossfade,
                        reply,
                    } => {
                        if generation != play_gen_thread.load(Ordering::Acquire) {
                            if fade_in_started.is_none() {
                                if let Some(ref s) = sink {
                                    if !s.empty() && !s.is_paused() {
                                        s.set_volume(effective_sink_volume(volume, is_muted));
                                    }
                                }
                            }
                            let _ = reply.send(Ok(false));
                            continue;
                        }

                        let cf_ms = if allow_crossfade {
                            crossfade_thread.load(Ordering::Relaxed)
                        } else {
                            0
                        };
                        let target_vol = effective_sink_volume(volume, is_muted);
                        fade_cancel.store(false, Ordering::Release);

                        // Отключаем запись CURRENT_AUDIO_LEVEL у старого затухающего sink
                        if let Some(old_flag) = primary_level_flag.take() {
                            old_flag.store(false, Ordering::Release);
                        }

                        // Если включён crossfade и старый трек играет — быстро и плавно затухаем его в фоне
                        if let Some(old_sink) = sink.take() {
                            if cf_ms > 0 && !old_sink.empty() && !old_sink.is_paused() && target_vol > 0.01 {
                                let fade_steps = (cf_ms / 20).max(4);
                                let step_dur = Duration::from_millis(20);
                                let start_vol = old_sink.volume().min(target_vol);
                                let gen_cancel = Arc::clone(&play_gen_thread);
                                let cancel_flag = Arc::clone(&fade_cancel);
                                thread::spawn(move || {
                                    for i in 1..=fade_steps {
                                        if cancel_flag.load(Ordering::Acquire)
                                            || gen_cancel.load(Ordering::Acquire) != generation
                                        {
                                            break;
                                        }
                                        let ratio = i as f32 / fade_steps as f32;
                                        let curve = (1.0 - ratio).powf(1.8);
                                        old_sink.set_volume(start_vol * curve);
                                        thread::sleep(step_dur);
                                    }
                                    old_sink.stop();
                                });
                            } else {
                                old_sink.stop();
                            }
                        }

                        CURRENT_AUDIO_LEVEL.store(0.0_f32.to_bits(), Ordering::Relaxed);
                        rebinding_until = None;
                        pending_rebind_pos = None;
                        last_pos_watch = None;

                        // Используем кэшированное имя устройства из фонового watcher-потока (0 мс WASAPI!)
                        #[cfg(not(any(target_os = "android", target_os = "ios")))]
                        {
                            let cur_dev = latest_dev_thread.lock().ok().and_then(|g| g.clone());
                            if stream_handle.is_some() && cur_dev.is_some() && cur_dev != active_device_name {
                                stream_handle = None;
                                _stream_guard = None;
                                active_device_name = None;
                            }
                        }

                        if stream_handle.is_none() {
                            if let Some((s, h, dev_name)) = open_default_output_stream() {
                                _stream_guard = Some(s);
                                stream_handle = Some(h);
                                active_device_name = dev_name;
                            }
                        }

                        let mut sink_result = match stream_handle.as_ref() {
                            Some(handle) => Sink::try_new(handle).map_err(|e| e.to_string()),
                            None => Err("Аудиоустройство вывода не найдено".to_string()),
                        };

                        if sink_result.is_err() {
                            stream_handle = None;
                            _stream_guard = None;
                            active_device_name = None;
                            if let Some((s, h, dev_name)) = open_default_output_stream() {
                                sink_result = Sink::try_new(&h).map_err(|e| e.to_string());
                                _stream_guard = Some(s);
                                stream_handle = Some(h);
                                active_device_name = dev_name;
                            }
                        }

                        let next_primary = source.primary_flag();
                        let res = sink_result.map(|new_sink| {
                            if cf_ms > 0 && !is_muted && volume > 0.01 {
                                new_sink.set_volume(target_vol * 0.12);
                                fade_in_started = Some((generation, Instant::now(), cf_ms));
                                let tx_clone = cmd_tx_fade.clone();
                                let gen_id = generation;
                                let cancel_flag = Arc::clone(&fade_cancel);
                                let gen_check = Arc::clone(&play_gen_thread);
                                thread::spawn(move || {
                                    let steps = (cf_ms / 20).max(4) + 2;
                                    for _ in 0..steps {
                                        thread::sleep(Duration::from_millis(20));
                                        if cancel_flag.load(Ordering::Acquire)
                                            || gen_check.load(Ordering::Acquire) != gen_id
                                        {
                                            break;
                                        }
                                        if tx_clone.send(AudioCommand::FadeStep(gen_id)).is_err() {
                                            break;
                                        }
                                    }
                                });
                            } else {
                                fade_in_started = None;
                                new_sink.set_volume(target_vol);
                            }
                            new_sink.append(*source);
                            new_sink.play();
                            primary_level_flag = Some(next_primary);
                            sink = Some(new_sink);
                            has_started = true;
                            true
                        });
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                        let _ = reply.send(res);
                    }
                    AudioCommand::RestoreOnNewDevice {
                        generation,
                        source,
                        seek_pos,
                        was_paused,
                    } => {
                        rebinding_until = None;
                        pending_rebind_pos = None;
                        last_pos_watch = None;
                        if generation != play_gen_thread.load(Ordering::Acquire) {
                            publish_status(
                                &sink,
                                &mut rebinding_until,
                                &mut pending_rebind_pos,
                                has_started,
                                volume,
                                is_muted,
                            );
                            continue;
                        }
                        if stream_handle.is_none() {
                            if let Some((s, h, dev_name)) = open_default_output_stream() {
                                _stream_guard = Some(s);
                                stream_handle = Some(h);
                                active_device_name = dev_name;
                            }
                        }
                        let Some(handle) = stream_handle.as_ref() else {
                            publish_status(
                                &sink,
                                &mut rebinding_until,
                                &mut pending_rebind_pos,
                                has_started,
                                volume,
                                is_muted,
                            );
                            continue;
                        };
                        let next_primary = source.primary_flag();
                        if let Ok(new_sink) = Sink::try_new(handle) {
                            new_sink.set_volume(effective_sink_volume(volume, is_muted));
                            new_sink.append(*source);
                            if seek_pos > Duration::from_millis(400) {
                                let _ = new_sink.try_seek(seek_pos);
                            }
                            if was_paused {
                                new_sink.pause();
                            } else {
                                new_sink.play();
                            }
                            primary_level_flag = Some(next_primary);
                            sink = Some(new_sink);
                            has_started = true;
                        }
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::RebindFailed(gen_id) => {
                        if gen_id != play_gen_thread.load(Ordering::Acquire) {
                            continue;
                        }
                        rebinding_until = None;
                        pending_rebind_pos = None;
                        last_pos_watch = None;
                        has_started = false;
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::Shutdown => {
                        fade_cancel.store(true, Ordering::Release);
                        if let Some(old_flag) = primary_level_flag.take() {
                            old_flag.store(false, Ordering::Release);
                        }
                        if let Some(old_s) = sink.take() {
                            old_s.stop();
                        }
                        break;
                    }
                    AudioCommand::FadeStep(gen_id) => {
                        if let Some((active_gen, started_at, cf_ms)) = fade_in_started {
                            if active_gen != gen_id {
                                continue;
                            }
                            let elapsed = started_at.elapsed().as_millis() as f32;
                            let progress = (elapsed / cf_ms.max(1) as f32).clamp(0.0, 1.0);
                            let curved = 0.12 + 0.88 * progress.sqrt();
                            if let Some(ref s) = sink {
                                let target = effective_sink_volume(volume, is_muted);
                                s.set_volume(target * if progress >= 1.0 { 1.0 } else { curved });
                            }
                            if progress >= 1.0 {
                                fade_in_started = None;
                            }
                        }
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::Pause => {
                        fade_cancel.store(true, Ordering::Release);
                        fade_in_started = None;
                        if let Some(ref s) = sink {
                            s.pause();
                        }
                        CURRENT_AUDIO_LEVEL.store(0.0_f32.to_bits(), Ordering::Relaxed);
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::Resume => {
                        #[cfg(not(any(target_os = "android", target_os = "ios")))]
                        {
                            let cur_dev = latest_dev_thread.lock().ok().and_then(|g| g.clone());
                            if stream_handle.is_some()
                                && cur_dev.is_some()
                                && cur_dev != active_device_name
                            {
                                trigger_rebind(
                                    &mut sink,
                                    &mut primary_level_flag,
                                    &mut _stream_guard,
                                    &mut stream_handle,
                                    &mut active_device_name,
                                    &mut has_started,
                                    &mut rebinding_until,
                                    &mut pending_rebind_pos,
                                    &mut last_pos_watch,
                                    true,
                                );
                                publish_status(
                                    &sink,
                                    &mut rebinding_until,
                                    &mut pending_rebind_pos,
                                    has_started,
                                    volume,
                                    is_muted,
                                );
                                continue;
                            }
                        }
                        if let Some(ref s) = sink {
                            s.set_volume(effective_sink_volume(volume, is_muted));
                            s.play();
                            last_pos_watch = Some((s.get_pos(), Instant::now()));
                        }
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::Seek(mut seconds) => {
                        // Схлопываем подряд идущие команды перемотки, чтобы мгновенный скраббинг не копил очередь
                        while let Ok(next_cmd) = cmd_rx.try_recv() {
                            match next_cmd {
                                AudioCommand::Seek(newer_sec) => {
                                    seconds = newer_sec;
                                }
                                other => {
                                    pending_cmd = Some(other);
                                    break;
                                }
                            }
                        }
                        if let Some(ref s) = sink {
                            let _ = s.try_seek(Duration::from_secs(seconds));
                            last_pos_watch = Some((s.get_pos(), Instant::now()));
                        }
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::SeekMs(mut ms) => {
                        while let Ok(next_cmd) = cmd_rx.try_recv() {
                            match next_cmd {
                                AudioCommand::SeekMs(newer_ms) => {
                                    ms = newer_ms;
                                }
                                AudioCommand::Seek(newer_sec) => {
                                    ms = newer_sec.saturating_mul(1000);
                                }
                                other => {
                                    pending_cmd = Some(other);
                                    break;
                                }
                            }
                        }
                        if let Some(ref s) = sink {
                            let _ = s.try_seek(Duration::from_millis(ms));
                            last_pos_watch = Some((s.get_pos(), Instant::now()));
                        }
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::SetVolume(mut vol) => {
                        while let Ok(next_cmd) = cmd_rx.try_recv() {
                            match next_cmd {
                                AudioCommand::SetVolume(newer_vol) => {
                                    if newer_vol.is_finite() {
                                        vol = newer_vol;
                                    }
                                }
                                other => {
                                    pending_cmd = Some(other);
                                    break;
                                }
                            }
                        }
                        if !vol.is_finite() {
                            continue;
                        }
                        fade_in_started = None;
                        volume = vol.clamp(0.0, 1.0);
                        is_muted = false;
                        if volume <= 0.0 {
                            fade_cancel.store(true, Ordering::Release);
                        }
                        if let Some(ref s) = sink {
                            s.set_volume(effective_sink_volume(volume, is_muted));
                        }
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                    AudioCommand::SetMuted(muted) => {
                        fade_cancel.store(true, Ordering::Release);
                        fade_in_started = None;
                        is_muted = muted;
                        if let Some(ref s) = sink {
                            s.set_volume(effective_sink_volume(volume, is_muted));
                        }
                        publish_status(
                            &sink,
                            &mut rebinding_until,
                            &mut pending_rebind_pos,
                            has_started,
                            volume,
                            is_muted,
                        );
                    }
                }
            }
        });

        Ok(Self {
            tx: cmd_tx,
            eq_gains,
            crossfade_ms,
            play_generation,
            cache_dir,
            in_flight_prefetch,
            status_snapshot,
            is_muted_atomic,
            watcher_shutdown,
            active_source,
        })
    }

    pub fn status_snapshot_arc(&self) -> Arc<RwLock<PlaybackStatus>> {
        Arc::clone(&self.status_snapshot)
    }

    pub fn prefetch_handle(&self) -> PrefetchHandle {
        PrefetchHandle {
            cache_dir: self.cache_dir.clone(),
            in_flight_prefetch: Arc::clone(&self.in_flight_prefetch),
        }
    }

    pub fn prefetch_track(&self, path: &str, ym_token: Option<&str>) {
        let handle = self.prefetch_handle();
        let source_path = path.to_string();
        let token_opt = ym_token.map(|t| t.to_string());
        thread::spawn(move || {
            handle.prefetch_blocking(&source_path, token_opt.as_deref());
        });
    }

    pub fn set_eq_gains(&self, gains: [f32; EQ_BANDS]) {
        if let Ok(mut g) = self.eq_gains.lock() {
            for (i, val) in gains.iter().enumerate() {
                g[i] = if val.is_finite() {
                    val.clamp(-12.0, 12.0)
                } else {
                    0.0
                };
            }
        }
    }

    pub fn get_eq_gains(&self) -> [f32; EQ_BANDS] {
        self.eq_gains.lock().map(|g| *g).unwrap_or([0.0; EQ_BANDS])
    }

    pub fn set_crossfade_ms(&self, ms: u32) {
        self.crossfade_ms.store(ms.min(8000), Ordering::Relaxed);
    }

    pub fn get_crossfade_ms(&self) -> u32 {
        self.crossfade_ms.load(Ordering::Relaxed)
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    pub fn play_file_async_prep(
        &self,
        path: &str,
        ym_token: Option<&str>,
        allow_crossfade: bool,
        fallback_meta: Option<(String, String, u64)>,
    ) -> Result<mpsc::Receiver<Result<bool, String>>, String> {
        let generation = self.play_generation.fetch_add(1, Ordering::AcqRel) + 1;
        let did_duck = if !allow_crossfade || self.crossfade_ms.load(Ordering::Relaxed) == 0 {
            false
        } else {
            !cache_key_path(&self.cache_dir, path).exists()
                && (path.starts_with("ym://")
                    || path.starts_with("sc://")
                    || path.starts_with("sp://")
                    || path.starts_with("http://")
                    || path.starts_with("https://"))
        };

        // При ручном переключении или отключённом crossfade останавливаем старый трек мгновенно
        if !allow_crossfade || self.crossfade_ms.load(Ordering::Relaxed) == 0 {
            let _ = self.tx.send(AudioCommand::StopForNewPlay);
        } else if did_duck {
            let _ = self.tx.send(AudioCommand::PrepareDuck);
        }

        let (reply_tx, reply_rx) = mpsc::channel();
        let source_path = path.to_string();
        let token_opt = ym_token.map(|t| t.to_string());
        if let Ok(mut g) = self.active_source.lock() {
            *g = Some(ActiveTrackSource {
                path: source_path.clone(),
                ym_token: token_opt.clone(),
                fallback_meta: fallback_meta.clone(),
            });
        }
        let eq_gains = Arc::clone(&self.eq_gains);
        let play_gen = Arc::clone(&self.play_generation);
        let cmd_tx = self.tx.clone();
        let cache_dir = self.cache_dir.clone();
        let in_flight = Arc::clone(&self.in_flight_prefetch);

        thread::spawn(move || {
            let load_res = decode_track_source(
                &source_path,
                token_opt.as_deref(),
                fallback_meta.as_ref(),
                &cache_dir,
                &in_flight,
                &play_gen,
                generation,
                eq_gains,
            );

            match load_res {
                Ok(eq_source) => {
                    if generation != play_gen.load(Ordering::Acquire) {
                        let _ = reply_tx.send(Ok(false));
                        return;
                    }
                    let _ = cmd_tx.send(AudioCommand::LoadDecoded {
                        generation,
                        source: Box::new(eq_source),
                        allow_crossfade,
                        reply: reply_tx,
                    });
                }
                Err(err) => {
                    if did_duck && generation == play_gen.load(Ordering::Acquire) {
                        let _ = cmd_tx.send(AudioCommand::RestoreVolume);
                    }
                    if err == "cancelled" || generation != play_gen.load(Ordering::Acquire) {
                        let _ = reply_tx.send(Ok(false));
                    } else {
                        let _ = reply_tx.send(Err(err));
                    }
                }
            }
        });

        Ok(reply_rx)
    }

    pub fn pause(&self) {
        if let Ok(mut st) = self.status_snapshot.write() {
            st.is_playing = false;
            st.audio_level = 0.0;
        }
        let _ = self.tx.send(AudioCommand::Pause);
    }

    pub fn stop(&self) {
        self.play_generation.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut g) = self.active_source.lock() {
            *g = None;
        }
        if let Ok(mut st) = self.status_snapshot.write() {
            st.is_playing = false;
            st.position_sec = 0;
            st.position_ms = 0;
            st.is_finished = false;
            st.audio_level = 0.0;
            st.has_loaded_source = false;
        }
        let _ = self.tx.send(AudioCommand::StopForNewPlay);
    }

    pub fn resume(&self) {
        let _ = self.tx.send(AudioCommand::Resume);
    }

    pub fn seek(&self, seconds: u64) -> Result<(), String> {
        if let Ok(mut st) = self.status_snapshot.write() {
            st.position_sec = seconds;
            st.position_ms = seconds.saturating_mul(1000);
            st.is_finished = false;
        }
        self.tx
            .send(AudioCommand::Seek(seconds))
            .map_err(|e| e.to_string())
    }

    pub fn seek_ms(&self, ms: u64) -> Result<(), String> {
        if let Ok(mut st) = self.status_snapshot.write() {
            st.position_ms = ms;
            st.position_sec = ms / 1000;
            st.is_finished = false;
        }
        self.tx
            .send(AudioCommand::SeekMs(ms))
            .map_err(|e| e.to_string())
    }

    pub fn set_volume(&self, volume: f32) {
        if !volume.is_finite() {
            return;
        }
        let v = volume.clamp(0.0, 1.0);
        self.is_muted_atomic.store(false, Ordering::Release);
        if let Ok(mut st) = self.status_snapshot.write() {
            st.volume = v;
            st.is_muted = false;
        }
        let _ = self.tx.send(AudioCommand::SetVolume(v));
    }

    pub fn set_muted(&self, muted: bool) {
        self.is_muted_atomic.store(muted, Ordering::Release);
        if let Ok(mut st) = self.status_snapshot.write() {
            st.is_muted = muted;
        }
        let _ = self.tx.send(AudioCommand::SetMuted(muted));
    }

    pub fn toggle_mute(&self) -> bool {
        let prev = self.is_muted_atomic.fetch_xor(true, Ordering::AcqRel);
        let new_muted = !prev;
        if let Ok(mut st) = self.status_snapshot.write() {
            st.is_muted = new_muted;
        }
        let _ = self.tx.send(AudioCommand::SetMuted(new_muted));
        new_muted
    }

    pub fn status(&self) -> PlaybackStatus {
        self.status_snapshot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.watcher_shutdown.store(true, Ordering::Release);
        let _ = self.tx.send(AudioCommand::Shutdown);
    }
}

#[cfg(test)]
mod progressive_reader_tests {
    use super::*;

    #[test]
    fn test_progressive_reader_cancel_never_returns_interrupted() {
        let play_gen = Arc::new(AtomicU64::new(1));
        let probe_done = Arc::new(AtomicBool::new(false));
        let mut reader = ProgressiveHttpReader::from_buffer_for_test(
            vec![0xAA; 1024],
            false,
            Arc::clone(&play_gen),
            1,
            Arc::clone(&probe_done),
        );

        // Имитируем переключение трека до завершения probe:
        // read() обязан немедленно вернуть ConnectionAborted, а НЕ Interrupted (который вешает symphonia).
        play_gen.store(2, Ordering::Release);
        let mut buf = [0u8; 64];
        let err = reader.read(&mut buf).expect_err("must abort on generation mismatch during probe");
        assert_eq!(err.kind(), io::ErrorKind::ConnectionAborted);

        // Проверяем также Decoder::new — должен завершиться мгновенно, без бесконечного цикла в symphonia.
        let started = Instant::now();
        let reader2 = ProgressiveHttpReader::from_buffer_for_test(
            vec![0xFF, 0xFB, 0x90, 0x00],
            false,
            Arc::clone(&play_gen),
            1,
            Arc::new(AtomicBool::new(false)),
        );
        let dec_res = Decoder::new(Box::new(reader2) as Box<dyn ReadSeek>);
        assert!(dec_res.is_err());
        assert!(
            started.elapsed() < Duration::from_millis(250),
            "Decoder::new hung on cancelled ProgressiveHttpReader"
        );
    }

    #[test]
    fn test_progressive_reader_crossfade_drains_buffered_bytes_then_eof() {
        let play_gen = Arc::new(AtomicU64::new(1));
        let probe_done = Arc::new(AtomicBool::new(true));
        let payload = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
        let mut reader = ProgressiveHttpReader::from_buffer_for_test(
            payload.clone(),
            false,
            Arc::clone(&play_gen),
            1,
            Arc::clone(&probe_done),
        );

        // Запустился следующий трек (play_gen вырос до 2), пока старый доигрывает кроссфейд.
        play_gen.store(2, Ordering::Release);

        // 1) Уже буферизованные байты читаются чисто без ошибки (для плавного fade-out).
        let mut out = [0u8; 16];
        let n = reader.read(&mut out).expect("buffered bytes must drain cleanly during crossfade");
        assert_eq!(n, payload.len());
        assert_eq!(&out[..n], payload.as_slice());

        // 2) Когда буфер исчерпан, старый ридер не ждёт сеть и не возвращает Interrupted — сразу чистый EOF.
        let started = Instant::now();
        let eof_n = reader.read(&mut out).expect("superseded reader at end of buffer must return EOF");
        assert_eq!(eof_n, 0);
        assert!(started.elapsed() < Duration::from_millis(50));
    }
}
