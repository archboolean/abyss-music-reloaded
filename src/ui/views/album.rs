use egui::{Color32, CornerRadius, FontId, Pos2, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{AppState, NavTab};
use crate::ui::anim::paint_shimmer;
use crate::ui::design_system::FontRole;
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::{accent_button, draw_cover_art};

fn plural_tracks(n: usize) -> &'static str {
    let m100 = n % 100;
    let m10 = n % 10;
    if (11..=14).contains(&m100) {
        "треков"
    } else if m10 == 1 {
        "трек"
    } else if (2..=4).contains(&m10) {
        "трека"
    } else {
        "треков"
    }
}

fn format_total_duration(total_secs: u64) -> String {
    let total_mins = total_secs / 60;
    let hrs = total_mins / 60;
    let mins = total_mins % 60;
    if hrs > 0 {
        format!("{} ч {} мин", hrs, mins)
    } else {
        format!("{} мин", mins)
    }
}

pub fn show_album_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    if state.album_loading {
        let time = ui.ctx().input(|i| i.time);
        let (r, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
        paint_shimmer(ui.painter(), r, colors.bg_surface, time);
        ui.add_space(16.0);
        for _ in 0..5 {
            let (tr, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::hover());
            paint_shimmer(ui.painter(), tr, colors.bg_surface, time);
            ui.add_space(6.0);
        }
        return;
    }

    if let Some(ref err) = state.album_error {
        ui.label(egui::RichText::new(err).color(colors.danger).size(15.0));
        return;
    }

    let Some(album) = state.album_details.clone() else {
        return;
    };

    // Adaptive dominant color from album cover art
    let dom = album
        .cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    let (hdr_r, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
    let radius = CornerRadius::same(18);
    ui.painter()
        .rect_filled(hdr_r, radius, blend(colors.bg_surface, dom, 0.20));
    // Soft ambient radial glow strictly inside the rounded banner bounds
    {
        let p = ui.painter().with_clip_rect(hdr_r.shrink(2.0));
        p.circle_filled(
            Pos2::new(hdr_r.left() + 140.0, hdr_r.center().y),
            88.0,
            with_alpha(dom, 34),
        );
        p.circle_filled(
            Pos2::new(hdr_r.right() - 120.0, hdr_r.center().y + 12.0),
            76.0,
            with_alpha(colors.accent2, 22),
        );
    }
    ui.painter().rect_stroke(
        hdr_r,
        radius,
        Stroke::new(1.0_f32, blend(colors.border, with_alpha(dom, 95), 0.30)),
        egui::StrokeKind::Inside,
    );

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(22.0)));
    hdr_ui.horizontal_centered(|ui| {
        let (cov_r, cov_resp) = ui.allocate_exact_size(Vec2::splat(142.0), Sense::click());
        draw_cover_art(
            ui,
            cov_r,
            14,
            album.cover_url.as_deref(),
            None,
            &album.title,
            images,
            false,
            false,
            0.0,
            colors,
        );
        ui.painter().rect_stroke(
            cov_r,
            CornerRadius::same(14),
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 20)),
            egui::StrokeKind::Inside,
        );
        if cov_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            if let Some(first) = album.tracks.first().cloned() {
                state.is_wave_active = false;
                state.play_track_in_queue(first, Some(album.tracks.clone()), false, backend);
            }
        }

        ui.add_space(22.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(
                egui::RichText::new("АЛЬБОМ")
                    .font(FontId::new(11.5, egui::FontFamily::Name("semibold".into())))
                    .color(colors.accent),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&album.title)
                        .font(FontId::new(28.0, egui::FontFamily::Name("bold".into())))
                        .color(colors.text_primary),
                )
                .truncate(),
            );
            let artist_resp = ui
                .add(
                    egui::Label::new(
                        egui::RichText::new(&album.artist)
                            .font(FontId::new(14.0, egui::FontFamily::Name("semibold".into())))
                            .color(colors.text_secondary),
                    )
                    .sense(Sense::click())
                    .truncate(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if artist_resp.clicked() {
                state.navigate(
                    NavTab::Artist {
                        name: album.artist.clone(),
                        id: album.artist_id.clone(),
                    },
                    backend,
                );
            }

            let total_secs: u64 = album.tracks.iter().map(|t| t.duration_seconds).sum();
            let dur = format_total_duration(total_secs);
            let n = album.tracks.len();
            let meta = if let Some(yr) = album.year {
                format!("{} • {} {} • {}", yr, n, plural_tracks(n), dur)
            } else {
                format!("{} {} • {}", n, plural_tracks(n), dur)
            };
            ui.label(FontRole::Caption.text(meta, colors.text_muted));

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if accent_button(ui, "Слушать альбом", Some(Icon::Play), colors)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    if let Some(first) = album.tracks.first().cloned() {
                        state.is_wave_active = false;
                        state.play_track_in_queue(
                            first,
                            Some(album.tracks.clone()),
                            false,
                            backend,
                        );
                    }
                }
            });
        });
    });

    ui.add_space(18.0);
    if album.tracks.is_empty() {
        ui.add_space(16.0);
        ui.label(FontRole::Body.text("Треки альбома не найдены", colors.text_muted));
    } else {
        render_track_list(ui, &album.tracks, false, None, state, backend, images, colors);
    }
}
