use egui::{Align, Align2, Color32, CornerRadius, Id, Layout, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab, RepeatMode};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, draw_track_source_badge, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::{draw_cover_art, format_duration, icon_button, smooth_slider};

/// Exact 1:1 Floating Glass Player Dock + Mini Karaoke Lyrics Pill (`src/components/player_bar.tsx`)
pub fn show_floating_player_dock(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let screen = ctx.screen_rect();
    let dock_rect = Rect::from_min_max(
        Pos2::new(screen.left() + 14.0, screen.bottom() - 90.0),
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
            .active_line_index(state.playback.position_ms)
            .and_then(|idx| {
                let cur = state.lyrics.lines.get(idx)?;
                if cur.text.trim().is_empty() {
                    return None;
                }
                let nxt = state
                    .lyrics
                    .lines
                    .get(idx + 1)
                    .map(|l| l.text.as_str())
                    .filter(|s| !s.trim().is_empty());
                Some((cur.text.clone(), nxt.map(|s| s.to_string())))
            })
    } else {
        None
    };

    if let Some((cur_line, next_line)) = active_lyric {
        let pill_w = 390.0_f32.min(dock_rect.width() - 40.0);
        let pill_h = if next_line.is_some() { 54.0 } else { 38.0 };
        let pill_pos = Pos2::new(
            screen.center().x + 90.0 - pill_w * 0.5,
            dock_rect.top() - pill_h - 10.0,
        );
        egui::Area::new(Id::new("player_mini_lyrics_pill"))
            .order(egui::Order::Middle)
            .fixed_pos(pill_pos)
            .show(ctx, |ui| {
                let (pr, presp) = ui.allocate_exact_size(Vec2::new(pill_w, pill_h), Sense::click());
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
                    Rect::from_center_size(Pos2::new(pr.left() + 18.0, pr.center().y), Vec2::splat(14.0)),
                    Icon::Lyrics,
                    colors.accent,
                );
                let clip = Rect::from_min_max(
                    Pos2::new(pr.left() + 34.0, pr.top() + 4.0),
                    Pos2::new(pr.right() - 32.0, pr.bottom() - 4.0),
                );
                let p = ui.painter().with_clip_rect(clip);
                if let Some(nxt) = next_line {
                    p.text(
                        Pos2::new(clip.left(), pr.top() + 18.0),
                        Align2::LEFT_CENTER,
                        &cur_line,
                        FontRole::Caption.font_id(),
                        colors.text_primary,
                    );
                    p.text(
                        Pos2::new(clip.left(), pr.top() + 37.0),
                        Align2::LEFT_CENTER,
                        &nxt,
                        FontRole::Micro.font_id(),
                        colors.text_muted,
                    );
                } else {
                    p.text(
                        Pos2::new(clip.left(), pr.center().y),
                        Align2::LEFT_CENTER,
                        &cur_line,
                        FontRole::Caption.font_id(),
                        colors.text_primary,
                    );
                }
                let x_r = Rect::from_center_size(
                    Pos2::new(pr.right() - 16.0, pr.center().y),
                    Vec2::splat(22.0),
                );
                let x_resp = ui.interact(x_r, Id::new("mini_lyric_close"), Sense::click());
                draw_icon(ui.painter(), x_r.shrink(5.5), Icon::Close, colors.text_muted);
                if x_resp.clicked() {
                    state.mini_ticker_hidden = true;
                } else if presp.clicked() {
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
            paint_glass_surface(
                ui.painter(),
                rect,
                shaders,
                RadiusToken::Xl.px(),
                colors.bg_glass,
                BorderKind::Subtle.color(colors, hover_t),
                colors.specular_top,
                colors.accent,
                hover_t,
            );

            let inner = rect.shrink2(Vec2::new(22.0, 0.0));
            let total_w = inner.width();
            let left_w = (total_w * 0.285).clamp(190.0, 340.0);
            let right_w = (total_w * 0.285).clamp(210.0, 330.0);
            let center_w = (total_w - left_w - right_w).max(200.0);

            let mut dock_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            dock_ui.horizontal_centered(|ui| {
                // ── LEFT: 44px Cover + Title (+[E]) + SourceBadge + Artist + Like + Dislike ──
                ui.allocate_ui_with_layout(
                    Vec2::new(left_w, rect.height()),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let (cov_r, cov_resp) =
                            ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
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

                            ui.add_space(6.0);
                            let info_w = (left_w - 118.0).max(65.0);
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
                            let tg = info_p.layout_no_wrap(
                                track.title.clone(),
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
                                            (info_r.left() + tg.size().x + 11.0)
                                                .min(info_r.right() - 8.0),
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
                            info_p.text(
                                Pos2::new(art_x, ay),
                                Align2::LEFT_CENTER,
                                &track.artist,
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
                            ui.add_space(6.0);
                            ui.label(FontRole::Caption.text("Трек не выбран", colors.text_muted));
                        }
                    },
                );

                // ── CENTER: Transport + Smooth Seek Bar ─────────────────────
                ui.allocate_ui_with_layout(
                    Vec2::new(center_w, rect.height()),
                    Layout::top_down(Align::Center),
                    |ui| {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let row_w = 30.0 * 4.0 + 36.0 + 8.0 * 4.0;
                            let pad = ((center_w - row_w) * 0.5).max(0.0);
                            ui.add_space(pad);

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
                                draw_icon(
                                    ui.painter(),
                                    play_r.shrink(10.0),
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
                        });

                        ui.horizontal(|ui| {
                            let dur = state
                                .current_track
                                .as_ref()
                                .map(|t| t.duration_seconds)
                                .unwrap_or(0)
                                .max(1);
                            let mut pos_f =
                                (state.playback.position_ms as f32 / 1000.0).min(dur as f32);

                            ui.label(FontRole::Tabular.text(
                                format_duration(state.playback.position_sec),
                                colors.text_muted,
                            ));

                            let slider_w = (center_w - 86.0).max(80.0);
                            let (_, changed) = smooth_slider(
                                ui,
                                Id::new("dock_seek_slider"),
                                &mut pos_f,
                                0.0,
                                dur as f32,
                                slider_w,
                                colors.accent,
                                with_alpha(colors.text_muted, 55),
                            );
                            if changed && state.current_track.is_some() {
                                backend.seek(pos_f as u64);
                            }

                            ui.label(FontRole::Tabular.text(
                                format_duration(
                                    state
                                        .current_track
                                        .as_ref()
                                        .map(|t| t.duration_seconds)
                                        .unwrap_or(0),
                                ),
                                colors.text_muted,
                            ));
                        });
                    },
                );

                // ── RIGHT: Room -> Lyrics -> EQ -> Queue -> 1px Divider -> Mute -> Volume ──
                // (Note: right_to_left layout means we emit Volume first, Room last!)
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, rect.height()),
                    Layout::right_to_left(Align::Center),
                    |ui| {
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
                            78.0,
                            colors.accent,
                            with_alpha(colors.text_muted, 55),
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
                            30.0,
                            colors.text_secondary,
                            colors.bg_hover,
                            "Звук (M)",
                        )
                        .clicked()
                        {
                            backend.toggle_mute();
                        }

                        // Exact `1px x 18px` vertical divider from `player_bar.tsx:744-755`!
                        let (div_r, _) = ui.allocate_exact_size(Vec2::new(9.0, 18.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                Pos2::new(div_r.center().x, div_r.top()),
                                Pos2::new(div_r.center().x, div_r.bottom()),
                            ],
                            Stroke::new(1.0_f32, colors.border),
                        );

                        // Queue (`ListMusic`)
                        if icon_button(
                            ui,
                            Icon::Queue,
                            30.0,
                            if state.active_overlay.is_queue() {
                                colors.accent
                            } else {
                                colors.text_secondary
                            },
                            colors.bg_hover,
                            "Очередь воспроизведения",
                        )
                        .clicked()
                        {
                            state.toggle_overlay(ActiveOverlay::QueueDrawer);
                        }

                        // Equalizer (`Sliders`)
                        if icon_button(
                            ui,
                            Icon::Sliders,
                            30.0,
                            if state.active_overlay.is_equalizer() {
                                colors.accent
                            } else {
                                colors.text_secondary
                            },
                            colors.bg_hover,
                            "Эквалайзер (E)",
                        )
                        .clicked()
                        {
                            state.toggle_overlay(ActiveOverlay::Equalizer);
                        }

                        // Lyrics (`MicVocal`)
                        let lyrics_active = state.now_playing_open
                            || (!state.mini_ticker_hidden
                                && state.current_track.is_some()
                                && state.lyrics.is_synced);
                        if icon_button(
                            ui,
                            Icon::Lyrics,
                            30.0,
                            if lyrics_active {
                                colors.accent
                            } else {
                                colors.text_secondary
                            },
                            colors.bg_hover,
                            "Текст песни (F)",
                        )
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

                        // Room (`Headphones`)
                        let room_active =
                            state.active_overlay.is_room() || state.room_snapshot.is_some();
                        if icon_button(
                            ui,
                            Icon::Room,
                            30.0,
                            if room_active {
                                colors.accent
                            } else {
                                colors.text_secondary
                            },
                            colors.bg_hover,
                            "Совместное прослушивание (комната)",
                        )
                        .clicked()
                        {
                            state.toggle_overlay(ActiveOverlay::RoomPanel);
                        }
                    },
                );
            });
        });
}
