use std::time::Instant;

use egui::{Align2, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{AppState, NavTab};
use crate::ui::anim::paint_shimmer;
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::{draw_cover_art, pill_chip};

pub fn show_search_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    ui.add_space(6.0);
    ui.label(
        egui::RichText::new("Поиск музыки")
            .font(FontId::new(26.0, egui::FontFamily::Name("bold".into())))
            .color(colors.text_primary),
    );
    ui.add_space(10.0);

    // Search Input
    let mut query_edit = state.search_query.clone();
    let resp = ui.add_sized(
        Vec2::new(ui.available_width(), 40.0),
        egui::TextEdit::singleline(&mut query_edit)
            .hint_text("Исполнитель, трек или альбом...")
            .font(FontId::proportional(14.5))
            .margin(egui::Margin::symmetric(14, 10)),
    );
    if resp.changed() {
        state.search_query = query_edit.clone();
        state.pending_search_query = Some(query_edit);
        state.last_search_input_at = Some(Instant::now());
    }
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        state.pending_search_query = None;
        state.trigger_search(backend);
    }

    ui.add_space(10.0);

    // Source filter pills
    ui.horizontal(|ui| {
        let sources = [
            ("all", "Все источники"),
            ("yandex", "Яндекс Музыка"),
            ("spotify", "Spotify"),
            ("soundcloud", "SoundCloud"),
        ];
        for (id, label) in sources {
            if pill_chip(ui, label, state.search_source == id, colors).clicked() {
                state.search_source = id.to_string();
                if !state.search_query.trim().is_empty() {
                    state.trigger_search(backend);
                }
            }
        }
    });

    ui.add_space(16.0);

    if state.is_searching {
        let time = ui.ctx().input(|i| i.time);
        for _ in 0..6 {
            let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::hover());
            paint_shimmer(ui.painter(), r, colors.bg_surface, time);
            ui.add_space(6.0);
        }
        return;
    }

    if state.search_query.trim().is_empty() {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new("Введите название трека или имя артиста")
                    .size(15.0)
                    .color(colors.text_muted),
            );
            ui.label(
                egui::RichText::new("Поддерживаются Яндекс Музыка, Spotify и SoundCloud")
                    .size(12.5)
                    .color(colors.text_muted),
            );
        });
        return;
    }

    // Artists row
    if !state.search_artists.is_empty() {
        ui.label(
            egui::RichText::new("Исполнители")
                .font(FontId::new(17.5, egui::FontFamily::Name("semibold".into())))
                .color(colors.text_primary),
        );
        ui.add_space(8.0);

        let artists = state.search_artists.clone();
        egui::ScrollArea::horizontal()
            .id_salt("search_artists_row")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for art in artists.iter().take(12) {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(130.0, 162.0), Sense::click());
                        let ht = ui.ctx().animate_bool(resp.id, resp.hovered());
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(14),
                            blend(colors.bg_surface, colors.bg_elevated, ht),
                        );
                        ui.painter().rect_stroke(
                            r,
                            CornerRadius::same(14),
                            Stroke::new(1.0_f32, colors.border),
                            egui::StrokeKind::Inside,
                        );
                        let cov = Rect::from_min_size(r.min + Vec2::new(15.0, 12.0), Vec2::splat(100.0));
                        draw_cover_art(
                            ui,
                            cov,
                            50,
                            art.cover_url.as_deref(),
                            None,
                            &art.name,
                            images,
                            false,
                            false,
                            0.0,
                            colors,
                        );
                        let clip = Rect::from_min_max(
                            Pos2::new(r.left() + 8.0, cov.bottom() + 8.0),
                            Pos2::new(r.right() - 8.0, r.bottom() - 6.0),
                        );
                        ui.painter().with_clip_rect(clip).text(
                            clip.center(),
                            Align2::CENTER_CENTER,
                            &art.name,
                            FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
                            colors.text_primary,
                        );
                        if resp.clicked() {
                            state.navigate(
                                NavTab::Artist {
                                    name: art.name.clone(),
                                    id: Some(art.id.clone()),
                                },
                                backend,
                            );
                        }
                    }
                });
            });
        ui.add_space(18.0);
    }

    // Tracks list
    if !state.search_tracks.is_empty() {
        ui.label(
            egui::RichText::new(format!("Треки ({})", state.search_tracks.len()))
                .font(FontId::new(17.5, egui::FontFamily::Name("semibold".into())))
                .color(colors.text_primary),
        );
        ui.add_space(8.0);
        let tracks = state.search_tracks.clone();
        render_track_list(ui, &tracks, false, None, state, backend, images, colors);
    } else if state.search_artists.is_empty() {
        ui.label(
            egui::RichText::new("Ничего не найдено. Попробуйте другой запрос или источник.")
                .size(14.0)
                .color(colors.text_muted),
        );
    }
}
