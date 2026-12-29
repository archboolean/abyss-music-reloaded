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

use std::sync::Arc;

use backend::Backend;
use events::{BackendEvent, EventBus};
use ui::AbyssApp;

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ui::images::APP_ICON_BYTES)
        .ok()?
        .to_rgba8();
    let (w, h) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width: w,
        height: h,
    })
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
    let (bus, events_rx) = EventBus::new();

    #[cfg(target_os = "windows")]
    let _tray_guard = init_tray_icon(bus.clone());

    let backend = match Backend::new(bus, None) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("Fatal backend init error: {}", e);
            return;
        }
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Abyss Music Reloaded")
        .with_inner_size([1160.0, 740.0])
        .with_min_inner_size([640.0, 460.0])
        .with_decorations(false)
        .with_transparent(false);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        vsync: true,
        ..Default::default()
    };

    let _ = eframe::run_native(
        "Abyss Music Reloaded",
        options,
        Box::new(move |cc| Ok(Box::new(AbyssApp::new(cc, backend, events_rx)))),
    );
}
