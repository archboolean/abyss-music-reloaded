use egui::{
    text::LayoutJob, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, Sense,
    Stroke, TextFormat, Vec2,
};

use crate::backend::Backend;
use crate::state::lyrics::LyricLine;
use crate::state::{ActiveOverlay, AppState, NavTab, RepeatMode};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, draw_track_source_badge, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::{draw_cover_art, format_duration, icon_button, smooth_slider};

pub const COMPACT_UI_MAX_WIDTH: f32 = 860.0;

#[derive(Clone)]
struct MiniKaraokeClock {
    track_id: String,
    anchor_sec: f64,
    anchor_egui_time: f64,
    scroll_x: f32,
    active_idx: Option<usize>,
}

fn update_mini_karaoke_clock(
    ctx: &egui::Context,
    track_id: &str,
    pos_ms: u64,
    is_playing: bool,
) -> f64 {
    let now = ctx.input(|i| i.time);
    let sampled_sec = pos_ms as f64 / 1000.0;
    let id = Id::new("player_mini_karaoke_clock");

    let mut clk = ctx
        .data_mut(|d| d.get_temp::<MiniKaraokeClock>(id))
        .unwrap_or(MiniKaraokeClock {
            track_id: String::new(),
            anchor_sec: sampled_sec,
            anchor_egui_time: now,
            scroll_x: 0.0,
            active_idx: None,
        });

    if clk.track_id != track_id {
        clk.track_id = track_id.to_string();
        clk.anchor_sec = sampled_sec;
        clk.anchor_egui_time = now;
        clk.scroll_x = 0.0;
        clk.active_idx = None;
        ctx.data_mut(|d| d.insert_temp(id, clk));
        return sampled_sec;
    }

    let predicted = if is_playing {
        clk.anchor_sec + (now - clk.anchor_egui_time).max(0.0)
    } else {
        clk.anchor_sec
    };
    let drift = sampled_sec - predicted;

    let resolved = if !is_playing || drift.abs() > 0.16 {
        clk.anchor_sec = sampled_sec;
        clk.anchor_egui_time = now;
        sampled_sec
    } else {
        let blended = predicted + drift * 0.55;
        clk.anchor_sec = blended;
        clk.anchor_egui_time = now;
        blended
    };

    ctx.data_mut(|d| d.insert_temp(id, clk));
    resolved
}

/// Builds a progressive 60fps word-by-word & character-wave `LayoutJob` for the active `LyricLine`,
/// returning `(job, approximate_focus_fraction_0_to_1)`.
fn build_karaoke_line_job(
    line: &LyricLine,
    smooth_sec: f64,
    font_id: FontId,
    colors: &AbyssColors,
) -> (LayoutJob, f32) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;

    let unsung_col = with_alpha(colors.text_secondary, 155);
    let sung_col = colors.text_primary;
    let wave_col = colors.accent;

    if line.tokens.is_empty() {
        job.append(
            &line.text,
            0.0,
            TextFormat {
                font_id,
                color: sung_col,
                ..Default::default()
            },
        );
        return (job, 0.0);
    }

    let total_chars: usize = line
        .tokens
        .iter()
        .map(|t| t.text.chars().count() + t.space_after.chars().count())
        .sum::<usize>()
        .max(1);
    let mut cursor_chars = 0usize;
    let mut focus_chars: Option<f32> = None;

    for tok in &line.tokens {
        let tok_chars: Vec<char> = tok.text.chars().collect();
        let n = tok_chars.len();
        let dur = (tok.end_sec - tok.start_sec).max(0.06);
        let raw = ((smooth_sec - tok.start_sec) / dur).clamp(0.0, 1.0) as f32;
        let eased = raw * raw * (3.0 - 2.0 * raw);

        if eased <= 0.002 {
            if focus_chars.is_none() {
                focus_chars = Some(cursor_chars as f32);
            }
            job.append(
                &tok.text,
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color: unsung_col,
                    ..Default::default()
                },
            );
        } else if eased >= 0.998 {
            job.append(
                &tok.text,
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color: sung_col,
                    ..Default::default()
                },
            );
        } else {
            focus_chars = Some(cursor_chars as f32 + eased * n as f32);
            let span = n.max(1) as f32;
            let mut buf = String::with_capacity(4);
            for (ci, ch) in tok_chars.iter().enumerate() {
                // Smooth leading accent edge sweeping across each character into sung_col
                let local = ((eased * (span + 0.85)) - ci as f32).clamp(0.0, 1.0);
                let col = if local <= 0.01 {
                    unsung_col
                } else if local < 0.65 {
                    blend(unsung_col, wave_col, local / 0.65)
                } else {
                    blend(wave_col, sung_col, (local - 0.65) / 0.35)
                };
                buf.clear();
                buf.push(*ch);
                job.append(
                    &buf,
                    0.0,
                    TextFormat {
                        font_id: font_id.clone(),
                        color: col,
                        ..Default::default()
                    },
                );
            }
        }
        cursor_chars += n;

        if !tok.space_after.is_empty() {
            job.append(
                &tok.space_after,
                0.0,
                TextFormat {
                    font_id: font_id.clone(),
                    color: if eased >= 0.998 { sung_col } else { unsung_col },
                    ..Default::default()
                },
            );
            cursor_chars += tok.space_after.chars().count();
        }
    }

    let frac = (focus_chars.unwrap_or(total_chars as f32) / total_chars as f32).clamp(0.0, 1.0);
    (job, frac)
}

