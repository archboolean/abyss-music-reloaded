use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab, RepeatMode};
use crate::ui::design_system::{MotionSpec, ScrollKind};
use crate::ui::icons::{draw_icon, draw_track_source_badge, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_ambient_glow_shader, SharedShaders};
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::widgets::{draw_track_cover_art, format_duration, icon_button, smooth_slider};

const COMPACT_BREAKPOINT_PX: f32 = 760.0;
const DESKTOP_MAX_WIDTH_PX: f32 = 1180.0;
const DRUM_CENTER_RATIO: f32 = 0.34;
const SPRING_OMEGA: f32 = 7.6;
const MANUAL_SCROLL_LOCK_SEC: f64 = 2.8;

/// Exact 1:1 Fullscreen Now Playing & Karaoke Lyrics Overlay (`now_playing_overlay.tsx`)
pub fn show_now_playing_overlay(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let raw = ctx.animate_bool_with_time(
        Id::new("now_playing_anim"),
        state.now_playing_open,
        MotionSpec::BASE_SEC,
    );
    if raw > 0.001 && raw < 0.999 {
        ctx.request_repaint();
    }
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }
    let Some(track) = state.current_track.clone() else {
        state.now_playing_open = false;
        return;
    };

    // Maintain smooth phase-locked karaoke clock in `ctx.data`
    let clock_sec = update_phase_locked_clock(
        ctx,
        &track.id,
        state.playback.position_ms,
        state.playback.is_playing,
        state.now_playing_open,
    );
    if state.playback.is_playing && state.now_playing_open {
        ctx.request_repaint();
    }

    let screen = ctx.screen_rect();
    // Start strictly BELOW the 34px titlebar so window Close (×), Maximize, Minimize ALWAYS stay clickable!
    let top_bar_h = 34.0;
    let overlay_rect = Rect::from_min_max(
        Pos2::new(screen.left(), screen.top() + top_bar_h),
        screen.max,
    );
    let slide_y = (1.0 - anim) * 28.0;
    let rect = overlay_rect.translate(Vec2::new(0.0, slide_y));

    let dom = images
        .dominant_color_for_track(track.cover_url.as_deref(), &track.artist, &track.title)
        .unwrap_or(colors.accent);

    egui::Area::new(Id::new("now_playing_overlay"))
        .order(egui::Order::Foreground)
        .constrain(false)
        .fade_in(false)
        .default_size(overlay_rect.size())
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.multiply_opacity(anim);
            let (full_r, _) = ui.allocate_exact_size(overlay_rect.size(), Sense::click());
            let time = ui.ctx().input(|i| i.time) as f32;

            // 100% opaque solid dark backing + GPU ambient glow (single opacity pass, zero double-blend)
            let opaque_bg = Color32::from_rgb(10, 10, 14);
            paint_ambient_glow_shader(
                ui.painter(),
                full_r,
                shaders,
                time,
                0.0,
                opaque_bg,
                dom,
                colors.accent2,
                Color32::TRANSPARENT,
                0.38,
            );

            let pad_x = if full_r.width() <= COMPACT_BREAKPOINT_PX {
                22.0
            } else {
                38.0
            };
            let pad_y = if full_r.width() <= COMPACT_BREAKPOINT_PX {
                24.0
            } else {
                36.0
            };
            let inner = full_r.shrink2(Vec2::new(pad_x, pad_y));
            let is_compact = inner.width() <= COMPACT_BREAKPOINT_PX;

            let tab_id = Id::new("np_compact_lyrics_tab");
            let mut compact_show_lyrics: bool =
                ui.ctx().data_mut(|d| d.get_temp(tab_id)).unwrap_or(false);
            if !is_compact && compact_show_lyrics {
                compact_show_lyrics = false;
                ui.ctx().data_mut(|d| d.insert_temp(tab_id, false));
            }

            let mut root = ui.new_child(egui::UiBuilder::new().max_rect(inner));

            // ── Top bar: subtle ChevronDown on left, 2-pill switcher on compact, subtle Queue + Sliders EQ on right ──
            let (top_r, _) =
                root.allocate_exact_size(Vec2::new(root.available_width(), 36.0), Sense::hover());

            let close_r = Rect::from_min_size(
                Pos2::new(top_r.left(), top_r.center().y - 17.0),
                Vec2::splat(34.0),
            );
            let close_resp = root.interact(close_r, Id::new("np_close_chev"), Sense::click());
            if close_resp.hovered() {
                root.painter().circle_filled(
                    close_r.center(),
                    17.0,
                    with_alpha(Color32::WHITE, 22),
                );
            }
            draw_icon(
                root.painter(),
                close_r.shrink(7.0),
                Icon::ChevronDown,
                with_alpha(Color32::WHITE, if close_resp.hovered() { 255 } else { 110 }),
            );
            if close_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Свернуть (Esc / F)")
                .clicked()
            {
                state.now_playing_open = false;
            }

            if is_compact {
                // Sleek 2-pill tab switcher (`Плеер` | `Текст`)
                let pill_wrap =
                    Rect::from_center_size(top_r.center(), Vec2::new(168.0, 32.0));
                root.painter().rect_filled(
                    pill_wrap,
                    CornerRadius::same(16),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                );
                root.painter().rect_stroke(
                    pill_wrap,
                    CornerRadius::same(16),
                    Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                    ),
                    egui::StrokeKind::Inside,
                );

                let inner_pill = pill_wrap.shrink(3.0);
                let half_w = inner_pill.width() * 0.5;
                let player_tab_r =
                    Rect::from_min_size(inner_pill.min, Vec2::new(half_w, inner_pill.height()));
                let lyrics_tab_r = Rect::from_min_size(
                    Pos2::new(inner_pill.left() + half_w, inner_pill.top()),
                    Vec2::new(half_w, inner_pill.height()),
                );

                let p_resp =
                    root.interact(player_tab_r, Id::new("np_tab_player"), Sense::click());
                let l_resp =
                    root.interact(lyrics_tab_r, Id::new("np_tab_lyrics"), Sense::click());

                let active_tab_r = if compact_show_lyrics {
                    lyrics_tab_r
                } else {
                    player_tab_r
                };
                root.painter().rect_filled(
                    active_tab_r,
                    CornerRadius::same(13),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 38),
                );

                let tab_font =
                    FontId::new(12.5, egui::FontFamily::Name("semibold".into()));
                root.painter().text(
                    player_tab_r.center(),
                    Align2::CENTER_CENTER,
                    "Плеер",
                    tab_font.clone(),
                    if !compact_show_lyrics {
                        Color32::WHITE
                    } else if p_resp.hovered() {
                        with_alpha(Color32::WHITE, 220)
                    } else {
                        with_alpha(Color32::WHITE, 155)
                    },
                );
                root.painter().text(
                    lyrics_tab_r.center(),
                    Align2::CENTER_CENTER,
                    "Текст",
                    tab_font,
                    if compact_show_lyrics {
                        Color32::WHITE
                    } else if l_resp.hovered() {
                        with_alpha(Color32::WHITE, 220)
                    } else {
                        with_alpha(Color32::WHITE, 155)
                    },
                );

                if p_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    compact_show_lyrics = false;
                    root.ctx().data_mut(|d| d.insert_temp(tab_id, false));
                }
                if l_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    compact_show_lyrics = true;
                    root.ctx().data_mut(|d| d.insert_temp(tab_id, true));
                }
            }

            let eq_r = Rect::from_min_size(
                Pos2::new(top_r.right() - 34.0, top_r.center().y - 17.0),
                Vec2::splat(34.0),
            );
            let eq_resp = root.interact(eq_r, Id::new("np_eq_btn"), Sense::click());
            if eq_resp.hovered() {
                root.painter()
                    .circle_filled(eq_r.center(), 17.0, with_alpha(Color32::WHITE, 22));
            }
            draw_icon(
                root.painter(),
                eq_r.shrink(7.5),
                Icon::Sliders,
                with_alpha(Color32::WHITE, if eq_resp.hovered() { 255 } else { 110 }),
            );
            if eq_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Эквалайзер")
                .clicked()
            {
                state.toggle_overlay(ActiveOverlay::Equalizer);
            }

            let q_r = Rect::from_min_size(
                Pos2::new(eq_r.left() - 38.0, top_r.center().y - 17.0),
                Vec2::splat(34.0),
            );
            let q_resp = root.interact(q_r, Id::new("np_queue_btn"), Sense::click());
            if q_resp.hovered() {
                root.painter()
                    .circle_filled(q_r.center(), 17.0, with_alpha(Color32::WHITE, 22));
            }
            draw_icon(
                root.painter(),
                q_r.shrink(7.5),
                Icon::Queue,
                with_alpha(Color32::WHITE, if q_resp.hovered() { 255 } else { 110 }),
            );
            if q_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Очередь воспроизведения")
                .clicked()
            {
                state.toggle_overlay(ActiveOverlay::QueueDrawer);
            }

            if !is_compact {
                let lyr_r = Rect::from_min_size(
                    Pos2::new(q_r.left() - 38.0, top_r.center().y - 17.0),
                    Vec2::splat(34.0),
                );
                let lyr_resp = root.interact(lyr_r, Id::new("np_lyrics_toggle_btn"), Sense::click());
                if lyr_resp.hovered() || state.now_playing_show_lyrics {
                    root.painter().circle_filled(
                        lyr_r.center(),
                        17.0,
                        with_alpha(
                            if state.now_playing_show_lyrics {
                                colors.accent
                            } else {
                                Color32::WHITE
                            },
                            if lyr_resp.hovered() { 42 } else { 26 },
                        ),
                    );
                }
                draw_icon(
                    root.painter(),
                    lyr_r.shrink(7.5),
                    Icon::Lyrics,
                    if state.now_playing_show_lyrics {
                        colors.accent
                    } else {
                        with_alpha(Color32::WHITE, if lyr_resp.hovered() { 255 } else { 110 })
                    },
                );
                if lyr_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if state.now_playing_show_lyrics {
                        "Скрыть текст песни"
                    } else {
                        "Показать текст песни"
                    })
                    .clicked()
                {
                    state.now_playing_show_lyrics = !state.now_playing_show_lyrics;
                }
            }

            root.add_space(if is_compact { 16.0 } else { 24.0 });

            let body_h = (root.available_height() - 8.0).max(240.0);

            if is_compact {
                if !compact_show_lyrics {
                    let col_w = inner.width().min(360.0);
                    let col_x = inner.left() + (inner.width() - col_w) * 0.5;
                    let col_rect = Rect::from_min_size(
                        Pos2::new(col_x, root.cursor().top()),
                        Vec2::new(col_w, body_h),
                    );
                    let mut player_ui =
                        root.new_child(egui::UiBuilder::new().max_rect(col_rect));
                    render_player_column(
                        &mut player_ui,
                        state,
                        backend,
                        images,
                        colors,
                        &track,
                        col_w,
                        body_h,
                        clock_sec,
                    );
                } else {
                    let mini_h = 62.0;
                    let lyrics_h = (body_h - mini_h - 10.0).max(160.0);
                    let lyr_rect = Rect::from_min_size(
                        Pos2::new(inner.left(), root.cursor().top()),
                        Vec2::new(inner.width(), lyrics_h),
                    );
                    let mut lyr_ui =
                        root.new_child(egui::UiBuilder::new().max_rect(lyr_rect));
                    render_lyrics_column(
                        &mut lyr_ui,
                        state,
                        backend,
                        &track,
                        inner.width(),
                        lyrics_h,
                        clock_sec,
                        true,
                    );

                    // Compact bottom mini transport bar (`np-lyrics-mini-bar`)
                    let mini_rect = Rect::from_min_size(
                        Pos2::new(inner.left(), lyr_rect.bottom() + 10.0),
                        Vec2::new(inner.width(), mini_h - 6.0),
                    );
                    render_compact_lyrics_minibar(
                        &mut root,
                        mini_rect,
                        state,
                        backend,
                        &track,
                        clock_sec,
                    );
                }
            } else {
                // Desktop (`> 760.0`): 2-column centered layout (`max_width = 1180.0`, left `280..360px`, right `1fr`)
                let show_lyrics = state.now_playing_show_lyrics;
                let stage_w = if show_lyrics {
                    inner.width().min(DESKTOP_MAX_WIDTH_PX)
                } else {
                    360.0_f32.min(inner.width())
                };
                let stage_x = inner.left() + (inner.width() - stage_w) * 0.5;
                let stage_top = root.cursor().top();

                if show_lyrics {
                    let left_w = (stage_w * 0.32).clamp(280.0, 360.0);
                    let col_gap = (stage_w * 0.048).clamp(32.0, 56.0);
                    let right_w = (stage_w - left_w - col_gap).max(260.0);

                    let left_rect = Rect::from_min_size(
                        Pos2::new(stage_x, stage_top),
                        Vec2::new(left_w, body_h),
                    );
                    let mut left_ui =
                        root.new_child(egui::UiBuilder::new().max_rect(left_rect));
                    render_player_column(
                        &mut left_ui,
                        state,
                        backend,
                        images,
                        colors,
                        &track,
                        left_w,
                        body_h,
                        clock_sec,
                    );

                    let right_rect = Rect::from_min_size(
                        Pos2::new(left_rect.right() + col_gap, stage_top),
                        Vec2::new(right_w, body_h),
                    );
                    let mut right_ui =
                        root.new_child(egui::UiBuilder::new().max_rect(right_rect));
                    render_lyrics_column(
                        &mut right_ui,
                        state,
                        backend,
                        &track,
                        right_w,
                        body_h,
                        clock_sec,
                        false,
                    );
                } else {
                    let single_rect = Rect::from_min_size(
                        Pos2::new(stage_x, stage_top),
                        Vec2::new(stage_w, body_h),
                    );
                    let mut single_ui =
                        root.new_child(egui::UiBuilder::new().max_rect(single_rect));
                    render_player_column(
                        &mut single_ui,
                        state,
                        backend,
                        images,
                        colors,
                        &track,
                        stage_w,
                        body_h,
                        clock_sec,
                    );
                }
            }
        });
}

