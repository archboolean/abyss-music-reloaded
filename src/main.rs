#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backend;
mod events;
mod state;
mod ui;

// Re-export backend submodules at crate root so internal `crate::*` paths stay intact
pub use backend::{
    audio, db, discord_rpc, global_hotkeys, importer, media_controls, models, providers, rooms,
    scanner, sync, updater,
};

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use backend::Backend;
use events::{BackendEvent, EventBus};
use ui::AbyssApp;

const SINGLE_INSTANCE_ADDR: &str = "127.0.0.1:47829";

#[cfg(target_os = "windows")]
fn set_windows_aumid() {
    #[link(name = "shell32")]
    extern "system" {
        fn SetCurrentProcessExplicitAppUserModelID(app_id: *const u16) -> i32;
    }

    let wide: Vec<u16> = "com.abyssmusic.player\0".encode_utf16().collect();
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
    }
}

#[cfg(target_os = "windows")]
fn init_tray_icon(bus: EventBus) -> Option<tray_icon::TrayIcon> {
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let img = image::load_from_memory(include_bytes!("../assets/icons/tray.png"))
        .ok()?
        .to_rgba8();
    let (w, h) = img.dimensions();
    let icon = tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()?;

    // No native white Windows menu — right-click opens our custom dark Abyss tray popup!
    let tray = TrayIconBuilder::new()
        .with_tooltip("Abyss Music Reloaded")
        .with_icon(icon)
        .build()
        .ok()?;

    let bus_click = bus;
    std::thread::spawn(move || {
        while let Ok(ev) = TrayIconEvent::receiver().recv() {
            match ev {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    bus_click.send(BackendEvent::TrayShow);
                }
                TrayIconEvent::Click {
                    button: MouseButton::Right,
                    button_state: MouseButtonState::Up,
                    position,
                    ..
                } => {
                    bus_click.send(BackendEvent::TrayToggleMenu {
                        x: position.x as f32,
                        y: position.y as f32,
                    });
                }
                _ => {}
            }
        }
    });

    Some(tray)
}

fn main() {
    let startup_deep_link: Option<String> = std::env::args()
        .skip(1)
        .find(|arg| {
            let low = arg.trim().to_ascii_lowercase();
            low.starts_with("abyss://") || low.starts_with("abyss-music://")
        })
        .map(|s| s.trim().to_string());

    let single_instance_listener = match TcpListener::bind(SINGLE_INSTANCE_ADDR) {
        Ok(listener) => listener,
        Err(_) => {
            if let Ok(addr) = SINGLE_INSTANCE_ADDR.parse::<SocketAddr>() {
                if let Ok(mut stream) =
                    TcpStream::connect_timeout(&addr, Duration::from_millis(500))
                {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
                    if let Some(ref url) = startup_deep_link {
                        let msg = format!("ABYSS_MUSIC_OPEN_URL_V1 {}\n", url);
                        let _ = stream.write_all(msg.as_bytes());
                    } else {
                        let _ = stream.write_all(b"ABYSS_MUSIC_SHOW_V1\n");
                    }
                    let _ = stream.flush();
                    let mut ack = [0u8; 16];
                    let _ = stream.read(&mut ack);
                }
            }
            std::process::exit(0);
        }
    };

    #[cfg(target_os = "windows")]
    set_windows_aumid();

    let (bus, events_rx) = EventBus::new();

    if let Some(url) = startup_deep_link {
        bus.send(BackendEvent::DeepLinkReceived(url));
    }

    {
        let bus_si = bus.clone();
        std::thread::spawn(move || {
            for mut stream in single_instance_listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
                let mut buf = [0u8; 4096];
                let Ok(n) = stream.read(&mut buf) else {
                    continue;
                };
                let msg = String::from_utf8_lossy(&buf[..n]);
                if let Some(rest) = msg.strip_prefix("ABYSS_MUSIC_OPEN_URL_V1 ") {
                    let url = rest.trim().to_string();
                    let _ = stream.write_all(b"ABYSS_OK\n");
                    let _ = stream.flush();
                    drop(stream);
                    bus_si.send(BackendEvent::TrayShow);
                    if !url.is_empty() {
                        bus_si.send(BackendEvent::DeepLinkReceived(url));
                    }
                } else if msg.starts_with("ABYSS_MUSIC_SHOW_V1") {
                    let _ = stream.write_all(b"ABYSS_OK\n");
                    let _ = stream.flush();
                    drop(stream);
                    bus_si.send(BackendEvent::TrayShow);
                }
            }
        });
    }

    #[cfg(target_os = "windows")]
    let tray_icon = init_tray_icon(bus.clone());
    #[cfg(not(target_os = "windows"))]
    let tray_icon = ();

    let backend = match Backend::new(bus, None) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("Fatal backend init error: {}", e);
            return;
        }
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Abyss Music Reloaded")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([460.0, 500.0])
        .with_resizable(true)
        .with_decorations(false)
        .with_transparent(false);

    let saved_icon = backend.get_setting("app_icon");
    if let Some(icon) = Backend::load_app_icon_data(saved_icon.as_deref().unwrap_or("silver")) {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        vsync: true,
        persist_window: false,
        ..Default::default()
    };

    let _ = eframe::run_native(
        "Abyss Music Reloaded",
        options,
        Box::new(move |cc| Ok(Box::new(AbyssApp::new(cc, backend, events_rx, tray_icon)))),
    );
}
