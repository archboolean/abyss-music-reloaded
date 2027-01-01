use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::{Mesh, Shape, Vertex};
use egui::{Align2, Color32, CornerRadius, FontId, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab, StatsSubTab};
use crate::ui::design_system::{
    font_bold, font_extrabold, font_semibold, FontRole, MotionPreset, MotionSpec, RadiusToken,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::{format_number_spaced, non_empty_id, primary_artist, split_artist_tokens};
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

/// Static frosted glass surface matching `.stats-hero-card` in `global.css`:
/// radial accent tint (top-left) layered over soft 135deg card gradient + 1px border + top specular hairline.
fn paint_stats_hero_surface(painter: &Painter, rect: Rect, radius: f32, colors: &AbyssColors) {
    let w = rect.width().max(1.0);
    let h = rect.height().max(1.0);
    let r = radius.min(w * 0.5).min(h * 0.5);

    if colors.is_light {
        painter.rect_filled(
            rect.translate(Vec2::new(0.0, 5.0)).expand(1.5),
            CornerRadius::same(radius.round() as u8),
            Color32::from_rgba_unmultiplied(15, 23, 42, 12),
        );
    }

    let base_tl = if colors.is_light {
        blend(colors.bg_base, Color32::WHITE, 0.92)
    } else {
        blend(colors.bg_base, Color32::WHITE, 0.04)
    };
    let base_br = if colors.is_light {
        Color32::from_rgb(244, 245, 248)
    } else {
        blend(colors.bg_base, Color32::WHITE, 0.012)
    };

    let glow_center = Pos2::new(rect.left() + w * 0.12, rect.top() + h * 0.18);
    let glow_radius = w.max(h) * if colors.is_light { 0.62 } else { 0.56 };
    let glow_peak = if colors.is_light { 0.13 } else { 0.13 };

    // Build vertical scanlines densely around top/bottom rounded corners and smoothly across the body
    let mut ys: Vec<f32> = Vec::with_capacity(28);
    let corner_steps = 7usize;
    for i in 0..=corner_steps {
        let ang = (i as f32 / corner_steps as f32) * std::f32::consts::FRAC_PI_2;
        ys.push(r - r * ang.cos());
    }
    let mid_steps = 6usize;
    let mid_h = (h - 2.0 * r).max(0.0);
    if mid_h > 0.5 {
        for i in 1..mid_steps {
            ys.push(r + mid_h * (i as f32 / mid_steps as f32));
        }
    }
    for i in 0..=corner_steps {
        let ang = (i as f32 / corner_steps as f32) * std::f32::consts::FRAC_PI_2;
        let y = (h - r) + r * ang.sin();
        if ys.last().copied().map(|prev| (y - prev).abs() > 0.05).unwrap_or(true) {
            ys.push(y);
        }
    }

    let cols = 12usize;
    let mut mesh = Mesh::default();
    let row_count = ys.len();
    mesh.vertices.reserve(row_count * (cols + 1));

    for &dy in &ys {
        let inset = if dy < r {
            let d = (r - dy).clamp(0.0, r);
            r - (r * r - d * d).max(0.0).sqrt()
        } else if h - dy < r {
            let d = (r - (h - dy)).clamp(0.0, r);
            r - (r * r - d * d).max(0.0).sqrt()
        } else {
            0.0
        };
        let x0 = rect.left() + inset;
        let x1 = (rect.right() - inset).max(x0);
        let py = rect.top() + dy;

        for c in 0..=cols {
            let u = c as f32 / cols as f32;
            let px = x0 + (x1 - x0) * u;
            let grad_t = (((px - rect.left()) / w) * 0.45 + (dy / h) * 0.55).clamp(0.0, 1.0);
            let mut col = blend(base_tl, base_br, grad_t);
            let dist = Pos2::new(px, py).distance(glow_center);
            if dist < glow_radius {
                let f = (1.0 - dist / glow_radius).clamp(0.0, 1.0);
                col = blend(col, colors.accent, f * f * glow_peak);
            }
            mesh.vertices.push(Vertex {
                pos: Pos2::new(px, py),
                uv: Pos2::ZERO,
                color: col,
            });
        }
    }

    let stride = (cols + 1) as u32;
    for row in 0..(row_count.saturating_sub(1)) {
        let r0 = row as u32 * stride;
        let r1 = (row + 1) as u32 * stride;
        for c in 0..cols as u32 {
            mesh.indices.extend_from_slice(&[
                r0 + c,
                r0 + c + 1,
                r1 + c + 1,
                r0 + c,
                r1 + c + 1,
                r1 + c,
            ]);
        }
    }
    painter.add(Shape::mesh(mesh));

    // Crisp subtle 1px border (no sRGB gamma blowup on dark themes)
    let border_col = if colors.is_light {
        Color32::from_rgba_unmultiplied(0, 0, 0, 20)
    } else {
        colors.border
    };
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius.round() as u8),
        Stroke::new(1.0_f32, border_col),
        egui::StrokeKind::Inside,
    );

    // Subtle 1px top specular hairline
    let spec_col = if colors.is_light {
        Color32::from_rgba_unmultiplied(255, 255, 255, 210)
    } else {
        blend(colors.bg_surface, Color32::WHITE, 0.07)
    };
    if rect.width() > r * 2.2 {
        painter.line_segment(
            [
                Pos2::new(rect.left() + r, rect.top() + 1.0),
                Pos2::new(rect.right() - r, rect.top() + 1.0),
            ],
            Stroke::new(1.0_f32, spec_col),
        );
    }
}

