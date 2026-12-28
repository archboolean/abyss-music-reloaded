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
    let slide_y = (1.0 - anim) * 32.0;
    let rect = screen.translate(Vec2::new(0.0, slide_y));

    let dom = track
        .cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    egui::Area::new(Id::new("now_playing_overlay"))
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            let (full_r, _) = ui.allocate_exact_size(screen.size(), Sense::click());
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

            root.add_space(24.0);

            let body_h = (root.available_height() - 12.0).max(260.0);
            let show_lyrics = state.now_playing_show_lyrics && inner.width() > 740.0;
            // Центрируем 2-колоночный блок как в старой версии (max-width 1120px по центру экрана)
            let content_w = if show_lyrics {
                inner.width().min(1120.0)
            } else {
                inner.width()
            };
            let side_pad = ((inner.width() - content_w) * 0.5).max(0.0);
            let left_w = if show_lyrics {
                380.0_f32.min(content_w * 0.38)
            } else {
                content_w
            };

            root.horizontal(|ui| {
                if side_pad > 1.0 {
                    ui.add_space(side_pad);
                }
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

                // ── RIGHT COLUMN: Synced Karaoke LRC Drum (word-by-word highlight like old version!) ──
                if show_lyrics {
                    ui.add_space(52.0);
                    let right_w = (content_w - left_w - 52.0).max(280.0);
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
                                let pos_ms = state.playback.position_ms;
                                let active_idx = state.lyrics.active_line_index(pos_ms);
                                let lines_len = state.lyrics.lines.len();

                                let smooth_y_id = Id::new("np_lyrics_smooth_y");
                                let track_mem_id = Id::new("np_lyrics_track_id");
                                let manual_until_id = Id::new("np_lyrics_manual_until");
                                let now_t = ui.ctx().input(|i| i.time);
                                let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.001, 0.05);

                                let prev_tid: Option<String> =
                                    ui.ctx().data(|d| d.get_temp(track_mem_id));
                                let track_changed = prev_tid.as_deref() != Some(track.id.as_str());
                                if track_changed {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(track_mem_id, track.id.clone());
                                        d.insert_temp(smooth_y_id, 0.0_f32);
                                        d.insert_temp(manual_until_id, 0.0_f64);
                                    });
                                }

                                let manual_until: f64 = ui
                                    .ctx()
                                    .data(|d| d.get_temp(manual_until_id))
                                    .unwrap_or(0.0);
                                let is_manual_paused = now_t < manual_until;

                                let cur_smooth_y: f32 = ui
                                    .ctx()
                                    .data(|d| d.get_temp(smooth_y_id))
                                    .unwrap_or(0.0);

                                let mut scroll_area = ScrollKind::Lyrics.area("np_lyrics_scroll");
                                if !is_manual_paused {
                                    scroll_area = scroll_area.vertical_scroll_offset(cur_smooth_y);
                                }

                                let mut active_rel_y: Option<f32> = None;
                                let out = scroll_area.show(ui, |ui| {
                                    ui.set_max_width(right_w);
                                    let content_top = ui.cursor().top();
                                    ui.add_space((body_h * 0.28).clamp(70.0, 200.0));
                                    for (i, line) in state.lyrics.lines.iter().enumerate() {
                                        let is_active = active_idx == Some(i);
                                        let is_past = active_idx.map(|a| i < a).unwrap_or(false);
                                        let text = if line.text.is_empty() {
                                            "• • •"
                                        } else {
                                            &line.text
                                        };

                                        let resp = if is_active {
                                            // Плавная посимвольная караоке-заливка (яркий белый -> приглушённый серый как на скрине!)
                                            let next_ms = if i + 1 < lines_len {
                                                state.lyrics.lines[i + 1].time_ms
                                            } else {
                                                line.time_ms.saturating_add(4000)
                                            };
                                            let span = next_ms.saturating_sub(line.time_ms).max(400) as f32;
                                            let elapsed = pos_ms.saturating_sub(line.time_ms) as f32;
                                            let line_prog = (elapsed / span).clamp(0.0, 1.0);

                                            let font_id = FontId::new(
                                                26.0,
                                                egui::FontFamily::Name("bold".into()),
                                            );
                                            let chars: Vec<char> = text.chars().collect();
                                            let total_chars = chars.len().max(1) as f32;
                                            let head = line_prog * total_chars;
                                            let feather = 3.0_f32;
                                            let mut job = egui::text::LayoutJob::default();
                                            job.wrap.max_width = right_w - 16.0;
                                            for (ci, ch) in chars.iter().enumerate() {
                                                let pos = ci as f32 + 0.5;
                                                let t = ((head - pos + feather) / (feather * 2.0))
                                                    .clamp(0.0, 1.0);
                                                let alpha = (145.0 + 110.0 * t) as u8;
                                                let mut buf = [0u8; 4];
                                                let s = ch.encode_utf8(&mut buf);
                                                job.append(
                                                    s,
                                                    0.0,
                                                    egui::TextFormat {
                                                        font_id: font_id.clone(),
                                                        color: with_alpha(Color32::WHITE, alpha),
                                                        ..Default::default()
                                                    },
                                                );
                                            }
                                            ui.add(egui::Label::new(job).sense(Sense::click()))
                                        } else {
                                            let dist = active_idx
                                                .map(|a| (i as isize - a as isize).unsigned_abs())
                                                .unwrap_or(1);
                                            let alpha = if is_past {
                                                (125u8).saturating_sub((dist.min(5) as u8) * 10)
                                            } else {
                                                (145u8).saturating_sub((dist.min(6) as u8) * 10)
                                            }
                                            .max(65);
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(text)
                                                        .font(FontId::new(
                                                            23.0,
                                                            egui::FontFamily::Name("bold".into()),
                                                        ))
                                                        .color(with_alpha(Color32::WHITE, alpha)),
                                                )
                                                .wrap()
                                                .sense(Sense::click()),
                                            )
                                        };
                                        if is_active {
                                            active_rel_y = Some(resp.rect.center().y - content_top);
                                        }
                                        if resp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .clicked()
                                        {
                                            backend.seek(line.time_ms / 1000);
                                            ui.ctx().data_mut(|d| {
                                                d.insert_temp(manual_until_id, 0.0_f64);
                                            });
                                        }
                                        ui.add_space(18.0);
                                    }
                                    ui.add_space((body_h * 0.42).clamp(140.0, 300.0));
                                });

                                // Если юзер вручную крутит колёсико над текстом — даём ему 2.5 сек полистать, потом снова плавно ведём
                                let wheel_y = ui.ctx().input(|i| i.smooth_scroll_delta.y);
                                let hovered_scroll = out.inner_rect.contains(
                                    ui.ctx().input(|i| i.pointer.hover_pos().unwrap_or(Pos2::new(-1.0, -1.0))),
                                );
                                if hovered_scroll && wheel_y.abs() > 1.0 {
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(manual_until_id, now_t + 2.5);
                                        d.insert_temp(smooth_y_id, out.state.offset.y);
                                    });
                                } else if !is_manual_paused {
                                    if let Some(rel_y) = active_rel_y {
                                        let max_scroll =
                                            (out.content_size.y - out.inner_rect.height()).max(0.0);
                                        let target_y =
                                            (rel_y - out.inner_rect.height() * 0.42).clamp(0.0, max_scroll);
                                        let diff = target_y - cur_smooth_y;
                                        let next_y = if diff.abs() < 0.6 {
                                            target_y
                                        } else {
                                            let alpha = 1.0 - (-dt * 8.5).exp();
                                            cur_smooth_y + diff * alpha
                                        };
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(smooth_y_id, next_y);
                                        });
                                        if diff.abs() >= 0.6 {
                                            ui.ctx().request_repaint();
                                        }
                                    }
                                }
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
                                        ui.set_max_width(right_w);
                                        for line in &state.lyrics.plain_lines {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(line)
                                                        .font(FontId::new(
                                                            21.5,
                                                            egui::FontFamily::Name("bold".into()),
                                                        ))
                                                        .color(with_alpha(Color32::WHITE, 210)),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(12.0);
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