fn clock_state_id() -> Id {
    Id::new("np_phase_locked_clock")
}

/// Phase-locked clock: advances smoothly by `dt` while playing and blends `0.65` toward
/// `position_ms / 1000.0` on new samples, snapping immediately if drift exceeds `0.14s`.
fn update_phase_locked_clock(
    ctx: &egui::Context,
    track_id: &str,
    position_ms: u64,
    is_playing: bool,
    is_open: bool,
) -> f64 {
    let id = clock_state_id();
    let (mut pos_sec, mut last_ms, mut last_tid, mut was_playing, mut was_open): (
        f64,
        u64,
        String,
        bool,
        bool,
    ) = ctx
        .data_mut(|d| d.get_temp(id))
        .unwrap_or((0.0, 0, String::new(), false, false));

    let sampled_sec = position_ms as f64 / 1000.0;
    let dt = (ctx.input(|i| i.stable_dt) as f64).clamp(0.0, 0.1);

    if last_tid != track_id || (is_open && !was_open) {
        pos_sec = sampled_sec;
        last_ms = position_ms;
        last_tid = track_id.to_string();
        was_playing = is_playing;
        was_open = is_open;
    } else if !is_playing {
        pos_sec = sampled_sec;
        last_ms = position_ms;
        was_playing = false;
        was_open = is_open;
    } else {
        pos_sec += dt;
        if !was_playing {
            pos_sec = sampled_sec;
            last_ms = position_ms;
            was_playing = true;
        } else if position_ms != last_ms {
            last_ms = position_ms;
            let drift = sampled_sec - pos_sec;
            if drift.abs() > 0.14 {
                pos_sec = sampled_sec;
            } else {
                pos_sec += drift * 0.65;
            }
        } else if (sampled_sec - pos_sec).abs() > 0.35 {
            pos_sec = sampled_sec;
        }
        was_open = is_open;
    }

    ctx.data_mut(|d| d.insert_temp(id, (pos_sec, last_ms, last_tid, was_playing, was_open)));
    pos_sec.max(0.0)
}

