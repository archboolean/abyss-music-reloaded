use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab, StatsSubTab};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_ambient_glow_shader, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::format_number_spaced;
use crate::ui::widgets::draw_cover_art;

fn format_minutes_num(total_secs: u64) -> String {
    let mins = total_secs / 60;
    if total_secs > 0 && mins == 0 {
        "< 1".to_string()
    } else {
        format_number_spaced(mins)
    }
}

fn format_minutes_lbl(total_secs: u64) -> String {
    let mins = total_secs / 60;
    if total_secs == 0 {
        "0 мин".to_string()
    } else if mins == 0 {
        "< 1 мин".to_string()
    } else {
        format!("{} мин", format_number_spaced(mins))
    }
}

/// Exact 1:1 Stats View matching `src/components/stats_view.tsx`
pub fn show_stats_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    if state.stats_loading && state.stats_overview.is_none() {
        ui.add_space(24.0);
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 28))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(FontRole::Body.text(
                        "Загрузка статистики прослушиваний...",
                        colors.text_muted,
                    ));
                });
            });
        return;
    }

    let Some(ov) = state.stats_overview.clone() else {
        ui.add_space(24.0);
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 28))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(FontRole::Body.text(
                        "Пока нет данных о прослушиваниях. Включите музыку, и статистика появится автоматически!",
                        colors.text_muted,
                    ));
                });
            });
        return;
    };

    let is_archived_year = ov.selected_year < ov.current_year;

    // ── .stats-hero-card (calm dark GPU ambient card with huge minutes + year pills on right!) ──
    let (hero_r, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 166.0), Sense::hover());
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
        0.18,
    );

    let mut hero = ui.new_child(egui::UiBuilder::new().max_rect(hero_r.shrink(22.0)));
    hero.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 7.0;
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                draw_icon(ui.painter(), ic_r, Icon::Stats, colors.accent);
                ui.label(FontRole::Eyebrow.text(
                    format!("Статистика прослушиваний • {}", ov.selected_year),
                    colors.text_secondary,
                ));
                if is_archived_year {
                    egui::Frame::NONE
                        .fill(with_alpha(colors.accent, 34))
                        .stroke(Stroke::new(1.0_f32, with_alpha(colors.accent, 95)))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("Архив")
                                    .font(FontId::new(
                                        10.5,
                                        egui::FontFamily::Name("semibold".into()),
                                    ))
                                    .color(colors.accent),
                            );
                        });
                }
            });
            ui.add_space(6.0);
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
            let sub_text = if is_archived_year {
                format!(
                    "Архив за {} год • Исполнителей: {} • Треков: {}",
                    ov.selected_year,
                    ov.top_artists.len(),
                    ov.top_tracks.len()
                )
            } else {
                format!(
                    "Общее время прослушивания за {} год • Исполнителей: {} • Треков: {}",
                    ov.selected_year,
                    ov.top_artists.len(),
                    ov.top_tracks.len()
                )
            };
            ui.label(FontRole::Caption.text(sub_text, colors.text_muted));
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let years: Vec<i32> = if ov.available_years.is_empty() {
                vec![ov.selected_year]
            } else {
                ov.available_years.clone()
            };
            for &yr in years.iter().rev() {
                let active = yr == ov.selected_year;
                let is_yr_archive = yr < ov.current_year;
                let pill_w = if is_yr_archive { 74.0 } else { 62.0 };
                let (r, resp) = ui.allocate_exact_size(Vec2::new(pill_w, 30.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("stat_yr_pill").with(yr),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same(10),
                    if active {
                        colors.contrast_btn_bg
                    } else {
                        blend(colors.bg_elevated, Color32::WHITE, ht * 0.07)
                    },
                );
                if !active {
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(10),
                        BorderKind::Glow.stroke(colors, ht),
                        egui::StrokeKind::Inside,
                    );
                }
                let fg = if active {
                    colors.contrast_btn_fg
                } else {
                    colors.text_secondary
                };
                if is_yr_archive {
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(
                            Pos2::new(r.left() + 15.0, r.center().y),
                            Vec2::splat(11.5),
                        ),
                        Icon::Clock,
                        fg,
                    );
                    ui.painter().text(
                        Pos2::new(r.left() + 26.0, r.center().y),
                        Align2::LEFT_CENTER,
                        yr.to_string(),
                        FontRole::Card.font_id(),
                        fg,
                    );
                } else {
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        yr.to_string(),
                        FontRole::Card.font_id(),
                        fg,
                    );
                }
                let tip = if is_yr_archive {
                    format!("Архив за {} год", yr)
                } else {
                    format!("Текущий {} год", yr)
                };
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tip)
                    .clicked()
                    && !active
                {
                    state.stats_loading = true;
                    backend.load_stats_async(Some(yr));
                }
            }
        });
    });

    ui.add_space(18.0);

    // Segmented sub-tabs (`Топ артистов N` | `Топ треков M`)
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        for (tab, icon, label, count) in [
            (
                StatsSubTab::Artists,
                Icon::User,
                "Топ артистов",
                ov.top_artists.len(),
            ),
            (
                StatsSubTab::Tracks,
                Icon::Music,
                "Топ треков",
                ov.top_tracks.len(),
            ),
        ] {
            let active = state.stats_sub_tab == tab;
            let (r, resp) = ui.allocate_exact_size(Vec2::new(178.0, 36.0), Sense::click());
            let ht = MotionSpec::animate_bool(
                ui,
                Id::new("stat_sub_tab").with(label),
                resp.hovered(),
                MotionPreset::InteractivePress,
            );
            ui.painter().rect_filled(
                r,
                CornerRadius::same(11),
                if active {
                    colors.bg_elevated
                } else {
                    with_alpha(colors.bg_elevated, (80.0 * ht) as u8)
                },
            );
            if active {
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(11),
                    Stroke::new(1.0_f32, colors.border_hover),
                    egui::StrokeKind::Inside,
                );
            }
            let fg = if active {
                colors.text_primary
            } else {
                blend(colors.text_muted, colors.text_primary, ht)
            };
            draw_icon(
                ui.painter(),
                Rect::from_center_size(Pos2::new(r.left() + 19.0, r.center().y), Vec2::splat(14.5)),
                icon,
                if active { colors.accent } else { fg },
            );
            ui.painter().text(
                Pos2::new(r.left() + 34.0, r.center().y),
                Align2::LEFT_CENTER,
                label,
                FontRole::Card.font_id(),
                fg,
            );
            let cnt_str = count.to_string();
            let cnt_r = Rect::from_center_size(
                Pos2::new(r.right() - 22.0, r.center().y),
                Vec2::new(28.0, 19.0),
            );
            ui.painter().rect_filled(
                cnt_r,
                CornerRadius::same(9),
                if active {
                    with_alpha(colors.accent, 36)
                } else {
                    with_alpha(colors.text_muted, 24)
                },
            );
            ui.painter().text(
                cnt_r.center(),
                Align2::CENTER_CENTER,
                cnt_str,
                FontRole::Micro.font_id(),
                if active {
                    colors.accent
                } else {
                    colors.text_muted
                },
            );
            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                state.stats_sub_tab = tab;
            }
        }
    });

    ui.add_space(12.0);

    match state.stats_sub_tab {
        StatsSubTab::Artists => {
            if ov.top_artists.is_empty() {
                egui::Frame::NONE
                    .fill(colors.bg_surface)
                    .stroke(Stroke::new(1.0_f32, colors.border))
                    .corner_radius(RadiusToken::Lg.corner())
                    .inner_margin(egui::Margin::symmetric(24, 28))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            let (ic_r, _) =
                                ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                            draw_icon(ui.painter(), ic_r, Icon::User, colors.text_muted);
                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "Пока нет прослушанных артистов за {} год",
                                    ov.selected_year
                                ))
                                .font(FontId::new(16.0, egui::FontFamily::Name("semibold".into())))
                                .color(colors.text_primary),
                            );
                            ui.add_space(4.0);
                            ui.label(FontRole::Caption.text(
                                "Включайте музыку — прослушанные минуты автоматически появятся здесь и сохранятся в годовую статистику.",
                                colors.text_muted,
                            ));
                        });
                    });
                return;
            }

            let max_sec = ov
                .top_artists
                .first()
                .map(|a| a.total_seconds)
                .unwrap_or(1)
                .max(1);

            for (i, art) in ov.top_artists.iter().take(100).enumerate() {
                let frac = (art.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("stat_art").with((ov.selected_year, i)),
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

                // Rank number
                ui.painter().text(
                    Pos2::new(r.left() + 26.0, r.center().y),
                    Align2::CENTER_CENTER,
                    format!("{}", i + 1),
                    FontRole::Card.font_id(),
                    if i < 3 {
                        colors.accent
                    } else {
                        colors.text_muted
                    },
                );

                // Resolve artist cover (DB cover_url -> fallback to matching track cover)
                let fallback_cov = if art.cover_url.is_none() {
                    let needle = art.artist_name.to_lowercase();
                    ov.top_tracks
                        .iter()
                        .map(|t| &t.track)
                        .chain(state.recent_tracks.iter())
                        .chain(state.favorite_online.iter())
                        .chain(state.tracks.iter())
                        .find(|t| {
                            t.cover_url.is_some()
                                && t.artist
                                    .split(&[',', ';'][..])
                                    .next()
                                    .unwrap_or(&t.artist)
                                    .trim()
                                    .to_lowercase()
                                    == needle
                        })
                        .and_then(|t| t.cover_url.clone())
                } else {
                    None
                };
                let cov_url = art.cover_url.as_deref().or(fallback_cov.as_deref());

                // 42x42 circular artist avatar
                let cov_r = Rect::from_center_size(
                    Pos2::new(r.left() + 72.0, r.center().y),
                    Vec2::splat(42.0),
                );
                draw_cover_art(
                    ui,
                    cov_r,
                    21,
                    cov_url,
                    None,
                    &art.artist_name,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );

                // Artist name + proportional progress bar (min width 4%)
                let text_x = cov_r.right() + 14.0;
                let right_pill_w = 112.0;
                let main_w = (r.right() - right_pill_w - text_x - 12.0).max(60.0);
                let text_clip = Rect::from_min_size(
                    Pos2::new(text_x, r.top() + 8.0),
                    Vec2::new(main_w, 26.0),
                );
                ui.painter().with_clip_rect(text_clip).text(
                    Pos2::new(text_x, r.top() + 23.0),
                    Align2::LEFT_CENTER,
                    &art.artist_name,
                    FontRole::Card.font_id(),
                    colors.text_primary,
                );

                let track_r = Rect::from_min_size(
                    Pos2::new(text_x, r.top() + 42.0),
                    Vec2::new(main_w, 4.0),
                );
                ui.painter().rect_filled(
                    track_r,
                    CornerRadius::same(2),
                    with_alpha(colors.text_muted, 32),
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        track_r.min,
                        Vec2::new((main_w * frac).max(main_w * 0.04).max(6.0), 4.0),
                    ),
                    CornerRadius::same(2),
                    colors.accent,
                );

                // Minutes pill on right with Clock icon
                let mins_lbl = format_minutes_lbl(art.total_seconds);
                let mg = ui.painter().layout_no_wrap(
                    mins_lbl.clone(),
                    FontRole::Caption.font_id(),
                    colors.text_secondary,
                );
                let pill_w = mg.size().x + 32.0;
                let pill_r = Rect::from_min_size(
                    Pos2::new(r.right() - 14.0 - pill_w, r.center().y - 13.0),
                    Vec2::new(pill_w, 26.0),
                );
                ui.painter().rect_filled(
                    pill_r,
                    CornerRadius::same(13),
                    with_alpha(colors.bg_elevated, 180),
                );
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(pill_r.left() + 13.0, pill_r.center().y),
                        Vec2::splat(11.5),
                    ),
                    Icon::Clock,
                    colors.text_muted,
                );
                ui.painter().text(
                    Pos2::new(pill_r.left() + 23.0, pill_r.center().y),
                    Align2::LEFT_CENTER,
                    mins_lbl,
                    FontRole::Caption.font_id(),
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
            if ov.top_tracks.is_empty() {
                egui::Frame::NONE
                    .fill(colors.bg_surface)
                    .stroke(Stroke::new(1.0_f32, colors.border))
                    .corner_radius(RadiusToken::Lg.corner())
                    .inner_margin(egui::Margin::symmetric(24, 28))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            let (ic_r, _) =
                                ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                            draw_icon(ui.painter(), ic_r, Icon::Music, colors.text_muted);
                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "Пока нет прослушанных треков за {} год",
                                    ov.selected_year
                                ))
                                .font(FontId::new(16.0, egui::FontFamily::Name("semibold".into())))
                                .color(colors.text_primary),
                            );
                            ui.add_space(4.0);
                            ui.label(FontRole::Caption.text(
                                "Минуты по каждому треку считаются во время воспроизведения и попадают в этот рейтинг.",
                                colors.text_muted,
                            ));
                        });
                    });
                return;
            }

            let max_sec = ov
                .top_tracks
                .first()
                .map(|t| t.total_seconds)
                .unwrap_or(1)
                .max(1);
            let queue: Vec<_> = ov
                .top_tracks
                .iter()
                .take(100)
                .map(|t| t.track.clone())
                .collect();

            for (i, t) in ov.top_tracks.iter().take(100).enumerate() {
                let frac = (t.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 64.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("stat_tr").with((ov.selected_year, i)),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                let is_cur = state.current_track.as_ref().map(|c| c.id.as_str())
                    == Some(t.track.id.as_str());

                ui.painter().rect_filled(
                    r,
                    RadiusToken::Md.corner(),
                    if is_cur {
                        blend(colors.bg_surface, with_alpha(colors.accent, 34), 0.6)
                    } else {
                        blend(colors.bg_surface, colors.bg_elevated, ht)
                    },
                );
                ui.painter().rect_stroke(
                    r,
                    RadiusToken::Md.corner(),
                    if is_cur {
                        Stroke::new(1.1_f32, with_alpha(colors.accent, 140))
                    } else {
                        BorderKind::Glow.stroke(colors, ht)
                    },
                    egui::StrokeKind::Inside,
                );

                // Rank or active Play/Pause indicator
                let rank_center = Pos2::new(r.left() + 26.0, r.center().y);
                if is_cur {
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(rank_center, Vec2::splat(14.0)),
                        if state.playback.is_playing {
                            Icon::Pause
                        } else {
                            Icon::Play
                        },
                        colors.accent,
                    );
                } else {
                    ui.painter().text(
                        rank_center,
                        Align2::CENTER_CENTER,
                        format!("{}", i + 1),
                        FontRole::Card.font_id(),
                        if i < 3 {
                            colors.accent
                        } else {
                            colors.text_muted
                        },
                    );
                }

                // 42x42 rounded track cover
                let cov_r = Rect::from_center_size(
                    Pos2::new(r.left() + 72.0, r.center().y),
                    Vec2::splat(42.0),
                );
                draw_cover_art(
                    ui,
                    cov_r,
                    8,
                    t.track.cover_url.as_deref(),
                    None,
                    &t.track.title,
                    images,
                    is_cur && state.playback.is_playing,
                    state.playback.is_playing,
                    state.playback.audio_level,
                    colors,
                );

                // Right actions: ListPlus + Heart + Minutes pill
                let add_r = Rect::from_center_size(
                    Pos2::new(r.right() - 24.0, r.center().y),
                    Vec2::splat(26.0),
                );
                let fav_r = Rect::from_center_size(
                    Pos2::new(r.right() - 54.0, r.center().y),
                    Vec2::splat(26.0),
                );
                let add_resp = ui.interact(
                    add_r,
                    Id::new("stat_tr_add").with((ov.selected_year, i)),
                    Sense::click(),
                );
                let fav_resp = ui.interact(
                    fav_r,
                    Id::new("stat_tr_fav").with((ov.selected_year, i)),
                    Sense::click(),
                );

                let is_fav = state.is_favorite(&t.track.id);
                draw_icon(
                    ui.painter(),
                    fav_r.shrink(5.5),
                    if is_fav {
                        Icon::HeartFilled
                    } else {
                        Icon::Heart
                    },
                    if is_fav {
                        colors.accent
                    } else if fav_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_muted
                    },
                );
                draw_icon(
                    ui.painter(),
                    add_r.shrink(5.5),
                    Icon::ListPlus,
                    if add_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_muted
                    },
                );

                let mins_lbl = format_minutes_lbl(t.total_seconds);
                let mg = ui.painter().layout_no_wrap(
                    mins_lbl.clone(),
                    FontRole::Caption.font_id(),
                    colors.text_secondary,
                );
                let pill_w = mg.size().x + 32.0;
                let pill_r = Rect::from_min_size(
                    Pos2::new(fav_r.left() - 10.0 - pill_w, r.center().y - 13.0),
                    Vec2::new(pill_w, 26.0),
                );
                ui.painter().rect_filled(
                    pill_r,
                    CornerRadius::same(13),
                    with_alpha(colors.bg_elevated, 180),
                );
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(pill_r.left() + 13.0, pill_r.center().y),
                        Vec2::splat(11.5),
                    ),
                    Icon::Clock,
                    colors.text_muted,
                );
                ui.painter().text(
                    Pos2::new(pill_r.left() + 23.0, pill_r.center().y),
                    Align2::LEFT_CENTER,
                    mins_lbl,
                    FontRole::Caption.font_id(),
                    colors.text_secondary,
                );

                let text_x = cov_r.right() + 14.0;
                let main_w = (pill_r.left() - text_x - 14.0).max(60.0);
                let text_clip = Rect::from_min_size(
                    Pos2::new(text_x, r.top() + 6.0),
                    Vec2::new(main_w, 36.0),
                );
                let tp = ui.painter().with_clip_rect(text_clip);
                tp.text(
                    Pos2::new(text_x, r.top() + 17.0),
                    Align2::LEFT_CENTER,
                    &t.track.title,
                    FontRole::Card.font_id(),
                    if is_cur {
                        colors.accent
                    } else {
                        colors.text_primary
                    },
                );

                let art_resp = ui.interact(
                    Rect::from_min_size(
                        Pos2::new(text_x, r.top() + 25.0),
                        Vec2::new(main_w.min(200.0), 18.0),
                    ),
                    Id::new("stat_tr_art").with((ov.selected_year, i)),
                    Sense::click(),
                );
                tp.text(
                    Pos2::new(text_x, r.top() + 33.0),
                    Align2::LEFT_CENTER,
                    &t.track.artist,
                    FontRole::Micro.font_id(),
                    if art_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_secondary
                    },
                );

                let track_r = Rect::from_min_size(
                    Pos2::new(text_x, r.top() + 48.0),
                    Vec2::new(main_w, 3.5),
                );
                ui.painter().rect_filled(
                    track_r,
                    CornerRadius::same(2),
                    with_alpha(colors.text_muted, 32),
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        track_r.min,
                        Vec2::new((main_w * frac).max(main_w * 0.04).max(6.0), 3.5),
                    ),
                    CornerRadius::same(2),
                    colors.accent,
                );

                if fav_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Мне нравится")
                    .clicked()
                {
                    state.toggle_favorite(&t.track, backend);
                } else if add_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Добавить в плейлист")
                    .clicked()
                {
                    state.open_overlay(ActiveOverlay::PlaylistPicker(t.track.clone()));
                } else if art_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let primary = t
                        .track
                        .artist
                        .split(&[',', ';'][..])
                        .next()
                        .unwrap_or(&t.track.artist)
                        .trim()
                        .to_string();
                    state.navigate(
                        NavTab::Artist {
                            name: primary,
                            id: t.track.artist_id.clone(),
                        },
                        backend,
                    );
                } else if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    if is_cur {
                        state.toggle_play_pause(backend);
                    } else {
                        state.is_wave_active = false;
                        state.play_track_in_queue(
                            t.track.clone(),
                            Some(queue.clone()),
                            false,
                            backend,
                        );
                    }
                }
                ui.add_space(6.0);
            }
        }
    }
}
