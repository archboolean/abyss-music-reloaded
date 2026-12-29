use egui::{Align2, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{AppState, NavTab};
use crate::ui::anim::{paint_diagonal_gradient, paint_shimmer};
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::{accent_button, draw_cover_art};

pub fn show_artist_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    if state.artist_loading {
        let time = ui.ctx().input(|i| i.time);
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 170.0), Sense::hover());
        paint_shimmer(ui.painter(), r, colors.bg_surface, time);
        ui.add_space(14.0);
        for _ in 0..5 {
            let (tr, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::hover());
            paint_shimmer(ui.painter(), tr, colors.bg_surface, time);
            ui.add_space(6.0);
        }
        return;
    }

    if let Some(ref err) = state.artist_error {
        ui.label(egui::RichText::new(err).color(colors.danger).size(15.0));
        return;
    }

    let Some(profile) = state.artist_profile.clone() else {
        return;
    };

    // Adaptive banner colored from artist's cover art
    let dom = profile
        .cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    let (hdr_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 184.0), Sense::hover());
    paint_diagonal_gradient(ui.painter(), hdr_r, with_alpha(dom, 110), with_alpha(colors.bg_base, 220));
    ui.painter().rect_stroke(
        hdr_r,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, colors.border),
        egui::StrokeKind::Inside,
    );

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(20.0)));
    hdr_ui.horizontal(|ui| {
        let (cov_r, _) = ui.allocate_exact_size(Vec2::splat(142.0), Sense::hover());
        draw_cover_art(
            ui,
            cov_r,
            71,
            profile.cover_url.as_deref(),
            None,
            &profile.name,
            images,
            false,
            false,
            0.0,
            colors,
        );
        ui.add_space(18.0);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new("ИСПОЛНИТЕЛЬ").size(11.0).color(colors.text_secondary));
            ui.label(
                egui::RichText::new(&profile.name)
                    .font(FontId::new(30.0, egui::FontFamily::Name("bold".into())))
                    .color(colors.text_primary),
            );
            let meta = if profile.monthly_listeners > 0 {
                format!(
                    "{} слушателей в месяц • {} треков • {} альбомов",
                    profile.monthly_listeners, profile.tracks_count, profile.albums_count
                )
            } else {
                format!("{} треков • {} альбомов", profile.tracks_count, profile.albums_count)
            };
            ui.label(egui::RichText::new(meta).size(13.0).color(colors.text_secondary));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if accent_button(ui, "Популярное", Some(Icon::Play), colors).clicked() {
                    if let Some(first) = profile.popular_tracks.first().cloned() {
                        state.is_wave_active = false;
                        state.play_track_in_queue(
                            first,
                            Some(profile.popular_tracks.clone()),
                            false,
                            backend,
                        );
                    }
                }
                ui.add_space(8.0);
                if ui
                    .add(
                        egui::Button::new("Волна по артисту")
                            .corner_radius(CornerRadius::same(18))
                            .min_size(Vec2::new(142.0, 36.0)),
                    )
                    .clicked()
                {
                    state.wave_generation += 1;
                    state.is_wave_active = true;
                    state.wave_loading = true;
                    backend.load_artist_wave_async(
                        Some(profile.id.clone()),
                        profile.name.clone(),
                        None,
                        state.wave_generation,
                    );
                }
            });
        });
    });

    // Popular Tracks
    if !profile.popular_tracks.is_empty() {
        ui.add_space(20.0);
        ui.label(
            egui::RichText::new("Популярные треки")
                .font(FontId::new(19.0, egui::FontFamily::Name("bold".into())))
                .color(colors.text_primary),
        );
        ui.add_space(8.0);
        render_track_list(ui, &profile.popular_tracks, false, None, state, backend, images, colors);
    }

    // Albums
    if !profile.albums.is_empty() {
        ui.add_space(22.0);
        ui.label(
            egui::RichText::new("Альбомы и синглы")
                .font(FontId::new(19.0, egui::FontFamily::Name("bold".into())))
                .color(colors.text_primary),
        );
        ui.add_space(10.0);
        egui::ScrollArea::horizontal()
            .id_salt("artist_albums_scroll")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for alb in profile.albums.iter().take(20) {
                        let (r, resp) = ui.allocate_exact_size(Vec2::new(152.0, 200.0), Sense::click());
                        let ht = ui.ctx().animate_bool(resp.id, resp.hovered());
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(12),
                            blend(colors.bg_surface, colors.bg_elevated, ht),
                        );
                        let cov = Rect::from_min_size(r.min + Vec2::new(10.0, 10.0), Vec2::splat(132.0));
                        draw_cover_art(
                            ui,
                            cov,
                            8,
                            alb.cover_url.as_deref(),
                            None,
                            &alb.title,
                            images,
                            false,
                            false,
                            0.0,
                            colors,
                        );
                        let clip = Rect::from_min_max(
                            Pos2::new(r.left() + 10.0, cov.bottom() + 6.0),
                            Pos2::new(r.right() - 10.0, r.bottom() - 6.0),
                        );
                        let p = ui.painter().with_clip_rect(clip);
                        p.text(
                            Pos2::new(clip.left(), clip.top() + 10.0),
                            Align2::LEFT_CENTER,
                            &alb.title,
                            FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
                            colors.text_primary,
                        );
                        let sub = alb
                            .year
                            .map(|y| y.to_string())
                            .unwrap_or_else(|| alb.album_type.clone());
                        p.text(
                            Pos2::new(clip.left(), clip.top() + 28.0),
                            Align2::LEFT_CENTER,
                            sub,
                            FontId::proportional(11.5),
                            colors.text_muted,
                        );
                        if resp.clicked() {
                            state.navigate(
                                NavTab::Album {
                                    name: alb.title.clone(),
                                    artist: Some(profile.name.clone()),
                                    id: Some(alb.id.clone()),
                                },
                                backend,
                            );
                        }
                    }
                });
            });
    }

    // Similar Artists
    if !profile.similar_artists.is_empty() {
        ui.add_space(22.0);
        ui.label(
            egui::RichText::new("Похожие исполнители")
                .font(FontId::new(19.0, egui::FontFamily::Name("bold".into())))
                .color(colors.text_primary),
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
            for sim in profile.similar_artists.iter().take(10) {
                if ui
                    .add(
                        egui::Button::new(&sim.name)
                            .corner_radius(CornerRadius::same(16))
                            .min_size(Vec2::new(0.0, 32.0)),
                    )
                    .clicked()
                {
                    state.navigate(
                        NavTab::Artist {
                            name: sim.name.clone(),
                            id: Some(sim.id.clone()),
                        },
                        backend,
                    );
                }
            }
        });
    }
}