fn snap_phase_locked_clock(ctx: &egui::Context, track_id: &str, new_sec: f64, is_playing: bool) {
    let clamped = new_sec.max(0.0);
    let ms = (clamped * 1000.0).round() as u64;
    ctx.data_mut(|d| {
        d.insert_temp(
            clock_state_id(),
            (clamped, ms, track_id.to_string(), is_playing, true),
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn render_player_column(
    ui: &mut egui::Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
    track: &TrackItem,
    col_w: f32,
    body_h: f32,
    clock_sec: f64,
) {
    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
        let ctl_w = col_w.clamp(240.0, 320.0);
        let cov_sz = (ctl_w - 8.0).min(body_h - 262.0).clamp(184.0, 304.0);
        ui.add_space(((body_h - cov_sz - 258.0) * 0.38).max(0.0));

        // 1. Square Rounded Cover Art
        let (cov_r, _) = ui.allocate_exact_size(Vec2::splat(cov_sz), Sense::hover());
        draw_track_cover_art(
            ui,
            cov_r,
            18,
            track,
            images,
            false,
            false,
            0.0,
            colors,
        );

        ui.add_space(16.0);

        // 2. 28-bar Audio-Reactive Visualizer (`300x36px`)
        let vis_w = 300.0_f32.min(col_w);
        let (spec_r, _) = ui.allocate_exact_size(Vec2::new(vis_w, 36.0), Sense::hover());
        paint_visualizer_28(
            ui,
            spec_r,
            colors.accent,
            state.playback.is_playing,
            state.playback.audio_level,
        );

        ui.add_space(12.0);

        // 3. Meta Row: Left Title + Explicit + SourceBadge + Artist | Right ThumbsDown + Heart
        let meta_w = ctl_w.max(cov_sz).min(col_w);
        let (meta_r, _) = ui.allocate_exact_size(Vec2::new(meta_w, 48.0), Sense::hover());
        let max_title_w = (meta_w - 74.0).max(90.0);
        let is_exp = track.is_explicit;
        let title_g = ui.painter().layout_no_wrap(
            track.title.clone(),
            FontId::new(20.0, egui::FontFamily::Name("bold".into())),
            Color32::WHITE,
        );
        let tw = title_g
            .size()
            .x
            .min(max_title_w - if is_exp { 20.0 } else { 0.0 });
        let t_clip = Rect::from_min_size(
            Pos2::new(meta_r.left(), meta_r.top()),
            Vec2::new(tw, 26.0),
        );
        ui.painter().with_clip_rect(t_clip).galley(
            Pos2::new(meta_r.left(), meta_r.top() + 2.0),
            title_g,
            Color32::WHITE,
        );
        if is_exp {
            draw_icon(
                ui.painter(),
                Rect::from_center_size(
                    Pos2::new(meta_r.left() + tw + 11.0, meta_r.top() + 14.0),
                    Vec2::splat(15.0),
                ),
                Icon::Explicit,
                with_alpha(Color32::WHITE, 190),
            );
        }

        // Source badge + clickable artist
        let bw = draw_track_source_badge(
            ui.painter(),
            Pos2::new(meta_r.left() + 7.0, meta_r.top() + 36.0),
            14.0,
            track,
            with_alpha(Color32::WHITE, 170),
        );
        let art_x = meta_r.left() + bw + 6.0;
        let art_r = Rect::from_min_size(
            Pos2::new(art_x, meta_r.top() + 26.0),
            Vec2::new((max_title_w - (art_x - meta_r.left())).max(60.0), 20.0),
        );
        let art_resp = ui.interact(art_r, Id::new("np_artist_lnk"), Sense::click());
        let art_g = ui.painter().layout_no_wrap(
            track.artist.clone(),
            FontId::new(13.5, egui::FontFamily::Name("medium".into())),
            if art_resp.hovered() {
                Color32::WHITE
            } else {
                with_alpha(Color32::WHITE, 170)
            },
        );
        ui.painter()
            .with_clip_rect(art_r)
            .galley(Pos2::new(art_x, meta_r.top() + 28.0), art_g, Color32::WHITE);
        if art_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            let artist_name = track
                .artist
                .split(&[',', ';'][..])
                .next()
                .unwrap_or(&track.artist)
                .trim()
                .to_string();
            state.now_playing_open = false;
            state.navigate(
                NavTab::Artist {
                    name: artist_name,
                    id: track
                        .artist_id
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string()),
                },
                backend,
            );
        }

        // ThumbsDown & Heart on right of Meta Row
        let is_fav = state.is_favorite(&track.id);
        let heart_r = Rect::from_center_size(
            Pos2::new(meta_r.right() - 14.0, meta_r.center().y),
            Vec2::splat(30.0),
        );
        let heart_resp = ui.interact(heart_r, Id::new("np_fav_btn"), Sense::click());
        draw_icon(
            ui.painter(),
            heart_r.shrink(5.0),
            if is_fav {
                Icon::HeartFilled
            } else {
                Icon::Heart
            },
            if is_fav {
                colors.accent
            } else if heart_resp.hovered() {
                Color32::WHITE
            } else {
                with_alpha(Color32::WHITE, 175)
            },
        );
        if heart_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Мне нравится (L)")
            .clicked()
        {
            state.toggle_favorite(track, backend);
        }

        let dis_r = Rect::from_center_size(
            Pos2::new(meta_r.right() - 46.0, meta_r.center().y),
            Vec2::splat(30.0),
        );
        let dis_resp = ui.interact(dis_r, Id::new("np_dislike_btn"), Sense::click());
        draw_icon(
            ui.painter(),
            dis_r.shrink(6.0),
            Icon::ThumbsDown,
            if dis_resp.hovered() {
                colors.danger
            } else {
                with_alpha(Color32::WHITE, 155)
            },
        );
        if dis_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Не нравится — убрать из Моей волны")
            .clicked()
        {
            state.dislike_track(track.clone(), backend);
        }

        ui.add_space(16.0);

        // 4. Transport Row: Shuffle | Prev | 54px White Play Circle | Next | Repeat
        let (ctl_r, _) = ui.allocate_exact_size(Vec2::new(meta_w, 54.0), Sense::hover());
        let gap = 14.0_f32;
        let row_w = 34.0 * 4.0 + 54.0 + gap * 4.0;
        let centered_ctl_r = Rect::from_min_size(
            Pos2::new(
                ctl_r.left() + ((ctl_r.width() - row_w) * 0.5).max(0.0),
                ctl_r.top(),
            ),
            Vec2::new(row_w.min(ctl_r.width()), ctl_r.height()),
        );
        let mut ctl_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(centered_ctl_r)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        ctl_ui.spacing_mut().item_spacing.x = gap;
        {
            let ui = &mut ctl_ui;
            if icon_button(
                ui,
                Icon::Shuffle,
                34.0,
                if state.shuffle_enabled {
                    colors.accent
                } else {
                    with_alpha(Color32::WHITE, 170)
                },
                with_alpha(Color32::WHITE, 20),
                "Перемешать",
            )
            .clicked()
            {
                state.shuffle_enabled = !state.shuffle_enabled;
            }

            if icon_button(
                ui,
                Icon::Prev,
                34.0,
                Color32::WHITE,
                with_alpha(Color32::WHITE, 20),
                "Предыдущий",
            )
            .clicked()
            {
                state.play_prev(backend);
            }

            let (pr, presp) = ui.allocate_exact_size(Vec2::splat(54.0), Sense::click());
            ui.painter().circle_filled(pr.center(), 27.0, Color32::WHITE);
            let ic_r = pr.shrink(15.0);
            draw_icon(
                ui.painter(),
                if state.playback.is_playing {
                    ic_r
                } else {
                    ic_r.translate(Vec2::new(1.5, 0.0))
                },
                if state.playback.is_playing {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                Color32::from_rgb(14, 14, 18),
            );
            if presp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                state.toggle_play_pause(backend);
            }

            if icon_button(
                ui,
                Icon::Next,
                34.0,
                Color32::WHITE,
                with_alpha(Color32::WHITE, 20),
                "Следующий",
            )
            .clicked()
            {
                state.play_next(false, backend);
            }

            let rep_icon = if state.repeat_mode == RepeatMode::One {
                Icon::RepeatOne
            } else {
                Icon::Repeat
            };
            if icon_button(
                ui,
                rep_icon,
                34.0,
                if state.repeat_mode != RepeatMode::Off {
                    colors.accent
                } else {
                    with_alpha(Color32::WHITE, 170)
                },
                with_alpha(Color32::WHITE, 20),
                "Повтор",
            )
            .clicked()
            {
                state.repeat_mode = match state.repeat_mode {
                    RepeatMode::Off => RepeatMode::All,
                    RepeatMode::All => RepeatMode::One,
                    RepeatMode::One => RepeatMode::Off,
                };
            }
        }

        ui.add_space(14.0);

        // 5. Seek Progress Row: `0:08 [========] 3:04` (commit seek only on drag release or click!)
        let dur = track.duration_seconds.max(1);
        let (prog_r, _) = ui.allocate_exact_size(Vec2::new(meta_w, 20.0), Sense::hover());
        let slider_w = (meta_w - 84.0).max(80.0);
        let sl_rect = Rect::from_center_size(prog_r.center(), Vec2::new(slider_w, 18.0));
        let mut sl_ui = ui.new_child(egui::UiBuilder::new().max_rect(sl_rect));
        let drag_id = Id::new("np_seek_drag");
        let (was_dragging, drag_val): (bool, f32) = ui
            .ctx()
            .data_mut(|d| d.get_temp(drag_id))
            .unwrap_or((false, clock_sec as f32));
        let mut pos_f = if was_dragging {
            drag_val.clamp(0.0, dur as f32)
        } else {
            (clock_sec as f32).clamp(0.0, dur as f32)
        };
        let (sl_resp, changed) = smooth_slider(
            &mut sl_ui,
            Id::new("np_seek_slider"),
            &mut pos_f,
            0.0,
            dur as f32,
            slider_w,
            Color32::WHITE,
            with_alpha(Color32::WHITE, 55),
        );
        if sl_resp.dragged() {
            ui.ctx().data_mut(|d| d.insert_temp(drag_id, (true, pos_f)));
        } else if sl_resp.drag_stopped() || (changed && sl_resp.clicked()) {
            ui.ctx().data_mut(|d| d.insert_temp(drag_id, (false, pos_f)));
            let seek_sec = pos_f.floor().max(0.0) as u64;
            snap_phase_locked_clock(
                ui.ctx(),
                &track.id,
                seek_sec as f64,
                state.playback.is_playing,
            );
            state.seek_to(seek_sec, backend);
        } else if was_dragging {
            ui.ctx().data_mut(|d| d.insert_temp(drag_id, (false, pos_f)));
        }

        ui.painter().text(
            Pos2::new(prog_r.left(), prog_r.center().y),
            Align2::LEFT_CENTER,
            format_duration(pos_f.floor().max(0.0) as u64),
            FontId::new(11.5, egui::FontFamily::Name("medium".into())),
            with_alpha(Color32::WHITE, 165),
        );
        ui.painter().text(
            Pos2::new(prog_r.right(), prog_r.center().y),
            Align2::RIGHT_CENTER,
            format_duration(track.duration_seconds),
            FontId::new(11.5, egui::FontFamily::Name("medium".into())),
            with_alpha(Color32::WHITE, 165),
        );

        ui.add_space(12.0);

        // 6. Pill-Framed Volume Bar (`.np-volume-wrap`), strictly centered under seek bar
        let (vol_row_r, _) = ui.allocate_exact_size(Vec2::new(meta_w, 34.0), Sense::hover());
        let vol_r = Rect::from_center_size(
            vol_row_r.center(),
            Vec2::new(172.0_f32.min(meta_w), 34.0),
        );
        ui.painter().rect_filled(
            vol_r,
            CornerRadius::same(17),
            Color32::from_rgba_unmultiplied(255, 255, 255, 14),
        );
        ui.painter().rect_stroke(
            vol_r,
            CornerRadius::same(17),
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(255, 255, 255, 20),
            ),
            egui::StrokeKind::Inside,
        );
        let mute_r = Rect::from_center_size(
            Pos2::new(vol_r.left() + 21.0, vol_r.center().y),
            Vec2::splat(26.0),
        );
        let mute_resp = ui.interact(mute_r, Id::new("np_mute_btn"), Sense::click());
        let is_muted = state.playback.is_muted || state.playback.volume <= 0.01;
        draw_icon(
            ui.painter(),
            mute_r.shrink(5.5),
            if is_muted {
                Icon::VolumeMute
            } else {
                Icon::Volume
            },
            with_alpha(Color32::WHITE, if mute_resp.hovered() { 255 } else { 180 }),
        );
        if mute_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            backend.toggle_mute();
        }

        let vsl_w = vol_r.width() - 52.0;
        let vsl_rect = Rect::from_center_size(
            Pos2::new(vol_r.left() + 38.0 + vsl_w * 0.5, vol_r.center().y),
            Vec2::new(vsl_w, 18.0),
        );
        let mut vsl_ui = ui.new_child(egui::UiBuilder::new().max_rect(vsl_rect));
        let mut v_val = if state.playback.is_muted {
            0.0
        } else {
            state.playback.volume
        };
        let (_, v_changed) = smooth_slider(
            &mut vsl_ui,
            Id::new("np_vol_slider"),
            &mut v_val,
            0.0,
            1.0,
            vsl_w,
            colors.accent,
            with_alpha(Color32::WHITE, 45),
        );
        if v_changed {
            state.set_volume_immediate(v_val, backend);
        }
    });
}

