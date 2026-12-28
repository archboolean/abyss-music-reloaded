use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{AppState, NavTab, StatsSubTab};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_ambient_glow_shader, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::draw_cover_art;

fn format_minutes_num(total_secs: u64) -> String {
    let mins = total_secs / 60;
    if total_secs > 0 && mins == 0 {
        "< 1".to_string()
    } else {
        // Разделитель тысяч пробелом (`1 778`) как в прошлой версии
        let s = mins.to_string();
        let mut out = String::new();
        for (i, ch) in s.chars().rev().enumerate() {
            if i > 0 && i % 3 == 0 {
                out.push(' ');
            }
            out.push(ch);
        }
        out.chars().rev().collect()
    }
}

fn format_minutes_lbl(total_secs: u64) -> String {
    let mins = total_secs / 60;
    if total_secs == 0 {
        "0 мин".to_string()
    } else if mins == 0 {
        "< 1 мин".to_string()
    } else {
        format!("{} мин", mins)
    }
}

/// Exact 1:1 Stats View matching `src/components/stats_view.tsx` (аватарки, обложки, вкладки в шапке, плашки мин)
pub fn show_stats_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    if state.stats_loading {
        ui.add_space(24.0);
        ui.label(FontRole::Body.text("Загрузка статистики...", colors.text_muted));
        return;
    }

    let Some(ov) = state.stats_overview.clone() else {
        ui.add_space(24.0);
        ui.label(FontRole::Body.text(
            "Пока нет данных о прослушиваниях. Включите музыку, и статистика появится автоматически!",
            colors.text_muted,
        ));
        return;
    };

    // ── .stats-hero-card (со встроенными вкладками «Топ артистов» / «Топ треков» как в старой версии!) ──
    let (hero_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
    let time = ui.ctx().input(|i| i.time) as f32;
    paint_ambient_glow_shader(
        ui.painter(),
        hero_r,
        shaders,
        time,
        RadiusToken::Lg.px(),
        colors.bg_surface,
        colors.accent,
        colors.accent2,
        BorderKind::Subtle.color(colors, 0.0),
        0.22,
    );

    let mut hero = ui.new_child(egui::UiBuilder::new().max_rect(hero_r.shrink(22.0)));
    hero.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                draw_icon(ui.painter(), ic_r, Icon::Stats, colors.accent);
                ui.label(FontRole::Eyebrow.text(
                    format!("Статистика прослушиваний • {}", ov.selected_year),
                    colors.text_secondary,
                ));
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format_minutes_num(ov.total_seconds))
                        .font(FontId::new(40.0, egui::FontFamily::Name("extrabold".into())))
                        .color(colors.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("мин")
                        .font(FontId::new(18.0, egui::FontFamily::Name("semibold".into())))
                        .color(colors.text_muted),
                );
            });
            ui.label(FontRole::Caption.text(
                format!(
                    "Общее время прослушивания за {} год • Исполнителей: {} • Треков: {}",
                    ov.selected_year,
                    ov.top_artists.len(),
                    ov.top_tracks.len()
                ),
                colors.text_muted,
            ));

            ui.add_space(12.0);
            // Встроенная пилюля переключения вкладок «Топ артистов [100]» / «Топ треков [100]»
            egui::Frame::NONE
                .fill(with_alpha(colors.bg_base, 145))
                .stroke(Stroke::new(1.0_f32, colors.border))
                .corner_radius(CornerRadius::same(18))
                .inner_margin(egui::Margin::same(3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (tab, label, count) in [
                            (StatsSubTab::Artists, "Топ артистов", ov.top_artists.len()),
                            (StatsSubTab::Tracks, "Топ треков", ov.top_tracks.len()),
                        ] {
                            let active = state.stats_sub_tab == tab;
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(152.0, 30.0), Sense::click());
                            if active {
                                ui.painter().rect_filled(
                                    r,
                                    CornerRadius::same(15),
                                    colors.bg_elevated,
                                );
                            }
                            ui.painter().text(
                                Pos2::new(r.left() + 14.0, r.center().y),
                                Align2::LEFT_CENTER,
                                label,
                                FontRole::Caption.font_id(),
                                if active { colors.text_primary } else { colors.text_muted },
                            );
                            let badge_r = Rect::from_center_size(
                                Pos2::new(r.right() - 22.0, r.center().y),
                                Vec2::new(28.0, 18.0),
                            );
                            ui.painter().rect_filled(
                                badge_r,
                                CornerRadius::same(9),
                                with_alpha(Color32::WHITE, if active { 22 } else { 12 }),
                            );
                            ui.painter().text(
                                badge_r.center(),
                                Align2::CENTER_CENTER,
                                count.to_string(),
                                FontId::new(10.5, egui::FontFamily::Name("semibold".into())),
                                if active { colors.text_primary } else { colors.text_muted },
                            );
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                state.stats_sub_tab = tab;
                            }
                        }
                    });
                });
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            for &yr in ov.available_years.iter().rev() {
                let active = yr == ov.selected_year;
                let (r, resp) = ui.allocate_exact_size(Vec2::new(62.0, 30.0), Sense::click());
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same(15),
                    if active {
                        colors.contrast_btn_bg
                    } else {
                        colors.bg_elevated
                    },
                );
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    yr.to_string(),
                    FontRole::Card.font_id(),
                    if active {
                        colors.contrast_btn_fg
                    } else {
                        colors.text_secondary
                    },
                );
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    && !active
                {
                    state.stats_loading = true;
                    backend.load_stats_async(Some(yr));
                }
            }
        });
    });

    ui.add_space(16.0);

    match state.stats_sub_tab {
        StatsSubTab::Artists => {
            let max_sec = ov.top_artists.first().map(|a| a.total_seconds).unwrap_or(1).max(1);
            for (i, art) in ov.top_artists.iter().enumerate() {
                let frac = (art.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("stat_art").with(i),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                ui.painter().rect_filled(
                    r,
                    RadiusToken::Md.corner(),
                    blend(colors.bg_surface, colors.bg_elevated, ht),
                );
                ui.painter().rect_stroke(
                    r,
                    RadiusToken::Md.corner(),
                    BorderKind::Glow.stroke(colors, ht),
                    egui::StrokeKind::Inside,
                );

                // Номер ранга (1, 2, 3...)
                ui.painter().text(
                    Pos2::new(r.left() + 24.0, r.center().y),
                    Align2::CENTER_CENTER,
                    format!("{}", i + 1),
                    FontRole::Card.font_id(),
                    colors.accent,
                );

                // Круглая аватарка артиста (38x38, radius 19) с фоллбэком на обложку трека этого артиста
                let fallback_cover = art.cover_url.as_deref().or_else(|| {
                    let needle = art.artist_name.to_lowercase();
                    ov.top_tracks
                        .iter()
                        .find(|t| t.track.artist.to_lowercase().contains(&needle))
                        .and_then(|t| t.track.cover_url.as_deref())
                });
                let av_r = Rect::from_center_size(
                    Pos2::new(r.left() + 62.0, r.center().y),
                    Vec2::splat(38.0),
                );
                draw_cover_art(
                    ui,
                    av_r,
                    19,
                    fallback_cover,
                    None,
                    &art.artist_name,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );

                // Имя артиста + полоска прогресса справа от аватарки (до плашки с минутами)
                let text_x = av_r.right() + 14.0;
                let pill_w = 88.0;
                let bar_max_w = (r.right() - pill_w - 28.0 - text_x).max(60.0);

                ui.painter().text(
                    Pos2::new(text_x, r.top() + 21.0),
                    Align2::LEFT_CENTER,
                    &art.artist_name,
                    FontRole::Card.font_id(),
                    colors.text_primary,
                );

                let track_bar_r = Rect::from_min_size(
                    Pos2::new(text_x, r.top() + 38.0),
                    Vec2::new(bar_max_w, 4.0),
                );
                ui.painter().rect_filled(
                    track_bar_r,
                    CornerRadius::same(2),
                    with_alpha(Color32::WHITE, 14),
                );
                let fill_bar_r = Rect::from_min_size(
                    track_bar_r.min,
                    Vec2::new((bar_max_w * frac).max(8.0), 4.0),
                );
                ui.painter().rect_filled(
                    fill_bar_r,
                    CornerRadius::same(2),
                    colors.accent,
                );

                // Правая плашка `🕒 108 мин`
                let pill_r = Rect::from_center_size(
                    Pos2::new(r.right() - pill_w * 0.5 - 14.0, r.center().y),
                    Vec2::new(pill_w, 28.0),
                );
                ui.painter().rect_filled(pill_r, CornerRadius::same(14), colors.bg_elevated);
                ui.painter().rect_stroke(
                    pill_r,
                    CornerRadius::same(14),
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(pill_r.left() + 14.0, pill_r.center().y),
                        Vec2::splat(12.0),
                    ),
                    Icon::Clock,
                    colors.text_muted,
                );
                ui.painter().text(
                    Pos2::new(pill_r.right() - 10.0, pill_r.center().y),
                    Align2::RIGHT_CENTER,
                    format_minutes_lbl(art.total_seconds),
                    FontRole::Micro.font_id(),
                    colors.text_secondary,
                );

                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.navigate(
                        NavTab::Artist {
                            name: art.artist_name.clone(),
                            id: art.artist_id.clone(),
                        },
                        backend,
                    );
                }
                ui.add_space(6.0);
            }
        }
        StatsSubTab::Tracks => {
            let max_sec = ov.top_tracks.first().map(|t| t.total_seconds).unwrap_or(1).max(1);
            let queue: Vec<_> = ov.top_tracks.iter().map(|t| t.track.clone()).collect();
            for (i, t) in ov.top_tracks.iter().enumerate() {
                let frac = (t.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 62.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("stat_tr").with(i),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                ui.painter().rect_filled(
                    r,
                    RadiusToken::Md.corner(),
                    blend(colors.bg_surface, colors.bg_elevated, ht),
                );
                ui.painter().rect_stroke(
                    r,
                    RadiusToken::Md.corner(),
                    BorderKind::Glow.stroke(colors, ht),
                    egui::StrokeKind::Inside,
                );

                ui.painter().text(
                    Pos2::new(r.left() + 24.0, r.center().y),
                    Align2::CENTER_CENTER,
                    format!("{}", i + 1),
                    FontRole::Card.font_id(),
                    colors.accent,
                );

                // Квадратная скруглённая обложка трека (38x38, radius 8)
                let cov_r = Rect::from_center_size(
                    Pos2::new(r.left() + 62.0, r.center().y),
                    Vec2::splat(38.0),
                );
                draw_cover_art(
                    ui,
                    cov_r,
                    8,
                    t.track.cover_url.as_deref(),
                    None,
                    &t.track.title,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );

                let text_x = cov_r.right() + 14.0;
                let pill_w = 88.0;
                let bar_max_w = (r.right() - pill_w - 28.0 - text_x).max(60.0);

                let title_clip = Rect::from_min_size(
                    Pos2::new(text_x, r.top() + 8.0),
                    Vec2::new(bar_max_w, 22.0),
                );
                ui.painter().with_clip_rect(title_clip).text(
                    Pos2::new(text_x, r.top() + 20.0),
                    Align2::LEFT_CENTER,
                    format!("{} — {}", t.track.artist, t.track.title),
                    FontRole::Card.font_id(),
                    colors.text_primary,
                );

                let track_bar_r = Rect::from_min_size(
                    Pos2::new(text_x, r.top() + 38.0),
                    Vec2::new(bar_max_w, 4.0),
                );
                ui.painter().rect_filled(
                    track_bar_r,
                    CornerRadius::same(2),
                    with_alpha(Color32::WHITE, 14),
                );
                let fill_bar_r = Rect::from_min_size(
                    track_bar_r.min,
                    Vec2::new((bar_max_w * frac).max(8.0), 4.0),
                );
                ui.painter().rect_filled(
                    fill_bar_r,
                    CornerRadius::same(2),
                    colors.accent,
                );

                let pill_r = Rect::from_center_size(
                    Pos2::new(r.right() - pill_w * 0.5 - 14.0, r.center().y),
                    Vec2::new(pill_w, 28.0),
                );
                ui.painter().rect_filled(pill_r, CornerRadius::same(14), colors.bg_elevated);
                ui.painter().rect_stroke(
                    pill_r,
                    CornerRadius::same(14),
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(pill_r.left() + 14.0, pill_r.center().y),
                        Vec2::splat(12.0),
                    ),
                    Icon::Clock,
                    colors.text_muted,
                );
                ui.painter().text(
                    Pos2::new(pill_r.right() - 10.0, pill_r.center().y),
                    Align2::RIGHT_CENTER,
                    format_minutes_lbl(t.total_seconds),
                    FontRole::Micro.font_id(),
                    colors.text_secondary,
                );

                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.play_track_in_queue(t.track.clone(), Some(queue.clone()), false, backend);
                }
                ui.add_space(6.0);
            }
        }
    }
}
