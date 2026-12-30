use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab, StatsSubTab};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_ambient_glow_shader, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::{
    format_number_spaced, non_empty_id, primary_artist, split_artist_tokens,
};
use crate::ui::widgets::{draw_cover_art, draw_track_cover_art};

#[derive(Clone)]
struct StatsArtistCoversCache {
    key: (i32, u64, usize, u64),
    covers: Arc<Vec<Option<String>>>,
}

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

    if state.stats_overview.is_none() {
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
    }

    let mut switch_year: Option<i32> = None;
    let mut new_sub_tab: Option<StatsSubTab> = None;
    let mut open_artist: Option<(String, Option<String>)> = None;
    enum StatsTrackAction {
        Play(usize),
        ToggleFav(usize),
        AddToPlaylist(usize),
        OpenArtist(usize),
    }
    let mut track_action: Option<StatsTrackAction> = None;

    {
        let ov = state.stats_overview.as_ref().unwrap();
        let is_archived_year = ov.selected_year < ov.current_year;

        // ── Responsive .stats-hero-card (stacks year pills cleanly below on < 650px) ──
        let avail_w = ui.available_width().max(220.0);
        let is_narrow_hero = avail_w < 650.0;
        let min_hero_h = if is_narrow_hero { 196.0 } else { 166.0 };
        let hero_h_key = Id::new("stats_hero_dyn_h").with(((avail_w / 8.0).round() as i32, ov.selected_year));
        let cached_hero_h = ui
            .ctx()
            .data(|d| d.get_temp::<f32>(hero_h_key))
            .unwrap_or(min_hero_h)
            .max(min_hero_h);

        let (hero_r, _) =
            ui.allocate_exact_size(Vec2::new(avail_w, cached_hero_h), Sense::hover());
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

        let years: Vec<i32> = if ov.available_years.is_empty() {
            vec![ov.selected_year]
        } else {
            ov.available_years.clone()
        };

        let render_year_pill = |ui: &mut Ui, yr: i32| -> bool {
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
            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(tip)
                .clicked()
                && !active
        };

        let inner_w = (hero_r.width() - 44.0).max(160.0);
        let inner_max = Rect::from_min_size(hero_r.min + Vec2::splat(22.0), Vec2::new(inner_w, 2000.0));
        let mut hero_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner_max));
        {
            let ui = &mut hero_ui;
            ui.set_width(inner_w);
            let render_stats_summary = |ui: &mut Ui| {
                ui.horizontal_wrapped(|ui| {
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
                ui.add(egui::Label::new(FontRole::Caption.text(sub_text, colors.text_muted)).wrap());
            };

            if is_narrow_hero {
                render_stats_summary(ui);
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for &yr in &years {
                        if render_year_pill(ui, yr) {
                            switch_year = Some(yr);
                        }
                    }
                });
            } else {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        render_stats_summary(ui);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for &yr in years.iter().rev() {
                            if render_year_pill(ui, yr) {
                                switch_year = Some(yr);
                            }
                        }
                    });
                });
            }
        }

        let measured_hero_h = (hero_ui.min_rect().height() + 44.0).max(min_hero_h);
        if (measured_hero_h - cached_hero_h).abs() > 1.0 {
            ui.ctx()
                .data_mut(|d| d.insert_temp(hero_h_key, measured_hero_h));
            ui.ctx().request_repaint();
        }
        if measured_hero_h > hero_r.height() {
            ui.add_space(measured_hero_h - hero_r.height());
        }

        ui.add_space(18.0);

        // Segmented sub-tabs (`Топ артистов N` | `Топ треков M`) with auto-sized badge width
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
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
                let lbl_g = ui.painter().layout_no_wrap(
                    label.to_string(),
                    FontRole::Card.font_id(),
                    colors.text_primary,
                );
                let cnt_str = count.to_string();
                let cnt_g = ui.painter().layout_no_wrap(
                    cnt_str.clone(),
                    FontRole::Micro.font_id(),
                    colors.text_muted,
                );
                let badge_w = (cnt_g.size().x + 14.0).max(24.0);
                let tab_w = (34.0 + lbl_g.size().x + 12.0 + badge_w + 12.0).max(168.0);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(tab_w, 36.0), Sense::click());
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
                    Rect::from_center_size(
                        Pos2::new(r.left() + 19.0, r.center().y),
                        Vec2::splat(14.5),
                    ),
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
                let cnt_r = Rect::from_center_size(
                    Pos2::new(r.right() - 10.0 - badge_w * 0.5, r.center().y),
                    Vec2::new(badge_w, 19.0),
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
                    new_sub_tab = Some(tab);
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
                                    .font(FontId::new(
                                        16.0,
                                        egui::FontFamily::Name("semibold".into()),
                                    ))
                                    .color(colors.text_primary),
                                );
                                ui.add_space(4.0);
                                ui.label(FontRole::Caption.text(
                                    "Включайте музыку — прослушанные минуты автоматически появятся здесь и сохранятся в годовую статистику.",
                                    colors.text_muted,
                                ));
                            });
                        });
                } else {
                    // Build / reuse O(T) pre-resolved artist cover lookup cache
                    let cov_cache_id = Id::new("stats_artist_covers_cache");
                    let cov_key = (
                        ov.selected_year,
                        state.library_version,
                        ov.top_artists.len(),
                        ov.total_seconds,
                    );
                    let artist_covers: Arc<Vec<Option<String>>> =
                        match ui.ctx().data(|d| d.get_temp::<StatsArtistCoversCache>(cov_cache_id))
                        {
                            Some(c) if c.key == cov_key => Arc::clone(&c.covers),
                            _ => {
                                let mut cover_map: HashMap<String, String> = HashMap::new();
                                for tr in ov
                                    .top_tracks
                                    .iter()
                                    .map(|t| &t.track)
                                    .chain(state.recent_tracks.iter())
                                    .chain(state.favorite_online.iter())
                                    .chain(state.tracks.iter())
                                    .chain(state.top_tracks.iter())
                                    .chain(state.queue.iter())
                                {
                                    let Some(cov) = tr
                                        .cover_url
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|u| !u.is_empty())
                                    else {
                                        continue;
                                    };
                                    let full_lc = tr.artist.trim().to_lowercase();
                                    if !full_lc.is_empty() {
                                        cover_map.entry(full_lc).or_insert_with(|| cov.to_string());
                                    }
                                    let prim_lc = primary_artist(&tr.artist).to_lowercase();
                                    if !prim_lc.is_empty() {
                                        cover_map.entry(prim_lc).or_insert_with(|| cov.to_string());
                                    }
                                    for tok in split_artist_tokens(&tr.artist) {
                                        let tlc = tok.to_lowercase();
                                        if !tlc.is_empty() {
                                            cover_map.entry(tlc).or_insert_with(|| cov.to_string());
                                        }
                                    }
                                }
                                let resolved: Vec<Option<String>> = ov
                                    .top_artists
                                    .iter()
                                    .take(100)
                                    .map(|art| {
                                        art.cover_url
                                            .as_deref()
                                            .map(str::trim)
                                            .filter(|u| !u.is_empty())
                                            .map(str::to_string)
                                            .or_else(|| {
                                                let needle = art.artist_name.trim().to_lowercase();
                                                cover_map.get(&needle).cloned().or_else(|| {
                                                    let prim =
                                                        primary_artist(&art.artist_name).to_lowercase();
                                                    cover_map.get(&prim).cloned()
                                                })
                                            })
                                    })
                                    .collect();
                                let arc = Arc::new(resolved);
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(
                                        cov_cache_id,
                                        StatsArtistCoversCache {
                                            key: cov_key,
                                            covers: Arc::clone(&arc),
                                        },
                                    );
                                });
                                arc
                            }
                        };

                    let max_sec = ov
                        .top_artists
                        .first()
                        .map(|a| a.total_seconds)
                        .unwrap_or(1)
                        .max(1);
                    let rank_font = FontId::new(15.0, egui::FontFamily::Name("bold".into()));
                    let title_font = FontId::new(15.5, egui::FontFamily::Name("semibold".into()));
                    let mins_font = FontId::new(12.5, egui::FontFamily::Name("semibold".into()));
                    let avatar_ring = if colors.is_light {
                        with_alpha(Color32::BLACK, 18)
                    } else {
                        with_alpha(Color32::WHITE, 18)
                    };

                    let total = ov.top_artists.len().min(100);
                    ui.scope(|ui| {
                        let item_gap = 8.0;
                        ui.spacing_mut().item_spacing.y = item_gap;
                        let row_h = 80.0;
                        let row_stride = row_h + item_gap;
                        let list_top = ui.cursor().top();
                        let clip = ui.clip_rect();
                        let rel_top = (clip.min.y - list_top).max(0.0);
                        let rel_bot = (clip.max.y - list_top).max(0.0);
                        let raw_start = (rel_top / row_stride).floor() as usize;
                        let raw_end = (rel_bot / row_stride).ceil() as usize;
                        let vis_start = raw_start.saturating_sub(2).min(total);
                        let vis_end = (raw_end + 2).min(total);

                        if vis_start >= vis_end {
                            let total_h = (total as f32 * row_stride - item_gap).max(0.0);
                            if total_h > 0.0 {
                                ui.allocate_space(Vec2::new(1.0, total_h));
                            }
                            return;
                        }

                        if vis_start > 0 {
                            let top_h = (vis_start as f32 * row_stride - item_gap).max(0.0);
                            if top_h > 0.0 {
                                ui.allocate_space(Vec2::new(1.0, top_h));
                            }
                        }

                        for i in vis_start..vis_end {
                            let art = &ov.top_artists[i];
                            let frac = (art.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
                            let (r, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), row_h),
                                Sense::click(),
                            );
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

                            ui.painter().text(
                                Pos2::new(r.left() + 26.0, r.center().y),
                                Align2::CENTER_CENTER,
                                format!("{}", i + 1),
                                rank_font.clone(),
                                if i < 3 {
                                    colors.accent
                                } else {
                                    colors.text_muted
                                },
                            );

                            let cov_url = artist_covers.get(i).and_then(|c| c.as_deref());
                            let cov_r = Rect::from_center_size(
                                Pos2::new(r.left() + 82.0, r.center().y),
                                Vec2::splat(56.0),
                            );
                            draw_cover_art(
                                ui,
                                cov_r,
                                28,
                                cov_url,
                                None,
                                &art.artist_name,
                                images,
                                false,
                                false,
                                0.0,
                                colors,
                            );
                            ui.painter().circle_stroke(
                                cov_r.center(),
                                28.0,
                                Stroke::new(1.0_f32, avatar_ring),
                            );

                            let text_x = cov_r.right() + 16.0;
                            let mins_lbl = format_minutes_lbl(art.total_seconds);
                            let mg = ui.painter().layout_no_wrap(
                                mins_lbl.clone(),
                                mins_font.clone(),
                                colors.text_secondary,
                            );
                            let desired_pill_w = mg.size().x + 38.0;
                            let max_pill_w = (r.right() - 16.0 - text_x - 108.0 - 14.0).max(0.0);
                            let show_pill = max_pill_w >= 54.0;
                            let pill_w = desired_pill_w.min(max_pill_w);
                            let main_w = if show_pill {
                                let pill_r = Rect::from_min_size(
                                    Pos2::new(r.right() - 16.0 - pill_w, r.center().y - 15.0),
                                    Vec2::new(pill_w, 30.0),
                                );
                                ui.painter().rect_filled(
                                    pill_r,
                                    CornerRadius::same(15),
                                    colors.bg_elevated,
                                );
                                ui.painter().rect_stroke(
                                    pill_r,
                                    CornerRadius::same(15),
                                    Stroke::new(1.0_f32, colors.border),
                                    egui::StrokeKind::Inside,
                                );
                                let pp = ui.painter().with_clip_rect(pill_r.shrink2(Vec2::new(4.0, 0.0)));
                                draw_icon(
                                    &pp,
                                    Rect::from_center_size(
                                        Pos2::new(pill_r.left() + 15.0, pill_r.center().y),
                                        Vec2::splat(12.5),
                                    ),
                                    Icon::Clock,
                                    colors.text_muted,
                                );
                                pp.text(
                                    Pos2::new(pill_r.left() + 26.0, pill_r.center().y),
                                    Align2::LEFT_CENTER,
                                    mins_lbl,
                                    mins_font.clone(),
                                    colors.text_secondary,
                                );
                                (pill_r.left() - text_x - 16.0).max(60.0)
                            } else {
                                (r.right() - 16.0 - text_x).max(60.0)
                            };

                            let text_clip = Rect::from_min_size(
                                Pos2::new(text_x, r.top() + 12.0),
                                Vec2::new(main_w, 32.0),
                            );
                            ui.painter().with_clip_rect(text_clip).text(
                                Pos2::new(text_x, r.top() + 29.0),
                                Align2::LEFT_CENTER,
                                &art.artist_name,
                                title_font.clone(),
                                colors.text_primary,
                            );

                            let track_r = Rect::from_min_size(
                                Pos2::new(text_x, r.top() + 51.0),
                                Vec2::new(main_w, 6.0),
                            );
                            ui.painter().rect_filled(
                                track_r,
                                CornerRadius::same(3),
                                with_alpha(colors.text_muted, 32),
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    track_r.min,
                                    Vec2::new((main_w * frac).max(main_w * 0.04).max(8.0), 6.0),
                                ),
                                CornerRadius::same(3),
                                colors.accent,
                            );

                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                open_artist = Some((
                                    art.artist_name.clone(),
                                    non_empty_id(art.artist_id.as_deref()),
                                ));
                            }
                        }

                        let remaining = total.saturating_sub(vis_end);
                        if remaining > 0 {
                            let bot_h = (remaining as f32 * row_stride - item_gap).max(0.0);
                            if bot_h > 0.0 {
                                ui.allocate_space(Vec2::new(1.0, bot_h));
                            }
                        }
                    });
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
                                    .font(FontId::new(
                                        16.0,
                                        egui::FontFamily::Name("semibold".into()),
                                    ))
                                    .color(colors.text_primary),
                                );
                                ui.add_space(4.0);
                                ui.label(FontRole::Caption.text(
                                    "Минуты по каждому треку считаются во время воспроизведения и попадают в этот рейтинг.",
                                    colors.text_muted,
                                ));
                            });
                        });
                } else {
                    let max_sec = ov
                        .top_tracks
                        .first()
                        .map(|t| t.total_seconds)
                        .unwrap_or(1)
                        .max(1);
                    let rank_font = FontId::new(15.0, egui::FontFamily::Name("bold".into()));
                    let title_font = FontId::new(15.5, egui::FontFamily::Name("semibold".into()));
                    let mins_font = FontId::new(12.5, egui::FontFamily::Name("semibold".into()));
                    let cover_border = if colors.is_light {
                        with_alpha(Color32::BLACK, 16)
                    } else {
                        with_alpha(Color32::WHITE, 18)
                    };

                    let cur_id = state.current_track.as_ref().map(|c| c.id.as_str());
                    let is_playing = state.playback.is_playing;
                    let audio_level = state.playback.audio_level;

                    let total = ov.top_tracks.len().min(100);
                    ui.scope(|ui| {
                        let item_gap = 8.0;
                        ui.spacing_mut().item_spacing.y = item_gap;
                        let row_h = 80.0;
                        let row_stride = row_h + item_gap;
                        let list_top = ui.cursor().top();
                        let clip = ui.clip_rect();
                        let rel_top = (clip.min.y - list_top).max(0.0);
                        let rel_bot = (clip.max.y - list_top).max(0.0);
                        let raw_start = (rel_top / row_stride).floor() as usize;
                        let raw_end = (rel_bot / row_stride).ceil() as usize;
                        let vis_start = raw_start.saturating_sub(2).min(total);
                        let vis_end = (raw_end + 2).min(total);

                        if vis_start >= vis_end {
                            let total_h = (total as f32 * row_stride - item_gap).max(0.0);
                            if total_h > 0.0 {
                                ui.allocate_space(Vec2::new(1.0, total_h));
                            }
                            return;
                        }

                        if vis_start > 0 {
                            let top_h = (vis_start as f32 * row_stride - item_gap).max(0.0);
                            if top_h > 0.0 {
                                ui.allocate_space(Vec2::new(1.0, top_h));
                            }
                        }

                        for i in vis_start..vis_end {
                            let t = &ov.top_tracks[i];
                            let frac = (t.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
                            let (r, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), row_h),
                                Sense::click(),
                            );
                            let ht = MotionSpec::animate_bool(
                                ui,
                                Id::new("stat_tr").with((ov.selected_year, i)),
                                resp.hovered() || ui.rect_contains_pointer(r),
                                MotionPreset::InteractivePress,
                            );
                            let is_cur = cur_id == Some(t.track.id.as_str());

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

                            let rank_center = Pos2::new(r.left() + 26.0, r.center().y);
                            if is_cur {
                                draw_icon(
                                    ui.painter(),
                                    Rect::from_center_size(rank_center, Vec2::splat(16.0)),
                                    if is_playing { Icon::Pause } else { Icon::Play },
                                    colors.accent,
                                );
                            } else {
                                ui.painter().text(
                                    rank_center,
                                    Align2::CENTER_CENTER,
                                    format!("{}", i + 1),
                                    rank_font.clone(),
                                    if i < 3 {
                                        colors.accent
                                    } else {
                                        colors.text_muted
                                    },
                                );
                            }

                            let cov_r = Rect::from_center_size(
                                Pos2::new(r.left() + 82.0, r.center().y),
                                Vec2::splat(56.0),
                            );
                            draw_track_cover_art(
                                ui,
                                cov_r,
                                10,
                                &t.track,
                                images,
                                is_cur && is_playing,
                                is_playing,
                                audio_level,
                                colors,
                            );
                            ui.painter().rect_stroke(
                                cov_r,
                                CornerRadius::same(10),
                                Stroke::new(1.0_f32, cover_border),
                                egui::StrokeKind::Inside,
                            );

                            let add_r = Rect::from_center_size(
                                Pos2::new(r.right() - 30.0, r.center().y),
                                Vec2::splat(28.0),
                            );
                            let fav_r = Rect::from_center_size(
                                Pos2::new(r.right() - 64.0, r.center().y),
                                Vec2::splat(28.0),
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

                            let text_x = cov_r.right() + 16.0;
                            let mins_lbl = format_minutes_lbl(t.total_seconds);
                            let mg = ui.painter().layout_no_wrap(
                                mins_lbl.clone(),
                                mins_font.clone(),
                                colors.text_secondary,
                            );
                            let desired_pill_w = mg.size().x + 38.0;
                            let max_pill_w =
                                (fav_r.left() - 12.0 - text_x - 108.0 - 14.0).max(0.0);
                            let show_pill = max_pill_w >= 54.0;
                            let pill_w = desired_pill_w.min(max_pill_w);
                            let main_w = if show_pill {
                                let pill_r = Rect::from_min_size(
                                    Pos2::new(fav_r.left() - 12.0 - pill_w, r.center().y - 15.0),
                                    Vec2::new(pill_w, 30.0),
                                );
                                ui.painter().rect_filled(
                                    pill_r,
                                    CornerRadius::same(15),
                                    colors.bg_elevated,
                                );
                                ui.painter().rect_stroke(
                                    pill_r,
                                    CornerRadius::same(15),
                                    Stroke::new(1.0_f32, colors.border),
                                    egui::StrokeKind::Inside,
                                );
                                let pp = ui
                                    .painter()
                                    .with_clip_rect(pill_r.shrink2(Vec2::new(4.0, 0.0)));
                                draw_icon(
                                    &pp,
                                    Rect::from_center_size(
                                        Pos2::new(pill_r.left() + 15.0, pill_r.center().y),
                                        Vec2::splat(12.5),
                                    ),
                                    Icon::Clock,
                                    colors.text_muted,
                                );
                                pp.text(
                                    Pos2::new(pill_r.left() + 26.0, pill_r.center().y),
                                    Align2::LEFT_CENTER,
                                    mins_lbl,
                                    mins_font.clone(),
                                    colors.text_secondary,
                                );
                                (pill_r.left() - text_x - 14.0).max(60.0)
                            } else {
                                (fav_r.left() - 12.0 - text_x).max(60.0)
                            };

                            let text_clip = Rect::from_min_size(
                                Pos2::new(text_x, r.top() + 8.0),
                                Vec2::new(main_w, 46.0),
                            );
                            let tp = ui.painter().with_clip_rect(text_clip);
                            tp.text(
                                Pos2::new(text_x, r.top() + 21.0),
                                Align2::LEFT_CENTER,
                                &t.track.title,
                                title_font.clone(),
                                if is_cur {
                                    colors.accent
                                } else {
                                    colors.text_primary
                                },
                            );

                            let art_resp = ui.interact(
                                Rect::from_min_size(
                                    Pos2::new(text_x, r.top() + 33.0),
                                    Vec2::new(main_w.min(240.0), 18.0),
                                ),
                                Id::new("stat_tr_art").with((ov.selected_year, i)),
                                Sense::click(),
                            );
                            tp.text(
                                Pos2::new(text_x, r.top() + 41.0),
                                Align2::LEFT_CENTER,
                                &t.track.artist,
                                FontRole::Caption.font_id(),
                                if art_resp.hovered() {
                                    colors.text_primary
                                } else {
                                    colors.text_secondary
                                },
                            );

                            let track_r = Rect::from_min_size(
                                Pos2::new(text_x, r.top() + 58.0),
                                Vec2::new(main_w, 6.0),
                            );
                            ui.painter().rect_filled(
                                track_r,
                                CornerRadius::same(3),
                                with_alpha(colors.text_muted, 32),
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    track_r.min,
                                    Vec2::new((main_w * frac).max(main_w * 0.04).max(8.0), 6.0),
                                ),
                                CornerRadius::same(3),
                                colors.accent,
                            );

                            if fav_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Мне нравится")
                                .clicked()
                            {
                                track_action = Some(StatsTrackAction::ToggleFav(i));
                            } else if add_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Добавить в плейлист")
                                .clicked()
                            {
                                track_action = Some(StatsTrackAction::AddToPlaylist(i));
                            } else if art_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                track_action = Some(StatsTrackAction::OpenArtist(i));
                            } else if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                track_action = Some(StatsTrackAction::Play(i));
                            }
                        }

                        let remaining = total.saturating_sub(vis_end);
                        if remaining > 0 {
                            let bot_h = (remaining as f32 * row_stride - item_gap).max(0.0);
                            if bot_h > 0.0 {
                                ui.allocate_space(Vec2::new(1.0, bot_h));
                            }
                        }
                    });
                }
            }
        }
    }

    // Apply deferred actions cleanly outside the `state.stats_overview` borrow
    if let Some(yr) = switch_year {
        state.stats_loading = true;
        backend.load_stats_async(Some(yr));
    }
    if let Some(tab) = new_sub_tab {
        state.stats_sub_tab = tab;
    }
    if let Some((name, id)) = open_artist {
        state.navigate(NavTab::Artist { name, id }, backend);
    } else if let Some(act) = track_action {
        match act {
            StatsTrackAction::ToggleFav(i) => {
                if let Some(tr) = state
                    .stats_overview
                    .as_ref()
                    .and_then(|ov| ov.top_tracks.get(i))
                    .map(|t| t.track.clone())
                {
                    state.toggle_favorite(&tr, backend);
                }
            }
            StatsTrackAction::AddToPlaylist(i) => {
                if let Some(tr) = state
                    .stats_overview
                    .as_ref()
                    .and_then(|ov| ov.top_tracks.get(i))
                    .map(|t| t.track.clone())
                {
                    state.open_overlay(ActiveOverlay::PlaylistPicker(tr));
                }
            }
            StatsTrackAction::OpenArtist(i) => {
                if let Some((name, id)) = state
                    .stats_overview
                    .as_ref()
                    .and_then(|ov| ov.top_tracks.get(i))
                    .map(|t| {
                        (
                            primary_artist(&t.track.artist),
                            non_empty_id(t.track.artist_id.as_deref()),
                        )
                    })
                {
                    state.navigate(NavTab::Artist { name, id }, backend);
                }
            }
            StatsTrackAction::Play(i) => {
                let clicked_track = state
                    .stats_overview
                    .as_ref()
                    .and_then(|ov| ov.top_tracks.get(i))
                    .map(|t| t.track.clone());
                if let Some(tr) = clicked_track {
                    let is_cur = state.current_track.as_ref().map(|c| c.id.as_str())
                        == Some(tr.id.as_str());
                    if is_cur && !state.is_wave_active {
                        state.toggle_play_pause(backend);
                    } else {
                        let queue: Vec<TrackItem> = state
                            .stats_overview
                            .as_ref()
                            .map(|ov| {
                                ov.top_tracks
                                    .iter()
                                    .take(100)
                                    .map(|x| x.track.clone())
                                    .collect()
                            })
                            .unwrap_or_default();
                        state.is_wave_active = false;
                        state.play_track_in_queue(tr, Some(queue), false, backend);
                    }
                }
            }
        }
    }
}