/// 28-bar Audio-Reactive Visualizer (`300x36px`), smoothed per bar in `ctx.data` with `1.0 - (-14.0 * dt).exp()`,
/// dome envelope `0.4 + 0.6 * (1.0 - ((i as f32 / 13.5) - 1.0).abs())`, settling to `4.5px` when paused.
fn paint_visualizer_28(
    ui: &mut egui::Ui,
    spec_r: Rect,
    accent: Color32,
    is_playing: bool,
    audio_level: f32,
) {
    let vis_id = Id::new("np_vis_28_bars");
    let mut bars: [f32; 28] = ui
        .ctx()
        .data_mut(|d| d.get_temp(vis_id))
        .unwrap_or([4.5_f32; 28]);

    let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.001, 0.05);
    let lerp_k = 1.0 - (-14.0 * dt).exp();
    let t_sec = ui.ctx().input(|i| i.time);
    let amp = if is_playing {
        (audio_level * 4.2).clamp(0.25, 1.8)
    } else {
        0.0
    };

    let gap = 4.0_f32;
    let bar_w = ((spec_r.width() - gap * 27.0) / 28.0).max(3.0);
    let total_w = bar_w * 28.0 + gap * 27.0;
    let start_x = spec_r.center().x - total_w * 0.5;
    let max_h = spec_r.height();
    let mut settled = !is_playing;

    for (i, bar_val) in bars.iter_mut().enumerate() {
        let dome = 0.4 + 0.6 * (1.0 - ((i as f32 / 13.5) - 1.0).abs());
        let target_h = if is_playing {
            let w_sin = ((t_sec * 8.0 + i as f64 * 0.7).sin() * 0.5 + 0.5) as f32;
            let w_cos = ((t_sec * 5.0 - i as f64 * 0.45).cos() * 0.5 + 0.5) as f32;
            4.5 + (max_h - 5.5) * w_sin * w_cos * dome * amp
        } else {
            4.5
        };

        *bar_val += (target_h - *bar_val) * lerp_k;
        if !is_playing && (*bar_val - 4.5).abs() > 0.05 {
            settled = false;
        }

        let bar_h = bar_val.clamp(4.0, max_h);
        let x = start_x + i as f32 * (bar_w + gap);
        let br = Rect::from_min_size(
            Pos2::new(x, spec_r.bottom() - bar_h),
            Vec2::new(bar_w, bar_h),
        );
        ui.painter().rect_filled(
            br,
            CornerRadius::same(99),
            with_alpha(accent, if is_playing { 230 } else { 82 }),
        );
    }

    ui.ctx().data_mut(|d| d.insert_temp(vis_id, bars));
    if !settled {
        ui.ctx().request_repaint();
    }
}

