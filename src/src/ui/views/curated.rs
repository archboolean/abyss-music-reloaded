use egui::{CornerRadius, FontId, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::anim::paint_diagonal_gradient;
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::{accent_button, draw_cover_art};

pub fn show_curated_view(
    ui: &mut Ui,
    curated_id: &str,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    let playlist = if curated_id == "daily-mix" {
        state.daily_mix.clone()
    } else if let Some(p) = state.curated_playlists.iter().find(|p| p.id == curated_id) {
        p.clone()
    } else {
        ui.label("Подборка не найдена");
        return;
    };

    let (hdr_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 176.0), Sense::hover());
    paint_diagonal_gradient(
        ui.painter(),
        hdr_r,
        with_alpha(colors.accent, 85),
        with_alpha(colors.accent2, 42),
    );
    ui.painter().rect_stroke(
        hdr_r,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, colors.border),
        egui::StrokeKind::Inside,
    );

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(18.0)));
    hdr_ui.horizontal(|ui| {
        let (cov_r, _) = ui.allocate_exact_size(Vec2::splat(138.0), Sense::hover());
        draw_cover_art(
            ui,
            cov_r,
            12,
            playlist.cover_url.as_deref(),
            Some(&playlist.cover_key),
            &playlist.title,
            images,
            false,
            false,
            0.0,
            colors,
        );
        ui.add_space(16.0);
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(&playlist.badge)
                    .size(11.0)
                    .color(colors.accent),
            );
            ui.label(
                egui::RichText::new(&playlist.title)
                    .font(FontId::new(28.0, egui::FontFamily::Name("bold".into())))
                    .color(colors.text_primary),
            );
            ui.label(
                egui::RichText::new(&playlist.description)
                    .size(13.0)
                    .color(colors.text_secondary),
            );
            ui.add_space(10.0);
            if accent_button(ui, "Слушать подборку", Some(Icon::Play), colors).clicked() {
                if let Some(first) = playlist.tracks.first().cloned() {
                    state.is_wave_active = false;
                    state.play_track_in_queue(first, Some(playlist.tracks.clone()), false, backend);
                }
            }
        });
    });

    ui.add_space(16.0);
    render_track_list(ui, &playlist.tracks, false, None, state, backend, images, colors);
}