/// 4px-high horizontal linear gradient pill bar (`colors.accent -> colors.accent2`).
fn paint_gradient_progress_bar(
    painter: &Painter,
    track_r: Rect,
    frac: f32,
    colors: &AbyssColors,
) {
    let track_col = if colors.is_light {
        Color32::from_rgba_unmultiplied(0, 0, 0, 18)
    } else {
        blend(colors.bg_base, Color32::WHITE, 0.08)
    };
    let cap_r = (track_r.height() * 0.5).max(1.0);
    let corner = CornerRadius::same(cap_r.round() as u8);
    painter.rect_filled(track_r, corner, track_col);

    let fill_w = (track_r.width() * frac.clamp(0.04, 1.0))
        .max(track_r.height())
        .min(track_r.width());
    let fill_r = Rect::from_min_size(track_r.min, Vec2::new(fill_w, track_r.height()));

    if fill_r.width() <= track_r.height() + 0.5 {
        painter.rect_filled(fill_r, corner, colors.accent);
        return;
    }

    let left_x = fill_r.left() + cap_r;
    let right_x = fill_r.right() - cap_r;
    let cy = fill_r.center().y;
    let top = fill_r.top();
    let bot = fill_r.bottom();

    // Rounded pill caps
    painter.circle_filled(Pos2::new(left_x, cy), cap_r, colors.accent);
    painter.circle_filled(Pos2::new(right_x, cy), cap_r, colors.accent2);

    // GPU-interpolated horizontal gradient span between caps
    let mut mesh = Mesh::default();
    mesh.vertices.push(Vertex {
        pos: Pos2::new(left_x, top),
        uv: Pos2::ZERO,
        color: colors.accent,
    });
    mesh.vertices.push(Vertex {
        pos: Pos2::new(right_x, top),
        uv: Pos2::ZERO,
        color: colors.accent2,
    });
    mesh.vertices.push(Vertex {
        pos: Pos2::new(right_x, bot),
        uv: Pos2::ZERO,
        color: colors.accent2,
    });
    mesh.vertices.push(Vertex {
        pos: Pos2::new(left_x, bot),
        uv: Pos2::ZERO,
        color: colors.accent,
    });
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(Shape::mesh(mesh));
}

