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
    let img = image::load_from_memory(ui::images::APP_ICON_BYTES).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width: w,
        height: h,
    })
}

#[cfg(target_os = "windows")]
fn init_tray_icon(bus: EventBus) -> Option<tray_icon::TrayIcon> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{TrayIconBuilder, TrayIconEvent};

    let img = image::load_from_memory(include_bytes!("../assets/icons/tray.png"))
        .ok()?
        .to_rgba8();
    let (w, h) = img.dimensions();
    let icon = tray_icon::Icon::from_rgba(img.into_raw(), w, h).ok()?;

    let menu = Menu::new();
    let show_item = MenuItem::new("Открыть AbyssMusic Reloaded", true, None);
    let play_item = MenuItem::new("Пауза / Воспроизведение", true, None);
    let next_item = MenuItem::new("Следующий трек", true, None);
    let quit_item = MenuItem::new("Выход", true, None);

    let show_id = show_item.id().clone();
    let play_id = play_item.id().clone();
    let next_id = next_item.id().clone();
    let quit_id = quit_item.id().clone();

    let _ = menu.append(&show_item);
    let _ = menu.append(&play_item);
    let _ = menu.append(&next_item);
    let _ = menu.append(&quit_item);

    let tray = TrayIconBuilder::new()
        .with_tooltip("AbyssMusic Reloaded")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .build()
        .ok()?;

    let bus_menu = bus.clone();
    std::thread::spawn(move || {
        while let Ok(ev) = MenuEvent::receiver().recv() {
            if ev.id == show_id {
                bus_menu.send(BackendEvent::TrayShow);
            } else if ev.id == play_id {
                bus_menu.send(BackendEvent::MediaControl("toggle".to_string()));
            } else if ev.id == next_id {
                bus_menu.send(BackendEvent::MediaControl("next".to_string()));
            } else if ev.id == quit_id {
                bus_menu.send(BackendEvent::TrayQuit);
                // Мгновенный выход даже когда окно скрыто в трее и цикл update() спит
                std::process::exit(0);
            }
        }
    });

    let bus_click = bus;
    std::thread::spawn(move || {
        while let Ok(ev) = TrayIconEvent::receiver().recv() {
            if matches!(ev, TrayIconEvent::Click { .. } | TrayIconEvent::DoubleClick { .. }) {
                bus_click.send(BackendEvent::TrayShow);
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
        .with_title("AbyssMusic Reloaded")
        .with_inner_size([1160.0, 740.0])
        .with_min_inner_size([420.0, 460.0])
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
        "AbyssMusic Reloaded",
        options,
        Box::new(move |cc| Ok(Box::new(AbyssApp::new(cc, backend, events_rx)))),
    );
}
