use egui::{CornerRadius, FontId, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{AppState, NavTab};
use crate::ui::anim::{paint_diagonal_gradient, paint_shimmer};
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::{accent_button, draw_cover_art};

pub fn show_album_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    if state.album_loading {
        let time = ui.ctx().input(|i| i.time);
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 160.0), Sense::hover());
        paint_shimmer(ui.painter(), r, colors.bg_surface, time);
        return;
    }

    if let Some(ref err) = state.album_error {
        ui.label(egui::RichText::new(err).color(colors.danger));
        return;
    }

    let Some(album) = state.album_details.clone() else {
        return;
    };

    let (hdr_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 176.0), Sense::hover());
    paint_diagonal_gradient(
        ui.painter(),
        hdr_r,
        with_alpha(colors.accent, 80),
        with_alpha(colors.bg_base, 220),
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
            album.cover_url.as_deref(),
            None,
            &album.title,
            images,
            false,
            false,
            0.0,
            colors,
        );
        ui.add_space(16.0);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new("АЛЬБОМ").size(11.0).color(colors.accent));
            ui.label(
                egui::RichText::new(&album.title)
                    .font(FontId::new(26.0, egui::FontFamily::Name("bold".into())))
                    .color(colors.text_primary),
            );
            if ui
                .link(
                    egui::RichText::new(&album.artist)
                        .size(14.0)
                        .color(colors.text_secondary),
                )
                .clicked()
            {
                state.navigate(
                    NavTab::Artist {
                        name: album.artist.clone(),
                        id: album.artist_id.clone(),
                    },
                    backend,
                );
            }
            ui.add_space(10.0);
            if accent_button(ui, "Слушать альбом", Some(Icon::Play), colors).clicked() {
                if let Some(first) = album.tracks.first().cloned() {
                    state.play_track_in_queue(first, Some(album.tracks.clone()), false, backend);
                }
            }
        });
    });

    ui.add_space(16.0);
    render_track_list(ui, &album.tracks, false, None, state, backend, images, colors);
}
