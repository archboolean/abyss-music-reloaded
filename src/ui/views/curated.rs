use egui::{Align2, CornerRadius, FontId, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{AppState, NavTab};
use crate::ui::design_system::FontRole;
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::draw_cover_art;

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

    // Кнопка «← Назад» как на скрине 11
    if ui
        .add(
            egui::Button::new(FontRole::Caption.text("←  Назад", colors.text_secondary))
                .fill(colors.bg_elevated)
                .stroke(Stroke::new(1.0_f32, colors.border))
                .corner_radius(CornerRadius::same(10))
                .min_size(Vec2::new(88.0, 32.0)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        state.navigate(NavTab::Home, backend);
        return;
    }
    ui.add_space(12.0);

    let total_secs: u64 = playlist.tracks.iter().map(|t| t.duration_seconds).sum();
    let total_mins = total_secs / 60;
    let hrs = total_mins / 60;
    let mins = total_mins % 60;
    let dur = if hrs > 0 {
        format!("{} ч {} мин", hrs, mins)
    } else {
        format!("{} мин", mins)
    };

    let (hdr_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
    ui.painter().rect_filled(
        hdr_r,
        CornerRadius::same(18),
        blend(colors.bg_surface, colors.accent, 0.14),
    );
    ui.painter().rect_stroke(
        hdr_r,
        CornerRadius::same(18),
        Stroke::new(1.0_f32, colors.border),
        egui::StrokeKind::Inside,
    );

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(22.0)));
    hdr_ui.horizontal_centered(|ui| {
        let (cov_r, _) = ui.allocate_exact_size(Vec2::splat(142.0), Sense::hover());
        draw_cover_art(
            ui,
            cov_r,
            14,
            playlist.cover_url.as_deref(),
            Some(&playlist.cover_key),
            &playlist.title,
            images,
            false,
            false,
            0.0,
            colors,
        );
        ui.add_space(20.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(
                egui::RichText::new(&playlist.badge)
                    .font(FontId::new(11.5, egui::FontFamily::Name("semibold".into())))
                    .color(colors.accent),
            );
            ui.label(
                egui::RichText::new(&playlist.title)
                    .font(FontId::new(28.0, egui::FontFamily::Name("bold".into())))
                    .color(colors.text_primary),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&playlist.description)
                        .size(13.0)
                        .color(colors.text_secondary),
                )
                .truncate(),
            );
            ui.label(FontRole::Micro.text(
                format!(
                    "{} {} • {} • Общедоступный плейлист",
                    playlist.tracks.len(),
                    plural_tracks(playlist.tracks.len()),
                    dur
                ),
                colors.text_muted,
            ));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                // Белая кнопка «▶ Слушать» (1:1 со скрином 11)
                let (pr, presp) = ui.allocate_exact_size(Vec2::new(110.0, 34.0), Sense::click());
                ui.painter()
                    .rect_filled(pr, CornerRadius::same(10), colors.contrast_btn_bg);
                ui.painter().text(
                    pr.center(),
                    Align2::CENTER_CENTER,
                    "▶  Слушать",
                    FontRole::Card.font_id(),
                    colors.contrast_btn_fg,
                );
                if presp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    if let Some(first) = playlist.tracks.first().cloned() {
                        state.is_wave_active = false;
                        state.play_track_in_queue(first, Some(playlist.tracks.clone()), false, backend);
                    }
                }

                // «Перемешать»
                if ui
                    .add(
                        egui::Button::new(FontRole::Caption.text("Перемешать", colors.text_primary))
                            .fill(colors.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, colors.border))
                            .corner_radius(CornerRadius::same(10))
                            .min_size(Vec2::new(112.0, 34.0)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    if !playlist.tracks.is_empty() {
                        state.is_wave_active = false;
                        state.shuffle_enabled = true;
                        let idx = (crate::backend::db::now_unix_ms() as usize) % playlist.tracks.len();
                        let first = playlist.tracks[idx].clone();
                        state.play_track_in_queue(first, Some(playlist.tracks.clone()), false, backend);
                    }
                }

                // «+ В мою коллекцию»
                if ui
                    .add(
                        egui::Button::new(FontRole::Caption.text("+  В мою коллекцию", colors.text_primary))
                            .fill(colors.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, colors.border))
                            .corner_radius(CornerRadius::same(10))
                            .min_size(Vec2::new(152.0, 34.0)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let pid = format!("pl-{}", crate::backend::db::now_unix_ms());
                    if let Ok(mut pl) = backend.create_playlist(&pid, &playlist.title) {
                        for tr in &playlist.tracks {
                            if backend.add_track_to_playlist(&pid, tr).is_ok() {
                                pl.track_ids.push(tr.id.clone());
                            }
                        }
                        state.playlists.push(pl);
                        state.push_toast(
                            ToastKind::Success,
                            format!("«{}» добавлен в вашу коллекцию", playlist.title),
                        );
                    }
                }
            });
        });
    });

    let _ = Icon::Play;
    ui.add_space(16.0);
    render_track_list(ui, &playlist.tracks, false, None, state, backend, images, colors);
}