fn paint_panned_karaoke_galley(
    ctx: &egui::Context,
    painter: &egui::Painter,
    clip: Rect,
    center_y: f32,
    line_idx: usize,
    galley: std::sync::Arc<egui::Galley>,
    focus_frac: f32,
) {
    let id = Id::new("player_mini_karaoke_clock");
    let dt = ctx.input(|i| i.stable_dt).clamp(0.004, 0.05);
    let text_w = galley.size().x;
    let avail_w = clip.width().max(1.0);

    let scroll_x = if text_w > avail_w + 4.0 {
        let target = (focus_frac * text_w - avail_w * 0.42).clamp(0.0, text_w - avail_w);
        let mut cur_x = 0.0_f32;
        ctx.data_mut(|d| {
            if let Some(mut clk) = d.get_temp::<MiniKaraokeClock>(id) {
                if clk.active_idx != Some(line_idx) {
                    clk.active_idx = Some(line_idx);
                    clk.scroll_x = 0.0;
                }
                let factor = 1.0 - (-8.5 * dt).exp();
                clk.scroll_x += (target - clk.scroll_x) * factor;
                cur_x = clk.scroll_x;
                d.insert_temp(id, clk);
            }
        });
        cur_x
    } else {
        ctx.data_mut(|d| {
            if let Some(mut clk) = d.get_temp::<MiniKaraokeClock>(id) {
                clk.active_idx = Some(line_idx);
                clk.scroll_x = 0.0;
                d.insert_temp(id, clk);
            }
        });
        0.0
    };

    painter.with_clip_rect(clip).galley(
        Pos2::new(clip.left() - scroll_x, center_y - galley.size().y * 0.5),
        galley,
        Color32::WHITE,
    );
}

fn truncate_text_to_width(
    painter: &egui::Painter,
    text: &str,
    font_id: egui::FontId,
    max_width: f32,
) -> String {
    if max_width <= 8.0 {
        return String::new();
    }
    let full_w = painter
        .layout_no_wrap(text.to_string(), font_id.clone(), Color32::WHITE)
        .size()
        .x;
    if full_w <= max_width {
        return text.to_string();
    }
    let ellipsis = "...";
    let ellipsis_w = painter
        .layout_no_wrap(ellipsis.to_string(), font_id.clone(), Color32::WHITE)
        .size()
        .x;
    let target_w = (max_width - ellipsis_w).max(0.0);
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let candidate: String = chars[..mid].iter().collect();
        let w = painter
            .layout_no_wrap(candidate, font_id.clone(), Color32::WHITE)
            .size()
            .x;
        if w <= target_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let prefix: String = chars[..lo].iter().collect();
    format!("{}{}", prefix.trim_end(), ellipsis)
}

