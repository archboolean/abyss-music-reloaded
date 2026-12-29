use egui::{CornerRadius, FontId, Ui, Vec2};

use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{AppState, NavTab};
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::theme::AbyssColors;
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::accent_button;

pub fn show_playlist_view(
    ui: &mut Ui,
    playlist_id: &str,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    let Some(playlist) = state.playlists.iter().find(|p| p.id == playlist_id).cloned() else {
        ui.label("Плейлист не найден");
        return;
    };
    let tracks = state
        .playlist_tracks_cache
        .get(playlist_id)
        .cloned()
        .unwrap_or_default();

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if state.renaming_playlist_id.as_deref() == Some(playlist_id) {
            let resp = ui.add_sized(
                Vec2::new(280.0, 36.0),
                egui::TextEdit::singleline(&mut state.renaming_playlist_name)
                    .font(FontId::new(22.0, egui::FontFamily::Name("bold".into()))),
            );
            if ui.button("Сохранить").clicked()
                || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                let new_name = state.renaming_playlist_name.trim().to_string();
                if !new_name.is_empty() && backend.rename_playlist(playlist_id, &new_name).is_ok() {
                    if let Some(p) = state.playlists.iter_mut().find(|p| p.id == playlist_id) {
                        p.name = new_name;
                    }
                }
                state.renaming_playlist_id = None;
            }
        } else {
            ui.label(
                egui::RichText::new(&playlist.name)
                    .font(FontId::new(26.0, egui::FontFamily::Name("bold".into())))
                    .color(colors.text_primary),
            );
            if ui.button("Переименовать").clicked() {
                state.renaming_playlist_id = Some(playlist_id.to_string());
                state.renaming_playlist_name = playlist.name.clone();
            }
        }
    });

    ui.label(
        egui::RichText::new(format!("{} треков", tracks.len()))
            .size(13.0)
            .color(colors.text_muted),
    );

    ui.add_space(10.0);

    ui.horizontal(|ui| {
        if accent_button(ui, "Слушать", Some(Icon::Play), colors).clicked() {
            if let Some(first) = tracks.first().cloned() {
                state.is_wave_active = false;
                state.play_track_in_queue(first, Some(tracks.clone()), false, backend);
            }
        }
        ui.add_space(6.0);
        if ui
            .add(egui::Button::new("Экспорт .m3u8").corner_radius(CornerRadius::same(16)))
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(format!("{}.m3u8", playlist.name))
                .add_filter("M3U8 Playlist", &["m3u8", "m3u"])
                .save_file()
            {
                match backend.export_playlist_m3u(playlist_id, &path.to_string_lossy()) {
                    Ok(n) => state.push_toast(
                        ToastKind::Success,
                        format!("Экспортировано {} треков в M3U8", n),
                    ),
                    Err(e) => state.push_toast(ToastKind::Error, e),
                }
            }
        }
        if ui
            .add(egui::Button::new("Скачать оффлайн").corner_radius(CornerRadius::same(16)))
            .clicked()
        {
            for t in tracks.iter().take(30) {
                backend.prefetch_track_async(t.audio_url.clone());
            }
            state.push_toast(ToastKind::Info, "Кэширование плейлиста запущено");
        }
        if ui
            .add(
                egui::Button::new(egui::RichText::new("Удалить").color(colors.danger))
                    .corner_radius(CornerRadius::same(16)),
            )
            .clicked()
        {
            if backend.delete_playlist(playlist_id).is_ok() {
                state.playlists.retain(|p| p.id != playlist_id);
                state.navigate(NavTab::Home, backend);
                state.push_toast(ToastKind::Info, "Плейлист удалён");
            }
        }
    });

    ui.add_space(16.0);

    if tracks.is_empty() {
        ui.label(
            egui::RichText::new("В этом плейлисте пока нет треков. Нажмите «+» на любом треке, чтобы добавить его сюда.")
                .size(14.0)
                .color(colors.text_muted),
        );
    } else {
        render_track_list(ui, &tracks, true, Some(playlist_id), state, backend, images, colors);
    }
}