#[allow(clippy::too_many_arguments)]
fn render_lyrics_column(
    ui: &mut egui::Ui,
    state: &mut AppState,
    backend: &Backend,
    track: &TrackItem,
    right_w: f32,
    body_h: f32,
    clock_sec: f64,
    is_compact: bool,
) {
    ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
        if state.lyrics_loading {
            ui.add_space(body_h * 0.36);
            ui.vertical_centered(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                draw_icon(
                    ui.painter(),
                    ic_r,
                    Icon::Lyrics,
                    with_alpha(Color32::WHITE, 140),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("Ищем текст песни...")
                        .size(15.5)
                        .color(with_alpha(Color32::WHITE, 155)),
                );
            });
            return;
        }

        if state.lyrics.is_instrumental {
            ui.add_space(body_h * 0.36);
            ui.vertical_centered(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                draw_icon(
                    ui.painter(),
                    ic_r,
                    Icon::Lyrics,
                    with_alpha(Color32::WHITE, 110),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("Инструментальная композиция без слов")
                        .size(16.0)
                        .color(with_alpha(Color32::WHITE, 160)),
                );
            });
            return;
        }

        if state.lyrics.is_synced && !state.lyrics.lines.is_empty() {
            if state.lyrics.is_estimated {
                ui.label(
                    egui::RichText::new("Примерная синхронизация по ритму")
                        .size(12.0)
                        .color(with_alpha(Color32::WHITE, 130)),
                );
                ui.add_space(8.0);
            }

            let clock_ms = (clock_sec.max(0.0) * 1000.0).round() as u64;
            let active_idx = state.lyrics.active_line_index(clock_ms);

            // Critically-Damped Spring Karaoke Drum (`DRUM_CENTER_RATIO = 0.34`, `omega = 7.6`)
            let spring_id = Id::new("np_lyrics_spring_state");
            let geom_id = Id::new("np_lyrics_drum_geom");

            let (mut cur_y, mut vel_y, mut lock_until, mut last_tid): (f32, f32, f64, String) =
                ui.ctx()
                    .data_mut(|d| d.get_temp(spring_id))
                    .unwrap_or((0.0, 0.0, 0.0, String::new()));

            let now_sec = ui.ctx().input(|i| i.time);
            if last_tid != track.id {
                cur_y = 0.0;
                vel_y = 0.0;
                lock_until = 0.0;
                last_tid = track.id.clone();
                ui.ctx()
                    .data_mut(|d| d.insert_temp(geom_id, (None::<f32>, 0.0_f32, body_h)));
            }

            let drum_rect = ui.available_rect_before_wrap();
            let wheel_delta = ui
                .ctx()
                .input(|i| i.smooth_scroll_delta.y.abs().max(i.raw_scroll_delta.y.abs()));
            if wheel_delta > 0.5 && ui.rect_contains_pointer(drum_rect) {
                lock_until = now_sec + MANUAL_SCROLL_LOCK_SEC;
                vel_y = 0.0;
            }

            let (prev_active_y, prev_max_scroll, prev_vh): (Option<f32>, f32, f32) = ui
                .ctx()
                .data_mut(|d| d.get_temp(geom_id))
                .unwrap_or((None, 0.0, body_h));

            if now_sec >= lock_until {
                let viewport_h = prev_vh.max(120.0);
                let target_opt = if active_idx.is_none() {
                    Some(0.0_f32)
                } else {
                    prev_active_y.map(|ay| {
                        (ay - viewport_h * DRUM_CENTER_RATIO).clamp(0.0, prev_max_scroll.max(0.0))
                    })
                };

                if let Some(desired) = target_opt {
                    // Instant snap on first frame after track change / open (cur_y == 0 && vel_y == 0)
                    if cur_y == 0.0 && vel_y == 0.0 && desired > 4.0 {
                        cur_y = desired;
                        vel_y = 0.0;
                    } else {
                        // Exact analytical critically-damped spring (100% frame-rate independent)
                        let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.001, 0.04);
                        let x0 = cur_y - desired;
                        if x0.abs() < 0.5 && vel_y.abs() < 1.0 {
                            cur_y = desired;
                            vel_y = 0.0;
                        } else {
                            let e = (-SPRING_OMEGA * dt).exp();
                            let c = vel_y + SPRING_OMEGA * x0;
                            cur_y = (desired + (x0 + c * dt) * e).max(0.0);
                            vel_y = (vel_y - c * SPRING_OMEGA * dt) * e;
                            ui.ctx().request_repaint();
                        }
                    }
                }
            }

            let mut scroll_area = ScrollKind::Lyrics.area("np_lyrics_scroll");
            if now_sec >= lock_until {
                scroll_area = scroll_area.vertical_scroll_offset(cur_y.max(0.0));
            }

            let active_font_sz = if is_compact { 23.0 } else { 26.5 };
            let inactive_font_sz = if is_compact { 20.0 } else { 22.5 };
            let wrap_w = (right_w - 18.0).max(120.0);

            let mut measured_active_y: Option<f32> = None;
            let mut clicked_seek_sec: Option<f64> = None;

            let out = scroll_area.show(ui, |ui| {
                ui.set_min_width((right_w - 8.0).max(120.0));
                let content_top = ui.cursor().top();
                ui.add_space((body_h * 0.24).max(36.0));

                let lines_len = state.lyrics.lines.len();
                for (i, line) in state.lyrics.lines.iter().enumerate() {
                    let is_active = active_idx == Some(i);
                    let is_past = active_idx.map(|a| i < a).unwrap_or(false);

                    let resp = if is_active {
                        let job = build_active_karaoke_job(line, clock_sec, active_font_sz, wrap_w);
                        ui.add(egui::Label::new(job).sense(Sense::click()))
                    } else {
                        let display_text = if line.text.is_empty() {
                            "• • •"
                        } else {
                            &line.text
                        };
                        let base_alpha = if is_past { 92 } else { 138 };
                        let mut job = egui::text::LayoutJob::default();
                        job.wrap.max_width = wrap_w;
                        job.append(
                            display_text,
                            0.0,
                            egui::TextFormat {
                                font_id: FontId::new(
                                    inactive_font_sz,
                                    egui::FontFamily::Name("bold".into()),
                                ),
                                color: with_alpha(Color32::WHITE, base_alpha),
                                ..Default::default()
                            },
                        );
                        ui.add(egui::Label::new(job).sense(Sense::click()))
                    };

                    if is_active {
                        measured_active_y = Some(resp.rect.center().y - content_top);
                    }
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        clicked_seek_sec = Some(line.time_sec.max(0.0));
                    }

                    ui.add_space(if i + 1 < lines_len {
                        16.0
                    } else {
                        (body_h * 0.62).max(160.0)
                    });
                }
            });

            let viewport_h = out.inner_rect.height().max(120.0);
            let max_scroll = (out.content_size.y - viewport_h).max(0.0);

            if let Some(target_sec) = clicked_seek_sec {
                let seek_u64 = target_sec.floor() as u64;
                lock_until = 0.0;
                vel_y = 0.0;
                snap_phase_locked_clock(
                    ui.ctx(),
                    &track.id,
                    seek_u64 as f64,
                    state.playback.is_playing,
                );
                backend.seek(seek_u64);
                ui.ctx().request_repaint();
            } else if now_sec < lock_until {
                cur_y = out.state.offset.y;
                vel_y = 0.0;
            } else {
                cur_y = cur_y.clamp(0.0, max_scroll);
            }

            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    geom_id,
                    (
                        measured_active_y.or(prev_active_y),
                        max_scroll,
                        viewport_h,
                    ),
                );
                d.insert_temp(spring_id, (cur_y, vel_y, lock_until, last_tid));
            });
            return;
        }

        if !state.lyrics.plain_lines.is_empty() {
            ui.label(
                egui::RichText::new("Текст без синхронизации — можно свободно прокручивать")
                    .size(12.0)
                    .color(with_alpha(Color32::WHITE, 120)),
            );
            ui.add_space(10.0);
            ScrollKind::Lyrics
                .area("np_plain_lyrics_scroll")
                .show(ui, |ui| {
                    for line in &state.lyrics.plain_lines {
                        ui.label(
                            egui::RichText::new(line)
                                .font(FontId::new(21.0, egui::FontFamily::Name("bold".into())))
                                .color(with_alpha(Color32::WHITE, 215)),
                        );
                        ui.add_space(10.0);
                    }
                });
            return;
        }

        ui.add_space(body_h * 0.36);
        ui.vertical_centered(|ui| {
            let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
            draw_icon(
                ui.painter(),
                ic_r,
                Icon::Lyrics,
                with_alpha(Color32::WHITE, 110),
            );
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("Текст для этого трека пока недоступен")
                    .size(16.0)
                    .color(with_alpha(Color32::WHITE, 145)),
            );
        });
    });
}