/// Exact 1:1 Floating Glass Player Dock + 60fps Mini Karaoke Lyrics Pill (`src/components/player_bar.tsx`)
pub fn show_floating_player_dock(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let screen = ctx.screen_rect();
    let is_compact = screen.width() <= COMPACT_UI_MAX_WIDTH;

    let smooth_sec = if let Some(ref tr) = state.current_track {
        update_mini_karaoke_clock(
            ctx,
            &tr.id,
            state.playback.position_ms,
            state.playback.is_playing,
        )
    } else {
        0.0
    };
    let smooth_ms = (smooth_sec.max(0.0) * 1000.0).round() as u64;

    if is_compact {
        // Right above 58px MobileBottomNav
        let dock_rect = Rect::from_min_max(
            Pos2::new(screen.left() + 8.0, screen.bottom() - 120.0),
            Pos2::new(screen.right() - 8.0, screen.bottom() - 62.0),
        );
        if dock_rect.width() < 240.0 {
            return;
        }
        egui::Area::new(Id::new("abyss_floating_player_dock"))
            .order(egui::Order::Middle)
            .fixed_pos(dock_rect.min)
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(dock_rect.size(), Sense::click());
                let dock_bg = if colors.is_light {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 248)
                } else {
                    let base = blend(colors.bg_base, colors.bg_surface, 0.55);
                    Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 246)
                };
                paint_glass_surface(
                    ui.painter(),
                    rect,
                    shaders,
                    RadiusToken::Md.px(),
                    dock_bg,
                    BorderKind::Subtle.color(colors, 0.0),
                    Color32::TRANSPARENT,
                    colors.accent,
                    0.0,
                );
                if let Some(ref tr) = state.current_track {
                    let dur = tr.duration_seconds.max(1) as f32;
                    let frac = (state.playback.position_ms as f32 / 1000.0 / dur).clamp(0.0, 1.0);
                    let prog_r = Rect::from_min_size(
                        Pos2::new(rect.left() + 10.0, rect.top() + 1.0),
                        Vec2::new((rect.width() - 20.0) * frac, 2.5),
                    );
                    ui.painter()
                        .rect_filled(prog_r, CornerRadius::same(2), colors.accent);
                }

                let inner = rect.shrink2(Vec2::new(10.0, 6.0));
                let mut cui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(inner)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                let show_dislike = rect.width() >= 520.0;
                let controls_w = if show_dislike { 168.0 } else { 136.0 };
                let info_area_w = (inner.width() - controls_w - 52.0).max(60.0);

                if let Some(track) = state.current_track.clone() {
                    let (cov_r, cov_resp) =
                        cui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
                    draw_cover_art(
                        &mut cui,
                        cov_r,
                        8,
                        track.cover_url.as_deref(),
                        None,
                        &track.title,
                        images,
                        false,
                        false,
                        0.0,
                        colors,
                    );
                    if cov_resp.clicked() {
                        state.close_all_overlays();
                        state.now_playing_open = true;
                    }
                    cui.add_space(8.0);
                    let (info_r, info_resp) =
                        cui.allocate_exact_size(Vec2::new(info_area_w, 40.0), Sense::click());
                    let p = cui.painter().with_clip_rect(info_r);
                    let title_max = (info_area_w - if track.is_explicit { 18.0 } else { 0.0 }).max(32.0);
                    let t_disp = truncate_text_to_width(
                        &p,
                        &track.title,
                        FontRole::Card.font_id(),
                        title_max,
                    );
                    let tg = p.layout_no_wrap(t_disp, FontRole::Card.font_id(), colors.text_primary);
                    let ty = info_r.top() + 12.0;
                    p.galley(
                        Pos2::new(info_r.left(), ty - tg.size().y * 0.5),
                        tg.clone(),
                        colors.text_primary,
                    );
                    if track.is_explicit {
                        draw_icon(
                            &p,
                            Rect::from_center_size(
                                Pos2::new((info_r.left() + tg.size().x + 9.0).min(info_r.right() - 7.0), ty),
                                Vec2::splat(12.5),
                            ),
                            Icon::Explicit,
                            colors.text_muted,
                        );
                    }

                    // Live inline karaoke ticker on mobile mini-player when synced & playing!
                    let mobile_karaoke = if !state.now_playing_open
                        && state.playback.is_playing
                        && state.lyrics.is_synced
                    {
                        state
                            .lyrics
                            .active_line_index(smooth_ms)
                            .and_then(|idx| state.lyrics.lines.get(idx).cloned().map(|l| (idx, l)))
                            .filter(|(_, l)| !l.text.trim().is_empty())
                    } else {
                        None
                    };

                    if let Some((l_idx, cur_l)) = mobile_karaoke {
                        let (job, focus_frac) = build_karaoke_line_job(
                            &cur_l,
                            smooth_sec,
                            FontRole::Micro.font_id(),
                            colors,
                        );
                        let galley = cui.fonts(|f| f.layout_job(job));
                        let sub_clip = Rect::from_min_max(
                            Pos2::new(info_r.left(), info_r.top() + 20.0),
                            info_r.right_bottom(),
                        );
                        paint_panned_karaoke_galley(
                            ctx,
                            cui.painter(),
                            sub_clip,
                            info_r.top() + 29.0,
                            l_idx,
                            galley,
                            focus_frac,
                        );
                        ctx.request_repaint();
                    } else {
                        let ay = info_r.top() + 29.0;
                        let bw = draw_track_source_badge(
                            &p,
                            Pos2::new(info_r.left() + 6.5, ay),
                            12.0,
                            &track,
                            colors.text_muted,
                        );
                        let ax = info_r.left() + bw + 4.0;
                        let a_disp = truncate_text_to_width(
                            &p,
                            &track.artist,
                            FontRole::Micro.font_id(),
                            (info_r.right() - ax).max(20.0),
                        );
                        p.text(
                            Pos2::new(ax, ay),
                            Align2::LEFT_CENTER,
                            &a_disp,
                            FontRole::Micro.font_id(),
                            colors.text_secondary,
                        );
                    }

                    if info_resp.clicked() {
                        state.close_all_overlays();
                        state.now_playing_open = true;
                    }
                } else {
                    cui.label(FontRole::Caption.text("Выбери трек или волну", colors.text_muted));
                }

                cui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if icon_button(
                        ui,
                        Icon::Queue,
                        28.0,
                        colors.text_secondary,
                        colors.bg_hover,
                        "Очередь",
                    )
                    .clicked()
                    {
                        state.toggle_overlay(ActiveOverlay::QueueDrawer);
                    }
                    if icon_button(
                        ui,
                        Icon::Next,
                        28.0,
                        colors.text_primary,
                        colors.bg_hover,
                        "Вперёд",
                    )
                    .clicked()
                    {
                        state.play_next(false, backend);
                    }
                    let (pr, presp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                    ui.painter()
                        .circle_filled(pr.center(), 17.0, colors.contrast_btn_bg);
                    if state.is_loading_stream {
                        let t = ui.ctx().input(|i| i.time) as f32;
                        let p = Pos2::new(
                            pr.center().x + (t * 5.0).cos() * 6.0,
                            pr.center().y + (t * 5.0).sin() * 6.0,
                        );
                        ui.painter().circle_filled(p, 2.5, colors.contrast_btn_fg);
                    } else {
                        let ic_r = pr.shrink(8.5);
                        draw_icon(
                            ui.painter(),
                            if state.playback.is_playing {
                                ic_r
                            } else {
                                ic_r.translate(Vec2::new(1.0, 0.0))
                            },
                            if state.playback.is_playing {
                                Icon::Pause
                            } else {
                                Icon::Play
                            },
                            colors.contrast_btn_fg,
                        );
                    }
                    if presp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        state.toggle_play_pause(backend);
                    }
                    if let Some(ref tr) = state.current_track.clone() {
                        if show_dislike {
                            if icon_button(
                                ui,
                                Icon::ThumbsDown,
                                28.0,
                                colors.text_secondary,
                                colors.bg_hover,
                                "Не нравится",
                            )
                            .clicked()
                            {
                                state.dislike_track(tr.clone(), backend);
                            }
                        }
                        let is_fav = state.is_favorite(&tr.id);
                        if icon_button(
                            ui,
                            if is_fav {
                                Icon::HeartFilled
                            } else {
                                Icon::Heart
                            },
                            28.0,
                            if is_fav {
                                colors.accent
                            } else {
                                colors.text_secondary
                            },
                            colors.bg_hover,
                            "Нравится",
                        )
                        .clicked()
                        {
                            state.toggle_favorite(tr, backend);
                        }
                    }
                });
            });
        return;
    }

    let dock_rect = Rect::from_min_max(
        Pos2::new(screen.left() + 14.0, screen.bottom() - 88.0),
        Pos2::new(screen.right() - 14.0, screen.bottom() - 12.0),
    );
    if dock_rect.width() < 320.0 {
        return;
    }

    // ── Floating Mini Karaoke Lyrics Pill (`.player-lyrics-pill`) ───────────
    let active_lyric = if !state.now_playing_open
        && !state.mini_ticker_hidden
        && state.current_track.is_some()
        && state.lyrics.is_synced
    {
        state
            .lyrics
            .active_line_index(smooth_ms)
            .and_then(|idx| {
                let cur = state.lyrics.lines.get(idx)?.clone();
                if cur.text.trim().is_empty() {
                    return None;
                }
                let nxt = state
                    .lyrics
                    .lines
                    .get(idx + 1)
                    .map(|l| l.text.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.to_string());
                Some((idx, cur, nxt))
            })
    } else {
        None
    };

    if let Some((line_idx, cur_line, next_line)) = active_lyric {
        if state.playback.is_playing {
            ctx.request_repaint();
        }
        let pill_w = 420.0_f32.min(dock_rect.width() - 40.0);
        let pill_h = if next_line.is_some() { 54.0 } else { 38.0 };
        let pill_pos = Pos2::new(
            dock_rect.center().x - pill_w * 0.5,
            dock_rect.top() - pill_h - 10.0,
        );
        egui::Area::new(Id::new("player_mini_lyrics_pill"))
            .order(egui::Order::Middle)
            .fixed_pos(pill_pos)
            .show(ctx, |ui| {
                let (pr, presp) =
                    ui.allocate_exact_size(Vec2::new(pill_w, pill_h), Sense::click());
                paint_glass_surface(
                    ui.painter(),
                    pr,
                    shaders,
                    RadiusToken::Md.px(),
                    colors.bg_glass,
                    BorderKind::Subtle.color(colors, 0.0),
                    colors.specular_top,
                    colors.accent,
                    0.0,
                );
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(pr.left() + 18.0, pr.center().y),
                        Vec2::splat(14.0),
                    ),
                    Icon::Lyrics,
                    colors.accent,
                );
                let left_icon_pad = 34.0;
                let close_btn_pad = 36.0;
                let max_text_w = (pill_w - left_icon_pad - close_btn_pad).max(40.0);
                let clip = Rect::from_min_max(
                    Pos2::new(pr.left() + left_icon_pad, pr.top() + 4.0),
                    Pos2::new(pr.right() - close_btn_pad, pr.bottom() - 4.0),
                );

                let cur_font = FontId::new(13.0, egui::FontFamily::Name("semibold".into()));
                let (job, focus_frac) =
                    build_karaoke_line_job(&cur_line, smooth_sec, cur_font, colors);
                let galley = ui.fonts(|f| f.layout_job(job));

                if let Some(nxt) = next_line {
                    let top_clip = Rect::from_min_max(
                        clip.min,
                        Pos2::new(clip.right(), pr.top() + 29.0),
                    );
                    paint_panned_karaoke_galley(
                        ctx,
                        ui.painter(),
                        top_clip,
                        pr.top() + 17.5,
                        line_idx,
                        galley,
                        focus_frac,
                    );

                    let p = ui.painter().with_clip_rect(clip);
                    let nxt_display = truncate_text_to_width(
                        &p,
                        &nxt,
                        FontRole::Micro.font_id(),
                        max_text_w,
                    );
                    p.text(
                        Pos2::new(clip.left(), pr.top() + 38.0),
                        Align2::LEFT_CENTER,
                        &nxt_display,
                        FontRole::Micro.font_id(),
                        colors.text_muted,
                    );
                } else {
                    paint_panned_karaoke_galley(
                        ctx,
                        ui.painter(),
                        clip,
                        pr.center().y,
                        line_idx,
                        galley,
                        focus_frac,
                    );
                }

                let x_r = Rect::from_center_size(
                    Pos2::new(pr.right() - 16.0, pr.center().y),
                    Vec2::splat(22.0),
                );
                let x_resp = ui.interact(x_r, Id::new("mini_lyric_close"), Sense::click());
                if x_resp.hovered() {
                    ui.painter()
                        .rect_filled(x_r, CornerRadius::same(11), colors.bg_hover);
                }
                draw_icon(
                    ui.painter(),
                    x_r.shrink(5.5),
                    Icon::Close,
                    if x_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_muted
                    },
                );
                if x_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Скрыть бегущую строку")
                    .clicked()
                {
                    state.mini_ticker_hidden = true;
                } else if presp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Открыть полноэкранный текст (F)")
                    .clicked()
                {
                    state.close_all_overlays();
                    state.now_playing_open = true;
                }
            });
    }

    // ── `.player-dock` ──────────────────────────────────────────────────────
    egui::Area::new(Id::new("abyss_floating_player_dock"))
        .order(egui::Order::Middle)
        .fixed_pos(dock_rect.min)
        .show(ctx, |ui| {
            let (rect, dock_resp) = ui.allocate_exact_size(dock_rect.size(), Sense::hover());

            let shadow_r = rect.translate(Vec2::new(0.0, 8.0)).expand(2.0);
            ui.painter().rect_filled(
                shadow_r,
                RadiusToken::Xl.corner(),
                Color32::from_rgba_unmultiplied(0, 0, 0, if colors.is_light { 24 } else { 115 }),
            );

            let hover_t = MotionSpec::animate_bool(
                ui,
                Id::new("dock_hover"),
                dock_resp.hovered(),
                MotionPreset::InteractivePress,
            );
            let dock_bg = if colors.is_light {
                Color32::from_rgba_unmultiplied(255, 255, 255, 248)
            } else {
                let base = blend(colors.bg_base, colors.bg_surface, 0.55);
                Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 246)
            };
            let dock_border = if colors.is_light {
                Color32::from_rgba_unmultiplied(17, 17, 22, 22)
            } else {
                Color32::from_rgba_unmultiplied(255, 255, 255, 14)
            };
            let dock_spec = if colors.is_light {
                Color32::from_rgba_unmultiplied(255, 255, 255, 160)
            } else {
                Color32::TRANSPARENT
            };
            paint_glass_surface(
                ui.painter(),
                rect,
                shaders,
                RadiusToken::Xl.px(),
                dock_bg,
                dock_border,
                dock_spec,
                colors.accent,
                hover_t,
            );

            let inner = rect.shrink2(Vec2::new(20.0, 0.0));
            let total_w = inner.width();
            let left_w = (total_w * 0.285).clamp(190.0, 340.0);
            let right_w = (total_w * 0.285).clamp(220.0, 330.0);
            let max_center_space = (total_w - left_w - right_w - 24.0).max(200.0);
            let center_w = max_center_space.min(540.0);

            let left_rect = Rect::from_min_size(inner.min, Vec2::new(left_w, inner.height()));
            let right_rect = Rect::from_min_size(
                Pos2::new(inner.right() - right_w, inner.top()),
                Vec2::new(right_w, inner.height()),
            );
            let center_x = (inner.center().x - center_w * 0.5).clamp(
                left_rect.right() + 12.0,
                (right_rect.left() - center_w - 12.0).max(left_rect.right() + 12.0),
            );
            let center_rect = Rect::from_min_size(
                Pos2::new(center_x, inner.top()),
                Vec2::new(center_w, inner.height()),
            );

            // ── LEFT: 44px Cover + Title (+[E]) + SourceBadge + Artist + Like + Dislike ──
            let mut left_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(left_rect)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            {
                let ui = &mut left_ui;
                let (cov_r, cov_resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
                if let Some(track) = state.current_track.clone() {
                    draw_cover_art(
                        ui,
                        cov_r,
                        9,
                        track.cover_url.as_deref(),
                        None,
                        &track.title,
                        images,
                        false,
                        false,
                        0.0,
                        colors,
                    );
                    if cov_resp
                        .on_hover_text("Открыть на весь экран и текст (F)")
                        .clicked()
                    {
                        state.close_all_overlays();
                        state.now_playing_open = !state.now_playing_open;
                    }

                    ui.add_space(10.0);
                    let max_info_w = (left_w - 134.0).max(65.0);
                    let title_full_w = ui
                        .painter()
                        .layout_no_wrap(
                            track.title.clone(),
                            FontRole::Card.font_id(),
                            colors.text_primary,
                        )
                        .size()
                        .x
                        + if track.is_explicit { 20.0 } else { 0.0 };
                    let artist_full_w = ui
                        .painter()
                        .layout_no_wrap(
                            track.artist.clone(),
                            FontRole::Caption.font_id(),
                            colors.text_secondary,
                        )
                        .size()
                        .x
                        + 20.0;
                    let info_w = title_full_w.max(artist_full_w).clamp(52.0, max_info_w);
                    let (info_r, _) =
                        ui.allocate_exact_size(Vec2::new(info_w, 42.0), Sense::hover());
                    let info_p = ui.painter().with_clip_rect(info_r);

                    let title_resp = ui.interact(
                        Rect::from_min_max(
                            info_r.left_top(),
                            Pos2::new(info_r.right(), info_r.center().y),
                        ),
                        Id::new("dock_title_click"),
                        Sense::click(),
                    );
                    let title_avail_w =
                        (info_w - if track.is_explicit { 19.0 } else { 0.0 }).max(32.0);
                    let title_disp = truncate_text_to_width(
                        &info_p,
                        &track.title,
                        FontRole::Card.font_id(),
                        title_avail_w,
                    );
                    let tg = info_p.layout_no_wrap(
                        title_disp,
                        FontRole::Card.font_id(),
                        colors.text_primary,
                    );
                    let ty = info_r.top() + 11.0;
                    info_p.galley(
                        Pos2::new(info_r.left(), ty - tg.size().y * 0.5),
                        tg.clone(),
                        colors.text_primary,
                    );
                    if track.is_explicit {
                        draw_icon(
                            &info_p,
                            Rect::from_center_size(
                                Pos2::new(
                                    (info_r.left() + tg.size().x + 10.0).min(info_r.right() - 7.0),
                                    ty,
                                ),
                                Vec2::splat(13.0),
                            ),
                            Icon::Explicit,
                            colors.text_muted,
                        );
                    }
                    if title_resp.clicked() {
                        state.close_all_overlays();
                        state.now_playing_open = true;
                    }

                    let ay = info_r.top() + 30.0;
                    let bw = draw_track_source_badge(
                        &info_p,
                        Pos2::new(info_r.left() + 7.0, ay),
                        13.0,
                        &track,
                        colors.text_muted,
                    );
                    let art_x = info_r.left() + bw + 5.0;
                    let art_resp = ui.interact(
                        Rect::from_min_max(
                            Pos2::new(art_x, info_r.center().y),
                            info_r.right_bottom(),
                        ),
                        Id::new("dock_artist_click"),
                        Sense::click(),
                    );
                    let art_disp = truncate_text_to_width(
                        &info_p,
                        &track.artist,
                        FontRole::Caption.font_id(),
                        (info_r.right() - art_x).max(24.0),
                    );
                    info_p.text(
                        Pos2::new(art_x, ay),
                        Align2::LEFT_CENTER,
                        &art_disp,
                        FontRole::Caption.font_id(),
                        if art_resp.hovered() {
                            colors.text_primary
                        } else {
                            colors.text_secondary
                        },
                    );
                    if art_resp.clicked() {
                        state.navigate(
                            NavTab::Artist {
                                name: track.artist.clone(),
                                id: track.artist_id.clone(),
                            },
                            backend,
                        );
                    }

                    ui.add_space(10.0);
                    let is_fav = state.is_favorite(&track.id);
                    if icon_button(
                        ui,
                        if is_fav {
                            Icon::HeartFilled
                        } else {
                            Icon::Heart
                        },
                        28.0,
                        if is_fav {
                            colors.accent
                        } else {
                            colors.text_secondary
                        },
                        colors.bg_hover,
                        "В избранное (L)",
                    )
                    .clicked()
                    {
                        state.toggle_favorite(&track, backend);
                    }

                    ui.add_space(2.0);
                    if icon_button(
                        ui,
                        Icon::ThumbsDown,
                        28.0,
                        colors.text_secondary,
                        colors.bg_hover,
                        "Не нравится — убрать из Моей волны",
                    )
                    .clicked()
                    {
                        state.dislike_track(track, backend);
                    }
                } else {
                    ui.painter()
                        .rect_filled(cov_r, CornerRadius::same(9), colors.bg_elevated);
                    draw_icon(
                        ui.painter(),
                        cov_r.shrink(13.0),
                        Icon::Music,
                        colors.text_muted,
                    );
                    ui.add_space(8.0);
                    ui.label(FontRole::Caption.text("Трек не выбран", colors.text_muted));
                }
            }

            // ── CENTER: Transport + Smooth Seek Bar ──
            let mut center_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(center_rect)
                    .layout(Layout::top_down(Align::Center)),
            );
            {
                let ui = &mut center_ui;
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(7.0);

                let transport_w = 30.0 * 4.0 + 36.0 + 8.0 * 4.0;
                ui.allocate_ui_with_layout(
                    Vec2::new(transport_w, 36.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        if icon_button(
                            ui,
                            Icon::Shuffle,
                            30.0,
                            if state.shuffle_enabled {
                                colors.accent
                            } else {
                                colors.text_secondary
                            },
                            colors.bg_hover,
                            "Перемешать",
                        )
                        .clicked()
                        {
                            state.shuffle_enabled = !state.shuffle_enabled;
                        }

                        if icon_button(
                            ui,
                            Icon::Prev,
                            30.0,
                            colors.text_primary,
                            colors.bg_hover,
                            "Назад",
                        )
                        .clicked()
                        {
                            state.play_prev(backend);
                        }

                        let (play_r, play_resp) =
                            ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                        let ht = MotionSpec::animate_bool(
                            ui,
                            Id::new("dock_play_btn"),
                            play_resp.hovered(),
                            MotionPreset::InteractivePress,
                        );
                        ui.painter().circle_filled(
                            play_r.center(),
                            18.0 * (1.0 + ht * 0.04),
                            blend(colors.contrast_btn_bg, Color32::WHITE, ht * 0.5),
                        );
                        if state.is_loading_stream {
                            let t = ui.ctx().input(|i| i.time) as f32;
                            let p = Pos2::new(
                                play_r.center().x + (t * 5.0).cos() * 6.5,
                                play_r.center().y + (t * 5.0).sin() * 6.5,
                            );
                            ui.painter().circle_filled(p, 2.8, colors.contrast_btn_fg);
                        } else {
                            let ic_r = play_r.shrink(9.0);
                            draw_icon(
                                ui.painter(),
                                if state.playback.is_playing {
                                    ic_r
                                } else {
                                    ic_r.translate(Vec2::new(1.0, 0.0))
                                },
                                if state.playback.is_playing {
                                    Icon::Pause
                                } else {
                                    Icon::Play
                                },
                                colors.contrast_btn_fg,
                            );
                        }
                        if play_resp
                            .on_hover_text("Пауза / Воспроизведение (Space)")
                            .clicked()
                        {
                            state.toggle_play_pause(backend);
                        }

                        if icon_button(
                            ui,
                            Icon::Next,
                            30.0,
                            colors.text_primary,
                            colors.bg_hover,
                            "Вперёд",
                        )
                        .clicked()
                        {
                            state.play_next(false, backend);
                        }

                        let (rep_ic, rep_col) = match state.repeat_mode {
                            RepeatMode::Off => (Icon::Repeat, colors.text_secondary),
                            RepeatMode::All => (Icon::Repeat, colors.accent),
                            RepeatMode::One => (Icon::RepeatOne, colors.accent),
                        };
                        if icon_button(ui, rep_ic, 30.0, rep_col, colors.bg_hover, "Повтор")
                            .clicked()
                        {
                            state.repeat_mode = match state.repeat_mode {
                                RepeatMode::Off => RepeatMode::All,
                                RepeatMode::All => RepeatMode::One,
                                RepeatMode::One => RepeatMode::Off,
                            };
                        }
                    },
                );

                ui.add_space(4.0);

                let seek_row_w = center_w.min(500.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(seek_row_w, 18.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;

                        let dur = state
                            .current_track
                            .as_ref()
                            .map(|t| t.duration_seconds)
                            .unwrap_or(0)
                            .max(1);
                        let mut pos_f =
                            (state.playback.position_ms as f32 / 1000.0).min(dur as f32);

                        let (left_t_r, _) =
                            ui.allocate_exact_size(Vec2::new(36.0, 18.0), Sense::hover());
                        ui.painter().text(
                            Pos2::new(left_t_r.right(), left_t_r.center().y),
                            Align2::RIGHT_CENTER,
                            format_duration(state.playback.position_sec),
                            FontRole::Tabular.font_id(),
                            colors.text_muted,
                        );

                        let slider_w = (seek_row_w - 36.0 * 2.0 - 16.0).max(80.0);
                        let (_, changed) = smooth_slider(
                            ui,
                            Id::new("dock_seek_slider"),
                            &mut pos_f,
                            0.0,
                            dur as f32,
                            slider_w,
                            colors.accent,
                            with_alpha(colors.text_muted, 65),
                        );
                        if changed && state.current_track.is_some() {
                            backend.seek(pos_f as u64);
                        }

                        let (right_t_r, _) =
                            ui.allocate_exact_size(Vec2::new(36.0, 18.0), Sense::hover());
                        ui.painter().text(
                            Pos2::new(right_t_r.left(), right_t_r.center().y),
                            Align2::LEFT_CENTER,
                            format_duration(
                                state
                                    .current_track
                                    .as_ref()
                                    .map(|t| t.duration_seconds)
                                    .unwrap_or(0),
                            ),
                            FontRole::Tabular.font_id(),
                            colors.text_muted,
                        );
                    },
                );
            }

            // ── RIGHT: Room -> Lyrics -> EQ -> Queue -> 1px Divider -> Mute -> Volume ──
            let mut right_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(right_rect)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            {
                let ui = &mut right_ui;
                ui.spacing_mut().item_spacing.x = 4.0;

                let mut vol = if state.playback.is_muted {
                    0.0
                } else {
                    state.playback.volume
                };
                let (_, vol_changed) = smooth_slider(
                    ui,
                    Id::new("dock_vol_slider"),
                    &mut vol,
                    0.0,
                    1.0,
                    88.0,
                    colors.accent,
                    with_alpha(colors.text_muted, 65),
                );
                if vol_changed {
                    backend.set_volume(vol);
                }

                if icon_button(
                    ui,
                    if state.playback.is_muted || state.playback.volume <= 0.001 {
                        Icon::VolumeMute
                    } else {
                        Icon::Volume
                    },
                    32.0,
                    colors.text_secondary,
                    colors.bg_hover,
                    "Звук (M)",
                )
                .clicked()
                {
                    backend.toggle_mute();
                }

                let (div_r, _) = ui.allocate_exact_size(Vec2::new(9.0, 18.0), Sense::hover());
                ui.painter().line_segment(
                    [
                        Pos2::new(div_r.center().x, div_r.top()),
                        Pos2::new(div_r.center().x, div_r.bottom()),
                    ],
                    Stroke::new(1.0_f32, with_alpha(colors.text_muted, 45)),
                );

                let dock_toggle_btn = |ui: &mut egui::Ui,
                                       icon: Icon,
                                       active: bool,
                                       badge: Option<usize>,
                                       tooltip: &str| {
                    let (r, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
                    if active {
                        ui.painter().rect_filled(
                            r,
                            CornerRadius::same(8),
                            with_alpha(colors.accent, 34),
                        );
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(r, CornerRadius::same(8), colors.bg_hover);
                    }
                    draw_icon(
                        ui.painter(),
                        r.shrink(7.0),
                        icon,
                        if active {
                            colors.accent
                        } else {
                            colors.text_secondary
                        },
                    );
                    if let Some(cnt) = badge.filter(|&c| c > 0) {
                        let bc = Pos2::new(r.right() - 4.0, r.top() + 4.0);
                        ui.painter().circle_filled(bc, 7.0, colors.accent);
                        ui.painter().text(
                            bc,
                            Align2::CENTER_CENTER,
                            format!("{}", cnt),
                            FontId::new(8.5, egui::FontFamily::Name("bold".into())),
                            colors.accent_on,
                        );
                    }
                    resp.on_hover_text(tooltip)
                };

                if dock_toggle_btn(
                    ui,
                    Icon::Queue,
                    state.active_overlay.is_queue(),
                    None,
                    "Очередь воспроизведения",
                )
                .clicked()
                {
                    state.toggle_overlay(ActiveOverlay::QueueDrawer);
                }

                if dock_toggle_btn(
                    ui,
                    Icon::Sliders,
                    state.active_overlay.is_equalizer(),
                    None,
                    "Эквалайзер (E)",
                )
                .clicked()
                {
                    state.toggle_overlay(ActiveOverlay::Equalizer);
                }

                let lyrics_active = state.now_playing_open
                    || (!state.mini_ticker_hidden
                        && state.current_track.is_some()
                        && state.lyrics.is_synced);
                if dock_toggle_btn(ui, Icon::Lyrics, lyrics_active, None, "Текст песни (F)")
                    .clicked()
                {
                    if state.mini_ticker_hidden {
                        state.mini_ticker_hidden = false;
                    }
                    if state.current_track.is_some() {
                        state.close_all_overlays();
                        state.now_playing_open = !state.now_playing_open;
                    }
                }

                let room_active =
                    state.active_overlay.is_room() || state.room_snapshot.is_some();
                let room_cnt = state.room_snapshot.as_ref().map(|s| s.members.len());
                if dock_toggle_btn(
                    ui,
                    Icon::Room,
                    room_active,
                    room_cnt,
                    "Совместное прослушивание (комната)",
                )
                .clicked()
                {
                    state.toggle_overlay(ActiveOverlay::RoomPanel);
                }
            }
        });
}
