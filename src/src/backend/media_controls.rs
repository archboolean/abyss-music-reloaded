#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop_media {
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;
    use std::time::Duration;
    use souvlaki::{
        MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    };
    use crate::events::{BackendEvent, EventBus};

    // Метаданные текущего трека для SMTC — хранится только самое актуальное значение
    #[derive(Clone, Default)]
    struct LatestMetadata {
        title: String,
        artist: String,
        album: String,
        cover_url: Option<String>,
        duration_sec: u64,
        // Увеличивается при каждом SetMetadata, чтобы поток понял, что трек сменился
        generation: u64,
    }

    #[derive(Clone, Default)]
    struct LatestPlayback {
        is_playing: bool,
        position_sec: u64,
        stopped: bool,
    }

    #[derive(Default)]
    struct MediaState {
        metadata: LatestMetadata,
        playback: LatestPlayback,
        dirty: bool,
    }

    struct SharedState {
        inner: Mutex<MediaState>,
        changed: Condvar,
    }

    pub struct MediaControlsManager {
        shared: Arc<SharedState>,
    }

    impl MediaControlsManager {
        pub fn new(bus: EventBus, hwnd_ptr: Option<usize>) -> Self {
            let shared = Arc::new(SharedState {
                inner: Mutex::new(MediaState::default()),
                changed: Condvar::new(),
            });

            let shared_clone = Arc::clone(&shared);
            thread::spawn(move || {
                #[cfg(target_os = "windows")]
                let hwnd = hwnd_ptr.map(|p| p as *mut std::ffi::c_void);
                #[cfg(not(target_os = "windows"))]
                let hwnd = None;

                let config = PlatformConfig {
                    dbus_name: "abyss_music",
                    display_name: "Abyss Music",
                    hwnd,
                };

                let mut controls = match MediaControls::new(config) {
                    Ok(c) => c,
                    Err(e) => {
                        eprintln!("Не удалось инициализировать системные медиа-контролы: {:?}", e);
                        return;
                    }
                };

                let event_bus = bus.clone();
                if let Err(e) = controls.attach(move |event: MediaControlEvent| {
                    let action = match event {
                        MediaControlEvent::Play => Some("play"),
                        MediaControlEvent::Pause => Some("pause"),
                        MediaControlEvent::Toggle => Some("toggle"),
                        MediaControlEvent::Next => Some("next"),
                        MediaControlEvent::Previous => Some("previous"),
                        MediaControlEvent::Stop => Some("stop"),
                        _ => None,
                    };
                    if let Some(act) = action {
                        event_bus.send(BackendEvent::MediaControl(act.to_string()));
                    } else if let MediaControlEvent::SetPosition(pos) = event {
                        event_bus.send(BackendEvent::MediaSeek(pos.0.as_secs()));
                    }
                }) {
                    eprintln!("Ошибка подключения обработчика медиа-контролов: {:?}", e);
                    return;
                }

                // Запоминаем generation последнего применённого метаданных
                let mut applied_gen: u64 = 0;

                loop {
                    // Читаем самое актуальное состояние атомарно под одним мьютексом
                    let (meta, pb) = {
                        let mut st = shared_clone
                            .inner
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        while !st.dirty {
                            st = shared_clone
                                .changed
                                .wait(st)
                                .unwrap_or_else(|e| e.into_inner());
                        }
                        st.dirty = false;
                        (st.metadata.clone(), st.playback.clone())
                    };

                    if pb.stopped {
                        let _ = controls.set_playback(MediaPlayback::Stopped);
                        applied_gen = 0;
                        continue;
                    }

                    // Обновляем метаданные только если трек сменился
                    if meta.generation != applied_gen && !meta.title.is_empty() {
                        let duration = if meta.duration_sec > 0 {
                            Some(Duration::from_secs(meta.duration_sec))
                        } else {
                            None
                        };
                        let smtc_meta = MediaMetadata {
                            title: Some(meta.title.as_str()),
                            artist: Some(meta.artist.as_str()),
                            album: Some(meta.album.as_str()),
                            cover_url: meta.cover_url.as_deref(),
                            duration,
                        };
                        let _ = controls.set_metadata(smtc_meta);
                        applied_gen = meta.generation;
                    }

                    // Обновляем статус воспроизведения
                    let progress = Some(MediaPosition(Duration::from_secs(pb.position_sec)));
                    let playback_state = if pb.is_playing {
                        MediaPlayback::Playing { progress }
                    } else {
                        MediaPlayback::Paused { progress }
                    };
                    let _ = controls.set_playback(playback_state);
                }
            });

            Self { shared }
        }

        pub fn set_metadata(
            &self,
            title: String,
            artist: String,
            album: String,
            cover_url: Option<String>,
            duration_sec: u64,
        ) {
            let mut st = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            st.metadata.generation += 1;
            st.metadata.title = title;
            st.metadata.artist = artist;
            st.metadata.album = album;
            st.metadata.cover_url = cover_url;
            st.metadata.duration_sec = duration_sec;
            st.dirty = true;
            drop(st);
            self.shared.changed.notify_one();
        }

        pub fn set_playback(&self, is_playing: bool, position_sec: u64) {
            let mut st = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            let state_changed = st.playback.is_playing != is_playing
                || st.playback.stopped
                || st.playback.position_sec.abs_diff(position_sec) >= 1;
            if state_changed {
                st.playback.is_playing = is_playing;
                st.playback.position_sec = position_sec;
                st.playback.stopped = false;
                st.dirty = true;
                drop(st);
                self.shared.changed.notify_one();
            }
        }

        pub fn set_stopped(&self) {
            let mut st = self.shared.inner.lock().unwrap_or_else(|e| e.into_inner());
            st.playback.stopped = true;
            st.dirty = true;
            drop(st);
            self.shared.changed.notify_one();
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
mod desktop_media {
    use tauri::AppHandle;

    pub struct MediaControlsManager;

    impl MediaControlsManager {
        pub fn new(_app: AppHandle, _hwnd_ptr: Option<usize>) -> Self {
            Self
        }
        pub fn set_metadata(
            &self,
            title: String,
            artist: String,
            album: String,
            cover_url: Option<String>,
            duration_sec: u64,
        ) {
            #[cfg(target_os = "android")]
            crate::android_call_media_metadata(
                &title,
                &artist,
                &album,
                cover_url.as_deref().unwrap_or(""),
                duration_sec,
            );
            #[cfg(target_os = "ios")]
            crate::ios_bridge::update_media_metadata(
                &title,
                &artist,
                &album,
                cover_url.as_deref().unwrap_or(""),
                duration_sec,
            );
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            let _ = (title, artist, album, cover_url, duration_sec);
        }
        pub fn set_playback(&self, is_playing: bool, position_sec: u64) {
            #[cfg(target_os = "android")]
            crate::android_call_media_playback(is_playing, position_sec);
            #[cfg(target_os = "ios")]
            crate::ios_bridge::update_media_playback(is_playing, position_sec);
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            let _ = (is_playing, position_sec);
        }
        pub fn set_stopped(&self) {
            #[cfg(target_os = "android")]
            crate::android_call_media_playback(false, 0);
            #[cfg(target_os = "ios")]
            crate::ios_bridge::set_media_stopped();
        }
    }
}

pub use desktop_media::MediaControlsManager;