/// Exact 1:1 Stats View matching `src/components/stats_view.tsx` + `global.css`
pub fn show_stats_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    _shaders: &SharedShaders,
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
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                    draw_icon(ui.painter(), ic_r, Icon::Clock, colors.text_muted);
                    ui.add_space(10.0);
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
        let selected_year = state.stats_selected_year.unwrap_or(ov.selected_year);
        let is_archived_year = selected_year != ov.current_year;

        // ── .stats-hero-card (includes top summary, year pills, AND segmented sub-tabs inside!) ──
        let avail_w = ui.available_width().max(220.0);
        let is_compact_hero = avail_w < 540.0;
        let is_narrow_hero = avail_w < 640.0;
        let hero_pad = if is_compact_hero { 18.0 } else { 24.0 };
        let min_hero_h = if is_narrow_hero { 256.0 } else { 216.0 };
        let hero_h_key = Id::new("stats_hero_dyn_h")
            .with(((avail_w / 8.0).round() as i32, selected_year, ov.available_years.len()));
        let cached_hero_h = ui
            .ctx()
            .data(|d| d.get_temp::<f32>(hero_h_key))
            .unwrap_or(min_hero_h)
            .max(min_hero_h);

        let (hero_r, _) =
            ui.allocate_exact_size(Vec2::new(avail_w, cached_hero_h), Sense::hover());
        paint_stats_hero_surface(ui.painter(), hero_r, RadiusToken::Xl.px(), colors);

        let years: Vec<i32> = if ov.available_years.is_empty() {
            vec![selected_year]
        } else {
            ov.available_years.clone()
        };

        let yr_font = FontId::new(13.0, font_bold());
        let render_year_pill = |ui: &mut Ui, yr: i32| -> bool {
            let active = yr == selected_year;
            let is_yr_archive = yr < ov.current_year;
            let yr_text = yr.to_string();
            let text_w = ui
                .painter()
                .layout_no_wrap(yr_text.clone(), yr_font.clone(), Color32::WHITE)
                .size()
                .x;
            let icon_part = if is_yr_archive { 12.0 + 6.0 } else { 0.0 };
            let pill_w = (14.0 + icon_part + text_w + 14.0).ceil();

            let (r, resp) = ui.allocate_exact_size(Vec2::new(pill_w, 34.0), Sense::click());
            let ht = MotionSpec::animate_bool(
                ui,
                Id::new("stat_yr_pill").with(yr),
                resp.hovered(),
                MotionPreset::InteractivePress,
            );
            let draw_r = if !active && ht > 0.01 {
                r.translate(Vec2::new(0.0, -ht))
            } else {
                r
            };

            if active {
                if colors.is_light {
                    ui.painter().rect_filled(
                        draw_r.translate(Vec2::new(0.0, 3.0)).expand(2.5),
                        CornerRadius::same(19),
                        with_alpha(colors.accent, 34),
                    );
                    ui.painter().rect_filled(
                        draw_r.translate(Vec2::new(0.0, 2.0)).expand(1.0),
                        CornerRadius::same(18),
                        with_alpha(colors.accent, 44),
                    );
                    ui.painter()
                        .rect_filled(draw_r, CornerRadius::same(17), colors.accent);
                } else {
                    // Subtle soft white glow under active pill (calibrated for egui sRGB blending, no opaque grey halo)
                    ui.painter().rect_filled(
                        draw_r.translate(Vec2::new(0.0, 3.0)).expand(2.5),
                        CornerRadius::same(20),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 5),
                    );
                    ui.painter().rect_filled(
                        draw_r.translate(Vec2::new(0.0, 1.5)).expand(1.0),
                        CornerRadius::same(18),
                        Color32::from_rgba_unmultiplied(255, 255, 255, 9),
                    );
                    ui.painter()
                        .rect_filled(draw_r, CornerRadius::same(17), Color32::WHITE);
                }
            } else {
                let bg = if colors.is_light {
                    blend(
                        Color32::from_rgba_unmultiplied(255, 255, 255, 184),
                        Color32::WHITE,
                        ht,
                    )
                } else {
                    blend(colors.bg_base, Color32::WHITE, 0.045 + 0.04 * ht)
                };
                let stroke_col = if colors.is_light {
                    Color32::from_rgba_unmultiplied(0, 0, 0, (23.0 + 10.0 * ht) as u8)
                } else {
                    blend(colors.border, colors.border_hover, ht)
                };
                ui.painter().rect_filled(draw_r, CornerRadius::same(17), bg);
                ui.painter().rect_stroke(
                    draw_r,
                    CornerRadius::same(17),
                    Stroke::new(1.0_f32, stroke_col),
                    egui::StrokeKind::Inside,
                );
            }

            let fg = if active {
                if colors.is_light {
                    colors.accent_on
                } else {
                    Color32::from_rgb(0x09, 0x09, 0x0B)
                }
            } else {
                blend(colors.text_secondary, colors.text_primary, ht)
            };

            if is_yr_archive {
                let content_w = 12.0 + 6.0 + text_w;
                let start_x = draw_r.center().x - content_w * 0.5;
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(start_x + 6.0, draw_r.center().y),
                        Vec2::splat(12.0),
                    ),
                    Icon::Archive,
                    fg,
                );
                ui.painter().text(
                    Pos2::new(start_x + 18.0, draw_r.center().y),
                    Align2::LEFT_CENTER,
                    &yr_text,
                    yr_font.clone(),
                    fg,
                );
            } else {
                ui.painter().text(
                    draw_r.center(),
                    Align2::CENTER_CENTER,
                    &yr_text,
                    yr_font.clone(),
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

        let inner_w = (hero_r.width() - hero_pad * 2.0).max(160.0);
        let inner_max = Rect::from_min_size(
            hero_r.min + Vec2::splat(hero_pad),
            Vec2::new(inner_w, 2000.0),
        );
        let mut hero_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner_max));
        {
            let ui = &mut hero_ui;
            ui.set_width(inner_w);

            let render_stats_summary = |ui: &mut Ui| {
                // Eyebrow row: BarChart3 (18px, accent) + 8px + "Статистика прослушиваний • {year}" + optional Archive badge
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    draw_icon(ui.painter(), ic_r, Icon::Stats, colors.accent);
                    ui.label(
                        egui::RichText::new(format!(
                            "Статистика прослушиваний • {}",
                            selected_year
                        ))
                        .font(FontId::new(12.5, font_semibold()))
                        .color(colors.text_secondary),
                    );
                    if is_archived_year {
                        let badge_bg = if colors.is_light {
                            blend(Color32::WHITE, colors.accent, 0.12)
                        } else {
                            blend(colors.bg_base, Color32::WHITE, 0.06)
                        };
                        let badge_border = if colors.is_light {
                            blend(
                                Color32::from_rgba_unmultiplied(0, 0, 0, 20),
                                colors.accent,
                                0.26,
                            )
                        } else {
                            colors.border
                        };
                        egui::Frame::NONE
                            .fill(badge_bg)
                            .stroke(Stroke::new(1.0_f32, badge_border))
                            .corner_radius(CornerRadius::same(255))
                            .inner_margin(egui::Margin::symmetric(9, 2))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    let (ar, _) = ui
                                        .allocate_exact_size(Vec2::splat(11.0), Sense::hover());
                                    draw_icon(ui.painter(), ar, Icon::Archive, colors.accent);
                                    ui.label(
                                        egui::RichText::new("Архив")
                                            .font(FontId::new(11.0, font_bold()))
                                            .color(colors.accent),
                                    );
                                });
                            });
                    }
                });

                ui.add_space(8.0);

                // Total minutes row: 44px extrabold + 10px gap + baseline-aligned 18px bold "мин"
                let val_size = if is_compact_hero { 34.0 } else { 44.0 };
                let val_font = FontId::new(val_size, font_extrabold());
                let unit_font = FontId::new(18.0, font_bold());
                let val_str = format_minutes_num(ov.total_seconds);
                let val_galley =
                    ui.painter()
                        .layout_no_wrap(val_str, val_font, colors.text_primary);
                let unit_galley = ui.painter().layout_no_wrap(
                    "мин".to_string(),
                    unit_font,
                    colors.text_secondary,
                );
                let row_h = val_galley.size().y.max(unit_galley.size().y);
                let row_w = (val_galley.size().x + 10.0 + unit_galley.size().x)
                    .min(ui.available_width());
                let (tot_r, _) =
                    ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::hover());
                let val_pos = tot_r.min;
                // Baseline-align "мин" with the large display numerals
                let unit_y =
                    tot_r.bottom() - unit_galley.size().y - (val_size * 0.10);
                let unit_pos = Pos2::new(tot_r.left() + val_galley.size().x + 10.0, unit_y);
                ui.painter().galley(val_pos, val_galley, colors.text_primary);
                ui.painter()
                    .galley(unit_pos, unit_galley, colors.text_secondary);

                ui.add_space(6.0);

                // Subtitle (13px text_secondary)
                let sub_text = if is_archived_year {
                    format!(
                        "Архив за {} год • Исполнителей: {} • Треков: {}",
                        selected_year,
                        ov.top_artists.len(),
                        ov.top_tracks.len()
                    )
                } else {
                    format!(
                        "Общее время прослушивания за {} год • Исполнителей: {} • Треков: {}",
                        selected_year,
                        ov.top_artists.len(),
                        ov.top_tracks.len()
                    )
                };
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(sub_text)
                            .font(FontId::proportional(13.0))
                            .color(colors.text_secondary),
                    )
                    .wrap(),
                );
            };

            if is_narrow_hero {
                render_stats_summary(ui);
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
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
                        ui.spacing_mut().item_spacing.x = 8.0;
                        for &yr in years.iter().rev() {
                            if render_year_pill(ui, yr) {
                                switch_year = Some(yr);
                            }
                        }
                    });
                });
            }

            // ── Segmented sub-tabs INSIDE the bottom of the hero card (18px below subtitle) ──
            ui.add_space(18.0);

            let tabs_w = inner_w.min(440.0);
            let tabs_h = 44.0;
            let (tabs_r, _) =
                ui.allocate_exact_size(Vec2::new(tabs_w, tabs_h), Sense::hover());

            let tabs_bg = if colors.is_light {
                Color32::from_rgba_unmultiplied(0, 0, 0, 13)
            } else {
                blend(colors.bg_base, Color32::WHITE, 0.035)
            };
            let tabs_border = if colors.is_light {
                Color32::from_rgba_unmultiplied(0, 0, 0, 20)
            } else {
                colors.border
            };
            ui.painter()
                .rect_filled(tabs_r, CornerRadius::same(22), tabs_bg);
            ui.painter().rect_stroke(
                tabs_r,
                CornerRadius::same(22),
                Stroke::new(1.0_f32, tabs_border),
                egui::StrokeKind::Inside,
            );

            // Animated sliding pill thumb
            let is_tracks_tab = state.stats_sub_tab == StatsSubTab::Tracks;
            let raw_slide = ui.ctx().animate_bool_with_time(
                Id::new("stats_subtab_slide"),
                is_tracks_tab,
                0.24,
            );
            let slide_t = MotionSpec::ease_standard(raw_slide);
            let half_w = (tabs_r.width() - 8.0) * 0.5;
            let thumb_r = Rect::from_min_size(
                Pos2::new(tabs_r.left() + 4.0 + slide_t * half_w, tabs_r.top() + 4.0),
                Vec2::new(half_w, tabs_h - 8.0),
            );
            if colors.is_light {
                ui.painter().rect_filled(
                    thumb_r.translate(Vec2::new(0.0, 2.0)).expand(0.5),
                    CornerRadius::same(18),
                    Color32::from_rgba_unmultiplied(0, 0, 0, 18),
                );
                ui.painter()
                    .rect_filled(thumb_r, CornerRadius::same(18), Color32::WHITE);
            } else {
                ui.painter().rect_filled(
                    thumb_r,
                    CornerRadius::same(18),
                    blend(colors.bg_base, Color32::WHITE, 0.105),
                );
            }

            let tab_defs = [
                (
                    StatsSubTab::Artists,
                    Icon::Users,
                    "Топ артистов",
                    ov.top_artists.len(),
                ),
                (
                    StatsSubTab::Tracks,
                    Icon::Music,
                    "Топ треков",
                    ov.top_tracks.len(),
                ),
            ];
            let cnt_font = FontId::new(11.0, font_bold());

            for (idx, (tab, icon, label, count)) in tab_defs.into_iter().enumerate() {
                let active = state.stats_sub_tab == tab;
                let slot_r = Rect::from_min_size(
                    Pos2::new(tabs_r.left() + 4.0 + idx as f32 * half_w, tabs_r.top() + 4.0),
                    Vec2::new(half_w, tabs_h - 8.0),
                );
                let resp = ui.interact(slot_r, Id::new("stats_seg_tab").with(idx), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("stats_seg_tab_h").with(idx),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );

                let lbl_font = FontId::new(
                    13.5,
                    if active { font_bold() } else { font_semibold() },
                );
                let fg = if active {
                    if colors.is_light {
                        colors.text_primary
                    } else {
                        Color32::WHITE
                    }
                } else {
                    blend(colors.text_secondary, colors.text_primary, ht)
                };

                let lbl_w = ui
                    .painter()
                    .layout_no_wrap(label.to_string(), lbl_font.clone(), fg)
                    .size()
                    .x;
                let cnt_str = count.to_string();
                let cnt_w = ui
                    .painter()
                    .layout_no_wrap(cnt_str.clone(), cnt_font.clone(), fg)
                    .size()
                    .x;
                let badge_w = (cnt_w + 14.0).max(22.0);
                let badge_h = 18.0;
                let gap = 8.0;
                let total_content_w = 15.0 + gap + lbl_w + gap + badge_w;
                let start_x = slot_r.center().x - total_content_w * 0.5;
                let cy = slot_r.center().y;

                let p = ui.painter().with_clip_rect(slot_r.shrink2(Vec2::new(4.0, 0.0)));
                draw_icon(
                    &p,
                    Rect::from_center_size(Pos2::new(start_x + 7.5, cy), Vec2::splat(15.0)),
                    icon,
                    fg,
                );
                p.text(
                    Pos2::new(start_x + 15.0 + gap, cy),
                    Align2::LEFT_CENTER,
                    label,
                    lbl_font,
                    fg,
                );

                let badge_r = Rect::from_center_size(
                    Pos2::new(start_x + 15.0 + gap + lbl_w + gap + badge_w * 0.5, cy),
                    Vec2::new(badge_w, badge_h),
                );
                let badge_bg = if colors.is_light {
                    if active {
                        Color32::from_rgba_unmultiplied(0, 0, 0, 20)
                    } else {
                        Color32::from_rgba_unmultiplied(0, 0, 0, 14)
                    }
                } else if active {
                    blend(colors.bg_base, Color32::WHITE, 0.17)
                } else {
                    blend(colors.bg_base, Color32::WHITE, 0.08)
                };
                let badge_fg = if active {
                    colors.text_primary
                } else {
                    colors.text_muted
                };
                p.rect_filled(badge_r, CornerRadius::same(9), badge_bg);
                p.text(
                    badge_r.center(),
                    Align2::CENTER_CENTER,
                    &cnt_str,
                    cnt_font.clone(),
                    badge_fg,
                );

                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    && !active
                {
                    new_sub_tab = Some(tab);
                }
            }
        }

        let measured_hero_h = (hero_ui.min_rect().height() + hero_pad * 2.0).max(min_hero_h);
        if (measured_hero_h - cached_hero_h).abs() > 1.0 {
            ui.ctx()
                .data_mut(|d| d.insert_temp(hero_h_key, measured_hero_h));
            ui.ctx().request_repaint();
        }
        if measured_hero_h > hero_r.height() {
            ui.add_space(measured_hero_h - hero_r.height());
        }

        // Exact 20px gap below hero card to the list (`.stats-page { gap: 20px }`)
        ui.add_space(20.0);

        if state.stats_loading && ov.selected_year != selected_year {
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
                        draw_icon(ui.painter(), ic_r, Icon::Clock, colors.text_muted);
                        ui.add_space(10.0);
                        ui.label(
                            egui::RichText::new(format!(
                                "Загружаем статистику за {} год...",
                                selected_year
                            ))
                            .font(FontId::new(16.0, font_semibold()))
                            .color(colors.text_primary),
                        );
                    });
                });
        } else {
            let row_bg_idle = if colors.is_light {
                Color32::from_rgba_unmultiplied(255, 255, 255, 184)
            } else {
                blend(colors.bg_base, Color32::WHITE, 0.025)
            };
            let row_bg_hover = if colors.is_light {
                Color32::from_rgba_unmultiplied(255, 255, 255, 242)
            } else {
                blend(colors.bg_base, Color32::WHITE, 0.055)
            };
            let row_border_idle = if colors.is_light {
                Color32::from_rgba_unmultiplied(0, 0, 0, 18)
            } else {
                colors.border
            };
            let row_border_hover = if colors.is_light {
                Color32::from_rgba_unmultiplied(0, 0, 0, 36)
            } else {
                colors.border_hover
            };
            let pill_bg = if colors.is_light {
                Color32::from_rgba_unmultiplied(0, 0, 0, 12)
            } else {
                blend(colors.bg_base, Color32::WHITE, 0.055)
            };
            let pill_border = if colors.is_light {
                Color32::from_rgba_unmultiplied(0, 0, 0, 20)
            } else {
                colors.border
            };
            let media_border = if colors.is_light {
                Color32::from_rgba_unmultiplied(0, 0, 0, 20)
            } else {
                colors.border
            };

            let rank_top_font = FontId::new(13.5, font_bold());
            let rank_rest_font = FontId::new(13.5, font_semibold());
            let title_font = FontId::new(14.5, font_bold());
            let mins_font = FontId::new(12.0, font_bold());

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
                                        ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                                    draw_icon(ui.painter(), ic_r, Icon::Users, colors.text_muted);
                                    ui.add_space(10.0);
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Пока нет прослушанных артистов за {} год",
                                            selected_year
                                        ))
                                        .font(FontId::new(16.0, font_semibold()))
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
                        let artist_covers: Arc<Vec<Option<String>>> = match ui
                            .ctx()
                            .data(|d| d.get_temp::<StatsArtistCoversCache>(cov_cache_id))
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
                                        cover_map
                                            .entry(full_lc)
                                            .or_insert_with(|| cov.to_string());
                                    }
                                    let prim_lc = primary_artist(&tr.artist).to_lowercase();
                                    if !prim_lc.is_empty() {
                                        cover_map
                                            .entry(prim_lc)
                                            .or_insert_with(|| cov.to_string());
                                    }
                                    for tok in split_artist_tokens(&tr.artist) {
                                        let tlc = tok.to_lowercase();
                                        if !tlc.is_empty() {
                                            cover_map
                                                .entry(tlc)
                                                .or_insert_with(|| cov.to_string());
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
                                                    let prim = primary_artist(&art.artist_name)
                                                        .to_lowercase();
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

                        let total = ov.top_artists.len().min(100);
                        ui.scope(|ui| {
                            let item_gap = 8.0;
                            ui.spacing_mut().item_spacing.y = item_gap;
                            let row_h = 66.0;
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
                                let frac =
                                    (art.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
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
                                    blend(row_bg_idle, row_bg_hover, ht),
                                );
                                ui.painter().rect_stroke(
                                    r,
                                    RadiusToken::Md.corner(),
                                    Stroke::new(1.0_f32, blend(row_border_idle, row_border_hover, ht)),
                                    egui::StrokeKind::Inside,
                                );

                                // Rank: 26px wide starting at left + 14px pad
                                let rank_x = r.left() + 14.0 + 13.0;
                                ui.painter().text(
                                    Pos2::new(rank_x, r.center().y),
                                    Align2::CENTER_CENTER,
                                    format!("{}", i + 1),
                                    if i < 3 {
                                        rank_top_font.clone()
                                    } else {
                                        rank_rest_font.clone()
                                    },
                                    if i < 3 {
                                        colors.accent
                                    } else {
                                        colors.text_muted
                                    },
                                );

                                // Avatar: 46x46 circle, 14px after rank
                                let cov_url = artist_covers.get(i).and_then(|c| c.as_deref());
                                let cov_r = Rect::from_min_size(
                                    Pos2::new(r.left() + 54.0, r.center().y - 23.0),
                                    Vec2::splat(46.0),
                                );
                                draw_cover_art(
                                    ui,
                                    cov_r,
                                    23,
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
                                    23.0,
                                    Stroke::new(1.0_f32, media_border),
                                );

                                // Right minutes pill: height 26px, 5px 10px pad, full pill radius
                                let text_x = cov_r.right() + 14.0;
                                let mins_lbl = format_minutes_lbl(art.total_seconds);
                                let mg = ui.painter().layout_no_wrap(
                                    mins_lbl.clone(),
                                    mins_font.clone(),
                                    colors.text_primary,
                                );
                                let desired_pill_w = (10.0 + 12.0 + 5.0 + mg.size().x + 10.0).ceil();
                                let max_pill_w = (r.right() - 14.0 - text_x - 80.0 - 14.0).max(0.0);
                                let show_pill = max_pill_w >= 54.0;
                                let pill_w = desired_pill_w.min(max_pill_w);
                                let main_w = if show_pill {
                                    let pill_r = Rect::from_min_size(
                                        Pos2::new(r.right() - 14.0 - pill_w, r.center().y - 13.0),
                                        Vec2::new(pill_w, 26.0),
                                    );
                                    ui.painter().rect_filled(
                                        pill_r,
                                        CornerRadius::same(13),
                                        pill_bg,
                                    );
                                    ui.painter().rect_stroke(
                                        pill_r,
                                        CornerRadius::same(13),
                                        Stroke::new(1.0_f32, pill_border),
                                        egui::StrokeKind::Inside,
                                    );
                                    let pp = ui
                                        .painter()
                                        .with_clip_rect(pill_r.shrink2(Vec2::new(4.0, 0.0)));
                                    draw_icon(
                                        &pp,
                                        Rect::from_center_size(
                                            Pos2::new(pill_r.left() + 16.0, pill_r.center().y),
                                            Vec2::splat(12.0),
                                        ),
                                        Icon::Clock,
                                        colors.text_muted,
                                    );
                                    pp.text(
                                        Pos2::new(pill_r.left() + 27.0, pill_r.center().y),
                                        Align2::LEFT_CENTER,
                                        &mins_lbl,
                                        mins_font.clone(),
                                        colors.text_primary,
                                    );
                                    (pill_r.left() - text_x - 14.0).max(60.0)
                                } else {
                                    (r.right() - 14.0 - text_x).max(60.0)
                                };

                                // Artist name (14.5px bold) + 8px gap + 4px gradient progress bar
                                let text_clip = Rect::from_min_size(
                                    Pos2::new(text_x, r.top() + 8.0),
                                    Vec2::new(main_w, 28.0),
                                );
                                ui.painter().with_clip_rect(text_clip).text(
                                    Pos2::new(text_x, r.top() + 23.0),
                                    Align2::LEFT_CENTER,
                                    &art.artist_name,
                                    title_font.clone(),
                                    colors.text_primary,
                                );

                                let bar_r = Rect::from_min_size(
                                    Pos2::new(text_x, r.top() + 41.0),
                                    Vec2::new(main_w, 4.0),
                                );
                                paint_gradient_progress_bar(ui.painter(), bar_r, frac, colors);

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
                                        ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                                    draw_icon(ui.painter(), ic_r, Icon::Music, colors.text_muted);
                                    ui.add_space(10.0);
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "Пока нет прослушанных треков за {} год",
                                            selected_year
                                        ))
                                        .font(FontId::new(16.0, font_semibold()))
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
                        let sub_font = FontId::proportional(12.5);

                        let cur_id = state.current_track.as_ref().map(|c| c.id.as_str());
                        let is_playing = state.playback.is_playing;
                        let audio_level = state.playback.audio_level;

                        let total = ov.top_tracks.len().min(100);
                        ui.scope(|ui| {
                            let item_gap = 8.0;
                            ui.spacing_mut().item_spacing.y = item_gap;
                            let row_h = 70.0;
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
                                let frac =
                                    (t.total_seconds as f32 / max_sec as f32).clamp(0.04, 1.0);
                                let (r, resp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), row_h),
                                    Sense::click(),
                                );
                                let row_hovered = resp.hovered() || ui.rect_contains_pointer(r);
                                let ht = MotionSpec::animate_bool(
                                    ui,
                                    Id::new("stat_tr").with((ov.selected_year, i)),
                                    row_hovered,
                                    MotionPreset::InteractivePress,
                                );
                                let is_cur = cur_id == Some(t.track.id.as_str());

                                let card_bg = if is_cur {
                                    if colors.is_light {
                                        Color32::WHITE
                                    } else {
                                        colors.bg_elevated
                                    }
                                } else {
                                    blend(row_bg_idle, row_bg_hover, ht)
                                };
                                let card_border = if is_cur {
                                    if colors.is_light {
                                        colors.accent
                                    } else {
                                        with_alpha(colors.accent, 150)
                                    }
                                } else {
                                    blend(row_border_idle, row_border_hover, ht)
                                };

                                ui.painter().rect_filled(r, RadiusToken::Md.corner(), card_bg);
                                ui.painter().rect_stroke(
                                    r,
                                    RadiusToken::Md.corner(),
                                    Stroke::new(1.0_f32, card_border),
                                    egui::StrokeKind::Inside,
                                );

                                // Rank: 26px wide
                                let rank_center = Pos2::new(r.left() + 14.0 + 13.0, r.center().y);
                                if is_cur {
                                    draw_icon(
                                        ui.painter(),
                                        Rect::from_center_size(rank_center, Vec2::splat(14.0)),
                                        if is_playing { Icon::Pause } else { Icon::Play },
                                        colors.accent,
                                    );
                                } else {
                                    ui.painter().text(
                                        rank_center,
                                        Align2::CENTER_CENTER,
                                        format!("{}", i + 1),
                                        if i < 3 {
                                            rank_top_font.clone()
                                        } else {
                                            rank_rest_font.clone()
                                        },
                                        if i < 3 {
                                            colors.accent
                                        } else {
                                            colors.text_muted
                                        },
                                    );
                                }

                                // Track cover: 46x46, 10px radius, with hover play overlay
                                let cov_r = Rect::from_min_size(
                                    Pos2::new(r.left() + 54.0, r.center().y - 23.0),
                                    Vec2::splat(46.0),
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
                                if ht > 0.04 && !(is_cur && is_playing) {
                                    ui.painter().rect_filled(
                                        cov_r,
                                        CornerRadius::same(10),
                                        Color32::from_rgba_unmultiplied(
                                            0,
                                            0,
                                            0,
                                            (125.0 * ht) as u8,
                                        ),
                                    );
                                    draw_icon(
                                        ui.painter(),
                                        Rect::from_center_size(cov_r.center(), Vec2::splat(18.0)),
                                        if is_cur && is_playing {
                                            Icon::Pause
                                        } else {
                                            Icon::Play
                                        },
                                        with_alpha(Color32::WHITE, (245.0 * ht) as u8),
                                    );
                                }
                                ui.painter().rect_stroke(
                                    cov_r,
                                    CornerRadius::same(10),
                                    Stroke::new(1.0_f32, media_border),
                                    egui::StrokeKind::Inside,
                                );

                                // Right ghost icon buttons (32x32, 6px radius, 15px icons, 6px gaps)
                                let add_r = Rect::from_center_size(
                                    Pos2::new(r.right() - 14.0 - 16.0, r.center().y),
                                    Vec2::splat(32.0),
                                );
                                let fav_r = Rect::from_center_size(
                                    Pos2::new(add_r.left() - 6.0 - 16.0, r.center().y),
                                    Vec2::splat(32.0),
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

                                if fav_resp.hovered() {
                                    ui.painter().rect_filled(
                                        fav_r,
                                        CornerRadius::same(6),
                                        colors.bg_hover,
                                    );
                                }
                                if add_resp.hovered() {
                                    ui.painter().rect_filled(
                                        add_r,
                                        CornerRadius::same(6),
                                        colors.bg_hover,
                                    );
                                }

                                let is_fav = state.is_favorite(&t.track.id);
                                draw_icon(
                                    ui.painter(),
                                    Rect::from_center_size(fav_r.center(), Vec2::splat(15.0)),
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
                                    Rect::from_center_size(add_r.center(), Vec2::splat(15.0)),
                                    Icon::ListPlus,
                                    if add_resp.hovered() {
                                        colors.text_primary
                                    } else {
                                        colors.text_muted
                                    },
                                );

                                // Minutes pill (6px left of fav button)
                                let text_x = cov_r.right() + 14.0;
                                let mins_lbl = format_minutes_lbl(t.total_seconds);
                                let mg = ui.painter().layout_no_wrap(
                                    mins_lbl.clone(),
                                    mins_font.clone(),
                                    colors.text_primary,
                                );
                                let desired_pill_w = (10.0 + 12.0 + 5.0 + mg.size().x + 10.0).ceil();
                                let max_pill_w =
                                    (fav_r.left() - 6.0 - text_x - 80.0 - 14.0).max(0.0);
                                let show_pill = max_pill_w >= 54.0;
                                let pill_w = desired_pill_w.min(max_pill_w);
                                let main_w = if show_pill {
                                    let pill_r = Rect::from_min_size(
                                        Pos2::new(fav_r.left() - 6.0 - pill_w, r.center().y - 13.0),
                                        Vec2::new(pill_w, 26.0),
                                    );
                                    ui.painter().rect_filled(
                                        pill_r,
                                        CornerRadius::same(13),
                                        pill_bg,
                                    );
                                    ui.painter().rect_stroke(
                                        pill_r,
                                        CornerRadius::same(13),
                                        Stroke::new(1.0_f32, pill_border),
                                        egui::StrokeKind::Inside,
                                    );
                                    let pp = ui
                                        .painter()
                                        .with_clip_rect(pill_r.shrink2(Vec2::new(4.0, 0.0)));
                                    draw_icon(
                                        &pp,
                                        Rect::from_center_size(
                                            Pos2::new(pill_r.left() + 16.0, pill_r.center().y),
                                            Vec2::splat(12.0),
                                        ),
                                        Icon::Clock,
                                        colors.text_muted,
                                    );
                                    pp.text(
                                        Pos2::new(pill_r.left() + 27.0, pill_r.center().y),
                                        Align2::LEFT_CENTER,
                                        &mins_lbl,
                                        mins_font.clone(),
                                        colors.text_primary,
                                    );
                                    (pill_r.left() - text_x - 14.0).max(60.0)
                                } else {
                                    (fav_r.left() - 10.0 - text_x).max(60.0)
                                };

                                // Title (14.5px bold) + Artist subtitle (12.5px) + 6px below: 4px gradient bar
                                let text_clip = Rect::from_min_size(
                                    Pos2::new(text_x, r.top() + 7.0),
                                    Vec2::new(main_w, 42.0),
                                );
                                let tp = ui.painter().with_clip_rect(text_clip);
                                tp.text(
                                    Pos2::new(text_x, r.top() + 18.0),
                                    Align2::LEFT_CENTER,
                                    &t.track.title,
                                    title_font.clone(),
                                    if is_cur {
                                        colors.accent
                                    } else {
                                        colors.text_primary
                                    },
                                );

                                let art_w = ui
                                    .painter()
                                    .layout_no_wrap(
                                        t.track.artist.clone(),
                                        sub_font.clone(),
                                        colors.text_secondary,
                                    )
                                    .size()
                                    .x
                                    .min(main_w);
                                let art_resp = ui.interact(
                                    Rect::from_min_size(
                                        Pos2::new(text_x, r.top() + 28.0),
                                        Vec2::new(art_w.max(24.0), 17.0),
                                    ),
                                    Id::new("stat_tr_art").with((ov.selected_year, i)),
                                    Sense::click(),
                                );
                                tp.text(
                                    Pos2::new(text_x, r.top() + 36.5),
                                    Align2::LEFT_CENTER,
                                    &t.track.artist,
                                    sub_font.clone(),
                                    if art_resp.hovered() {
                                        colors.text_primary
                                    } else {
                                        colors.text_secondary
                                    },
                                );

                                let bar_r = Rect::from_min_size(
                                    Pos2::new(text_x, r.top() + 52.0),
                                    Vec2::new(main_w, 4.0),
                                );
                                paint_gradient_progress_bar(ui.painter(), bar_r, frac, colors);

                                if fav_resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .on_hover_text(if is_fav {
                                        "Убрать из избранного"
                                    } else {
                                        "В избранное"
                                    })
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
    }

    // Apply deferred actions cleanly outside the `state.stats_overview` borrow
    if let Some(yr) = switch_year {
        state.stats_selected_year = Some(yr);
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
