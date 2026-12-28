use egui::{CornerRadius, FontId, Ui, Vec2};

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::theme::AbyssColors;
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::accent_button;

pub fn show_library_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    let local_tracks: Vec<_> = state
        .tracks
        .iter()
        .filter(|t| t.source_type == "local" || t.id.starts_with("local-"))
        .cloned()
        .collect();

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new("Локальная медиатека")
                    .font(FontId::new(26.0, egui::FontFamily::Name("bold".into())))
                    .color(colors.text_primary),
            );
            ui.label(
                egui::RichText::new(format!("{} локальных аудиофайлов (MP3 / FLAC / OGG / WAV / M4A)", local_tracks.len()))
                    .size(13.0)
                    .color(colors.text_muted),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if accent_button(ui, "Сканировать папку", Some(Icon::Folder), colors).clicked() {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title("Выберите папку с музыкой")
                    .pick_folder()
                {
                    backend.scan_folder_async(folder.to_string_lossy().to_string());
                }
            }
            if !local_tracks.is_empty() {
                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Button::new("Слушать всё")
                            .corner_radius(CornerRadius::same(18))
                            .min_size(Vec2::new(110.0, 36.0)),
                    )
                    .clicked()
                {
                    if let Some(first) = local_tracks.first().cloned() {
                        state.play_track_in_queue(first, Some(local_tracks.clone()), false, backend);
                    }
                }
            }
        });
    });

    ui.add_space(16.0);

    if local_tracks.is_empty() {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new("Локальная коллекция пуста")
                    .size(16.0)
                    .color(colors.text_secondary),
            );
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new("Нажмите «Сканировать папку», чтобы импортировать музыку с диска с тегами и обложками.")
                    .size(13.0)
                    .color(colors.text_muted),
            );
        });
    } else {
        render_track_list(ui, &local_tracks, false, None, state, backend, images, colors);
    }
}
