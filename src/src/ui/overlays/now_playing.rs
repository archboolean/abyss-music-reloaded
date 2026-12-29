use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab, RepeatMode};
use crate::ui::design_system::{MotionSpec, ScrollKind};
use crate::ui::icons::{draw_icon, draw_track_source_badge, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_ambient_glow_shader, SharedShaders};
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::widgets::{draw_cover_art, format_duration, icon_button, smooth_slider};

/// Exact 1:1 Fullscreen Now Playing & Karaoke Lyrics Overlay (`step_31_shot_1.png`)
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
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }
    let Some(track) = state.current_track.clone() else {
        state.now_playing_open = false;
        return;
    };

    let screen = ctx.screen_rect();
    // Start strictly BELOW the 34px titlebar so window Close (×), Maximize, Minimize ALWAYS stay clickable!
    let top_bar_h = 34.0;
    let overlay_rect = Rect::from_min_max(
        Pos2::new(screen.left(), screen.top() + top_bar_h),
        screen.max,
    );
    let slide_y = (1.0 - anim) * 28.0;
    let rect = overlay_rect.translate(Vec2::new(0.0, slide_y));

    let dom = track
        .cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    egui::Area::new(Id::new("now_playing_overlay"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (full_r, _) = ui.allocate_exact_size(overlay_rect.size(), Sense::click());
            let time = ui.ctx().input(|i| i.time) as f32;

            // GPU ambient_glow.fsh shader backdrop matching `now_playing_overlay.tsx`
            paint_ambient_glow_shader(
                ui.painter(),
                full_r,
                shaders,
                time,
                0.0,
                with_alpha(Color32::from_rgb(10, 10, 14), (246.0 * anim) as u8),
                dom,
                colors.accent2,
                Color32::TRANSPARENT,
                0.38,
            );

            let inner = full_r.shrink2(Vec2::new(38.0, 42.0));
            let mut root = ui.new_child(egui::UiBuilder::new().max_rect(inner));

            // ── Top bar: ChevronDown on left, centered "Сейчас играет", Sliders EQ on right ──
            let (top_r, _) =
                root.allocate_exact_size(Vec2::new(root.available_width(), 34.0), Sense::hover());
            let close_r = Rect::from_min_size(top_r.min, Vec2::splat(34.0));
            let close_resp = root.interact(close_r, Id::new("np_close_chev"), Sense::click());
            draw_icon(
                root.painter(),
                close_r.shrink(7.0),
                Icon::ChevronDown,
                with_alpha(Color32::WHITE, if close_resp.hovered() { 255 } else { 185 }),
            );
            if close_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Свернуть (Esc / F)")
                .clicked()
            {
                state.now_playing_open = false;
            }

            root.painter().text(
                top_r.center(),
                Align2::CENTER_CENTER,
                "Сейчас играет",
                FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
                with_alpha(Color32::WHITE, 220),
            );

            let eq_r = Rect::from_min_size(
                Pos2::new(top_r.right() - 34.0, top_r.top()),
                Vec2::splat(34.0),
            );
            let eq_resp = root.interact(eq_r, Id::new("np_eq_btn"), Sense::click());
            draw_icon(
                root.painter(),
                eq_r.shrink(7.5),
                Icon::Sliders,
                with_alpha(Color32::WHITE, if eq_resp.hovered() { 255 } else { 185 }),
            );
            if eq_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Эквалайзер")
                .clicked()
            {
                state.toggle_overlay(ActiveOverlay::Equalizer);
            }

            root.add_space(28.0);

            let body_h = (root.available_height() - 12.0).max(260.0);
            let show_lyrics = state.now_playing_show_lyrics && inner.width() > 740.0;
            let left_w = if show_lyrics {
                410.0_f32.min(inner.width() * 0.42)
            } else {
                inner.width()
            };

            root.horizontal(|ui| {
                // ── LEFT COLUMN (`step_31_shot_1.png`) ──────────────────────────
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, body_h),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        let cov_sz = (left_w - 60.0).min(body_h - 245.0).clamp(190.0, 286.0);
                        ui.add_space(((body_h - cov_sz - 240.0) * 0.35).max(0.0));

                        // 1. Square Rounded Cover Art
                        let (cov_r, _) =
                            ui.allocate_exact_size(Vec2::splat(cov_sz), Sense::hover());
                        draw_cover_art(
                            ui,
                            cov_r,
                            18,
                            track.cover_url.as_deref(),
                            None,
                            &track.title,
                            images,
                            false,
                            false,
                            0.0,
                            colors,
                        );

                        ui.add_space(18.0);

                        // 2. Dotted Purple Audio-Reactive Line (`.np-visualizer`)
                        let (spec_r, _) =
                            ui.allocate_exact_size(Vec2::new(cov_sz, 18.0), Sense::hover());
                        let level = if state.playback.is_playing {
                            state.playback.audio_level.clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        let t_now = ui.ctx().input(|i| i.time);
                        let dots = 28;
                        let step = spec_r.width() / dots as f32;
                        for i in 0..dots {
                            let phase = ((t_now * (4.4 + (i % 5) as f64 * 0.9) + i as f64 * 0.55)
                                .sin()
                                * 0.5
                                + 0.5) as f32;
                            let h = if state.playback.is_playing && level > 0.01 {
                                (4.0 + 13.0 * level * (0.35 + 0.65 * phase)).min(17.0)
                            } else {
                                4.0
                            };
                            let cx = spec_r.left() + step * (i as f32 + 0.5);
                            let br = Rect::from_center_size(
                                Pos2::new(cx, spec_r.center().y),
                                Vec2::new(3.5, h),
                            );
                            ui.painter().rect_filled(
                                br,
                                CornerRadius::same(2),
                                with_alpha(colors.accent, if state.playback.is_playing { 215 } else { 145 }),
                            );
                        }

                        ui.add_space(10.0);

                        // 3. Meta Row: Left Title + Explicit + SourceBadge + Artist | Right ThumbsDown + Heart
                        let (meta_r, _) =
                            ui.allocate_exact_size(Vec2::new(cov_sz, 48.0), Sense::hover());
                        let max_title_w = (cov_sz - 76.0).max(90.0);
                        let is_exp = track.is_explicit;
                        let title_g = ui.painter().layout_no_wrap(
                            track.title.clone(),
                            FontId::new(20.0, egui::FontFamily::Name("bold".into())),
                            Color32::WHITE,
                        );
                        let tw = title_g.size().x.min(max_title_w - if is_exp { 20.0 } else { 0.0 });
                        let t_clip = Rect::from_min_size(
                            Pos2::new(meta_r.left(), meta_r.top()),
                            Vec2::new(tw, 26.0),
                        );
                        ui.painter()
                            .with_clip_rect(t_clip)
                            .galley(Pos2::new(meta_r.left(), meta_r.top() + 2.0), title_g, Color32::WHITE);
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
                            &track,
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
                                    id: None,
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
                        let heart_resp =
                            ui.interact(heart_r, Id::new("np_fav_btn"), Sense::click());
                        draw_icon(
                            ui.painter(),
                            heart_r.shrink(5.0),
                            if is_fav { Icon::HeartFilled } else { Icon::Heart },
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
                            state.toggle_favorite(&track, backend);
                        }

                        let dis_r = Rect::from_center_size(
                            Pos2::new(meta_r.right() - 46.0, meta_r.center().y),
                            Vec2::splat(30.0),
                        );
                        let dis_resp =
                            ui.interact(dis_r, Id::new("np_dislike_btn"), Sense::click());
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
                        let (ctl_r, _) =
                            ui.allocate_exact_size(Vec2::new(cov_sz, 54.0), Sense::hover());
                        let mut ctl_ui = ui.new_child(egui::UiBuilder::new().max_rect(ctl_r));
                        ctl_ui.horizontal(|ui| {
                            let row_w = 34.0 * 4.0 + 54.0 + 14.0 * 4.0;
                            ui.add_space(((cov_sz - row_w) * 0.5).max(0.0));
                            ui.spacing_mut().item_spacing.x = 14.0;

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

                            let (pr, presp) =
                                ui.allocate_exact_size(Vec2::splat(54.0), Sense::click());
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
                        });

                        ui.add_space(14.0);

                        // 5. Seek Progress Row: `0:08 [========] 3:04`
                        let dur = track.duration_seconds.max(1);
                        let (prog_r, _) =
                            ui.allocate_exact_size(Vec2::new(cov_sz, 20.0), Sense::hover());
                        ui.painter().text(
                            Pos2::new(prog_r.left(), prog_r.center().y),
                            Align2::LEFT_CENTER,
                            format_duration(state.playback.position_sec),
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
                        let slider_w = (cov_sz - 84.0).max(80.0);
                        let sl_rect = Rect::from_center_size(prog_r.center(), Vec2::new(slider_w, 18.0));
                        let mut sl_ui = ui.new_child(egui::UiBuilder::new().max_rect(sl_rect));
                        let mut pos_f =
                            (state.playback.position_ms as f32 / 1000.0).min(dur as f32);
                        let (_, changed) = smooth_slider(
                            &mut sl_ui,
                            Id::new("np_seek_slider"),
                            &mut pos_f,
                            0.0,
                            dur as f32,
                            slider_w,
                            Color32::WHITE,
                            with_alpha(Color32::WHITE, 55),
                        );
                        if changed {
                            backend.seek(pos_f as u64);
                        }

                        ui.add_space(12.0);

                        // 6. Pill-Framed Volume Bar (`.np-volume-wrap`, `step_31_shot_1.png`)
                        let (vol_r, _) =
                            ui.allocate_exact_size(Vec2::new(172.0, 34.0), Sense::hover());
                        ui.painter().rect_filled(
                            vol_r,
                            CornerRadius::same(17),
                            Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                        );
                        ui.painter().rect_stroke(
                            vol_r,
                            CornerRadius::same(17),
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 20)),
                            egui::StrokeKind::Inside,
                        );
                        let mute_r = Rect::from_center_size(
                            Pos2::new(vol_r.left() + 21.0, vol_r.center().y),
                            Vec2::splat(26.0),
                        );
                        let mute_resp =
                            ui.interact(mute_r, Id::new("np_mute_btn"), Sense::click());
                        let is_muted = state.playback.is_muted || state.playback.volume <= 0.01;
                        draw_icon(
                            ui.painter(),
                            mute_r.shrink(5.5),
                            if is_muted { Icon::VolumeMute } else { Icon::Volume },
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
                            state.playback.is_muted = false;
                            state.playback.volume = v_val;
                            backend.set_volume(v_val);
                        }
                    },
                );

                // ── RIGHT COLUMN: Synced Karaoke LRC Drum (`step_31_shot_1.png`) ──
                if show_lyrics {
                    ui.add_space(36.0);
                    let right_w = ui.available_width();
                    ui.allocate_ui_with_layout(
                        Vec2::new(right_w, body_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            if state.lyrics_loading {
                                ui.add_space(body_h * 0.36);
                                ui.vertical_centered(|ui| {
                                    let (ic_r, _) =
                                        ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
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
                            } else if state.lyrics.is_instrumental {
                                ui.add_space(body_h * 0.36);
                                ui.vertical_centered(|ui| {
                                    let (ic_r, _) =
                                        ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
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
                            } else if state.lyrics.is_synced {
                                let active_idx =
                                    state.lyrics.active_line_index(state.playback.position_ms);

                                // Smooth damped scroll drum with 4s manual-scroll lock
                                let scroll_state_id = Id::new("np_lyrics_drum_state");
                                let (mut cur_y, mut lock_until, mut last_tid): (f32, f64, String) =
                                    ui.ctx()
                                        .data_mut(|d| d.get_temp(scroll_state_id))
                                        .unwrap_or((0.0, 0.0, String::new()));

                                let now_sec = ui.ctx().input(|i| i.time);
                                if last_tid != track.id {
                                    cur_y = 0.0;
                                    lock_until = 0.0;
                                    last_tid = track.id.clone();
                                }

                                let wheel_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
                                if wheel_y.abs() > 0.5 && ui.rect_contains_pointer(ui.max_rect()) {
                                    lock_until = now_sec + 4.0;
                                }

                                let target_y_id = Id::new("np_lyrics_active_y");
                                let active_y: Option<f32> =
                                    ui.ctx().data_mut(|d| d.get_temp(target_y_id));

                                if now_sec >= lock_until {
                                    if let Some(ay) = active_y {
                                        let desired = (ay - body_h * 0.34).max(0.0);
                                        let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.001, 0.05);
                                        let k = 1.0 - (-dt * 8.5).exp();
                                        cur_y += (desired - cur_y) * k;
                                    }
                                }

                                let mut scroll_area = ScrollKind::Lyrics.area("np_lyrics_scroll");
                                if now_sec >= lock_until {
                                    scroll_area = scroll_area.vertical_scroll_offset(cur_y);
                                }

                                let mut measured_active_y: Option<f32> = None;
                                let out = scroll_area.show(ui, |ui| {
                                    let content_top = ui.cursor().top();
                                    ui.add_space(body_h * 0.28);
                                    let lines_len = state.lyrics.lines.len();
                                    for (i, line) in state.lyrics.lines.iter().enumerate() {
                                        let is_active = active_idx == Some(i);
                                        let is_past = active_idx.map(|a| i < a).unwrap_or(false);
                                        let text = if line.text.is_empty() {
                                            "• • •"
                                        } else {
                                            &line.text
                                        };

                                        // Compute karaoke fill progress within the active line
                                        let col = if is_active {
                                            let next_ms = state
                                                .lyrics
                                                .lines
                                                .get(i + 1)
                                                .map(|l| l.time_ms)
                                                .unwrap_or(line.time_ms + 4000)
                                                .max(line.time_ms + 400);
                                            let frac = ((state.playback.position_ms
                                                .saturating_sub(line.time_ms)) as f32
                                                / (next_ms - line.time_ms) as f32)
                                                .clamp(0.0, 1.0);
                                            let a = (225.0 + 30.0 * frac) as u8;
                                            with_alpha(Color32::WHITE, a)
                                        } else if is_past {
                                            with_alpha(Color32::WHITE, 82)
                                        } else {
                                            with_alpha(Color32::WHITE, 128)
                                        };

                                        let font_sz = if is_active { 25.5 } else { 22.0 };
                                        let resp = ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(text)
                                                    .font(FontId::new(
                                                        font_sz,
                                                        egui::FontFamily::Name("bold".into()),
                                                    ))
                                                    .color(col),
                                            )
                                            .wrap()
                                            .sense(Sense::click()),
                                        );
                                        if is_active {
                                            measured_active_y =
                                                Some(resp.rect.center().y - content_top);
                                        }
                                        if resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            lock_until = 0.0;
                                            backend.seek(line.time_ms / 1000);
                                        }
                                        ui.add_space(if i + 1 < lines_len { 16.0 } else { 120.0 });
                                    }
                                });
                                if now_sec < lock_until {
                                    cur_y = out.state.offset.y;
                                }
                                if let Some(ay) = measured_active_y {
                                    ui.ctx().data_mut(|d| d.insert_temp(target_y_id, ay));
                                }
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(scroll_state_id, (cur_y, lock_until, last_tid));
                                });
                            } else if !state.lyrics.plain_lines.is_empty() {
                                ui.label(
                                    egui::RichText::new(
                                        "Текст без синхронизации — можно свободно прокручивать",
                                    )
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
                                                    .font(FontId::new(
                                                        21.0,
                                                        egui::FontFamily::Name("bold".into()),
                                                    ))
                                                    .color(with_alpha(Color32::WHITE, 215)),
                                            );
                                            ui.add_space(10.0);
                                        }
                                    });
                            } else {
                                ui.add_space(body_h * 0.36);
                                ui.vertical_centered(|ui| {
                                    let (ic_r, _) =
                                        ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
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
                            }
                        },
                    );
                }
            });
        });
}