/// Builds a word-by-word `LayoutJob` for the active `LyricLine` where each token lights up from
/// `alpha 140` (unsung) to `alpha 255` (`Color32::WHITE`, sung) with a soft 2-character feather.
fn build_active_karaoke_job(
    line: &crate::state::lyrics::LyricLine,
    clock_sec: f64,
    font_size: f32,
    wrap_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let font_id = FontId::new(font_size, egui::FontFamily::Name("bold".into()));

    if line.tokens.is_empty() {
        let fallback = if line.text.is_empty() {
            "• • •"
        } else {
            &line.text
        };
        job.append(
            fallback,
            0.0,
            egui::TextFormat {
                font_id,
                color: Color32::WHITE,
                ..Default::default()
            },
        );
        return job;
    }

    let feather = 2.0_f32;
    for tok in &line.tokens {
        let dur = (tok.end_sec - tok.start_sec).max(0.06);
        let raw_fill = ((clock_sec - tok.start_sec) / dur).clamp(0.0, 1.0);
        let fill = raw_fill * raw_fill * (3.0 - 2.0 * raw_fill);

        let n_chars = tok.text.chars().count().max(1) as f32;
        let head = -feather + (fill as f32) * (n_chars + 2.0 * feather);

        let mut run_text = String::with_capacity(tok.text.len());
        let mut run_alpha: Option<u8> = None;

        for (ci, ch) in tok.text.chars().enumerate() {
            let pos = ci as f32 + 0.5;
            let t = ((head - pos + feather) / (2.0 * feather)).clamp(0.0, 1.0);
            // Quantize alpha to multiples of 8 (15 smooth levels) to slash LayoutSection count
            let raw_alpha = (140.0 + 115.0 * t).round() as u8;
            let alpha = if raw_alpha >= 250 {
                255
            } else if raw_alpha <= 144 {
                140
            } else {
                (raw_alpha & !7).max(140)
            };

            if run_alpha == Some(alpha) {
                run_text.push(ch);
            } else {
                if let Some(prev_a) = run_alpha {
                    job.append(
                        &run_text,
                        0.0,
                        egui::TextFormat {
                            font_id: font_id.clone(),
                            color: with_alpha(Color32::WHITE, prev_a),
                            ..Default::default()
                        },
                    );
                    run_text.clear();
                }
                run_alpha = Some(alpha);
                run_text.push(ch);
            }
        }

        if let Some(last_a) = run_alpha {
            job.append(
                &run_text,
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: with_alpha(Color32::WHITE, last_a),
                    ..Default::default()
                },
            );
        }

        if !tok.space_after.is_empty() {
            let sp_alpha = if fill >= 0.99 { 255 } else { 140 };
            job.append(
                &tok.space_after,
                0.0,
                egui::TextFormat {
                    font_id: font_id.clone(),
                    color: with_alpha(Color32::WHITE, sp_alpha),
                    ..Default::default()
                },
            );
        }
    }

    job
}

