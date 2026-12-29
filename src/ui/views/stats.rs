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
        mins.to_string()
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

/// Exact 1:1 Stats View matching `src/components/stats_view.tsx`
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

    // ── .stats-hero-card (calm dark GPU ambient card with huge minutes + year pills on right!) ──
    let (hero_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 162.0), Sense::hover());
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
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                draw_icon(ui.painter(), ic_r, Icon::Stats, colors.accent);
                ui.label(FontRole::Eyebrow.text(
                    format!("Статистика прослушиваний • {}", ov.selected_year),
                    colors.text_secondary,
                ));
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
            ui.label(FontRole::Caption.text(
                format!(
                    "Общее время прослушивания за {} год • Исполнителей: {} • Треков: {}",
                    ov.selected_year,
                    ov.top_artists.len(),
                    ov.top_tracks.len()
                ),
                colors.text_muted,
            ));
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
            for &yr in ov.available_years.iter().rev() {
                let active = yr == ov.selected_year;
                let (r, resp) = ui.allocate_exact_size(Vec2::new(62.0, 30.0), Sense::click());
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same(10),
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
                if resp.clicked() && !active {
                    state.stats_loading = true;
                    backend.load_stats_async(Some(yr));
                }
            }
        });
    });

    ui.add_space(18.0);

    // Segmented sub-tabs (Топ исполнителей | Топ треков)
    ui.horizontal(|ui| {
        for (tab, label) in [
            (StatsSubTab::Artists, "Топ исполнителей"),
            (StatsSubTab::Tracks, "Топ треков"),
        ] {
            let active = state.stats_sub_tab == tab;
            let (r, resp) = ui.allocate_exact_size(Vec2::new(164.0, 34.0), Sense::click());
            ui.painter().rect_filled(
                r,
                CornerRadius::same(10),
                if active {
                    colors.bg_elevated
                } else {
                    Color32::TRANSPARENT
                },
            );
            if active {
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(10),
                    Stroke::new(1.0_f32, colors.border_hover),
                    egui::StrokeKind::Inside,
                );
            }
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                FontRole::Card.font_id(),
                if active {
                    colors.text_primary
                } else {
                    colors.text_muted
                },
            );
            if resp.clicked() {
                state.stats_sub_tab = tab;
            }
        }
    });

    ui.add_space(12.0);

    match state.stats_sub_tab {
        StatsSubTab::Artists => {
            let max_sec = ov
                .top_artists
                .first()
                .map(|a| a.total_seconds)
                .unwrap_or(1)
                .max(1);
            for (i, art) in ov.top_artists.iter().take(20).enumerate() {
                let frac = (art.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
                let (r, resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 64.0),
                    Sense::click(),
                );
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

                // Rank number
                ui.painter().text(
                    Pos2::new(r.left() + 26.0, r.center().y),
                    Align2::CENTER_CENTER,
                    format!("#{}", i + 1),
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

                // 42x42 circular artist avatar matching `stats_view.tsx`!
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

                // Artist name + proportional progress track
                let text_x = cov_r.right() + 14.0;
                let right_pill_w = 96.0;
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
                    Pos2::new(text_x, r.top() + 41.0),
                    Vec2::new(main_w, 4.0),
                );
                ui.painter().rect_filled(
                    track_r,
                    CornerRadius::same(2),
                    with_alpha(colors.text_muted, 32),
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(track_r.min, Vec2::new((main_w * frac).max(6.0), 4.0)),
                    CornerRadius::same(2),
                    colors.accent,
                );

                // Minutes pill on right
                ui.painter().text(
                    Pos2::new(r.right() - 18.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    format_minutes_lbl(art.total_seconds),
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
            let max_sec = ov
                .top_tracks
                .first()
                .map(|t| t.total_seconds)
                .unwrap_or(1)
                .max(1);
            let queue: Vec<_> = ov.top_tracks.iter().map(|t| t.track.clone()).collect();
            for (i, t) in ov.top_tracks.iter().take(20).enumerate() {
                let frac = (t.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
                let (r, resp) = ui.allocate_exact_size(
                    Vec2::new(ui.available_width(), 64.0),
                    Sense::click(),
                );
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
                    Pos2::new(r.left() + 26.0, r.center().y),
                    Align2::CENTER_CENTER,
                    format!("#{}", i + 1),
                    FontRole::Card.font_id(),
                    if i < 3 {
                        colors.accent
                    } else {
                        colors.text_muted
                    },
                );

                // 42x42 rounded track cover
                let is_cur = state.current_track.as_ref().map(|c| c.id.as_str())
                    == Some(t.track.id.as_str());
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

                let text_x = cov_r.right() + 14.0;
                let right_pill_w = 96.0;
                let main_w = (r.right() - right_pill_w - text_x - 12.0).max(60.0);
                let text_clip = Rect::from_min_size(
                    Pos2::new(text_x, r.top() + 6.0),
                    Vec2::new(main_w, 34.0),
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
                tp.text(
                    Pos2::new(text_x, r.top() + 33.0),
                    Align2::LEFT_CENTER,
                    &t.track.artist,
                    FontRole::Micro.font_id(),
                    colors.text_secondary,
                );

                let track_r = Rect::from_min_size(
                    Pos2::new(text_x, r.top() + 47.0),
                    Vec2::new(main_w, 3.5),
                );
                ui.painter().rect_filled(
                    track_r,
                    CornerRadius::same(2),
                    with_alpha(colors.text_muted, 32),
                );
                ui.painter().rect_filled(
                    Rect::from_min_size(track_r.min, Vec2::new((main_w * frac).max(6.0), 3.5)),
                    CornerRadius::same(2),
                    colors.accent,
                );

                ui.painter().text(
                    Pos2::new(r.right() - 18.0, r.center().y),
                    Align2::RIGHT_CENTER,
                    format_minutes_lbl(t.total_seconds),
                    FontRole::Caption.font_id(),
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