fn render_compact_lyrics_minibar(
    ui: &mut egui::Ui,
    rect: Rect,
    state: &mut AppState,
    backend: &Backend,
    track: &TrackItem,
    clock_sec: f64,
) {
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(16),
        Color32::from_rgba_unmultiplied(255, 255, 255, 16),
    );
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 24),
        ),
        egui::StrokeKind::Inside,
    );

    let clock_ms = (clock_sec.max(0.0) * 1000.0).round() as u64;
    let active_line = state
        .lyrics
        .active_line_index(clock_ms)
        .and_then(|idx| state.lyrics.lines.get(idx))
        .filter(|l| !l.text.is_empty());

    let primary_text = active_line
        .map(|l| l.text.as_str())
        .unwrap_or(track.title.as_str());
    let secondary_text = if active_line.is_some() {
        format!("{} • {}", track.title, track.artist)
    } else {
        track.artist.clone()
    };

    let text_max_w = (rect.width() - 146.0).max(60.0);
    let text_clip = Rect::from_min_size(
        Pos2::new(rect.left() + 14.0, rect.top() + 6.0),
        Vec2::new(text_max_w, rect.height() - 12.0),
    );
    let p_clipped = ui.painter().with_clip_rect(text_clip);
    p_clipped.text(
        Pos2::new(rect.left() + 14.0, rect.top() + 18.0),
        Align2::LEFT_CENTER,
        primary_text,
        FontId::new(13.5, egui::FontFamily::Name("semibold".into())),
        Color32::WHITE,
    );
    p_clipped.text(
        Pos2::new(rect.left() + 14.0, rect.top() + 37.0),
        Align2::LEFT_CENTER,
        secondary_text,
        FontId::new(11.5, egui::FontFamily::Name("medium".into())),
        with_alpha(Color32::WHITE, 165),
    );

    let ctl_rect = Rect::from_min_size(
        Pos2::new(rect.right() - 122.0, rect.center().y - 18.0),
        Vec2::new(112.0, 36.0),
    );
    let mut ctl_ui = ui.new_child(egui::UiBuilder::new().max_rect(ctl_rect));
    ctl_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if icon_button(
            ui,
            Icon::Prev,
            32.0,
            Color32::WHITE,
            with_alpha(Color32::WHITE, 20),
            "Предыдущий",
        )
        .clicked()
        {
            state.play_prev(backend);
        }

        let (pr, presp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
        ui.painter().circle_filled(pr.center(), 18.0, Color32::WHITE);
        let ic_r = pr.shrink(10.0);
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
            Color32::from_rgb(14, 14, 18),
        );
        if presp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            state.toggle_play_pause(backend);
        }

        if icon_button(
            ui,
            Icon::Next,
            32.0,
            Color32::WHITE,
            with_alpha(Color32::WHITE, 20),
            "Следующий",
        )
        .clicked()
        {
            state.play_next(false, backend);
        }
    });
}
