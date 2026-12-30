use egui::{Color32, CornerRadius, FontId, Sense, Stroke, Ui, Vec2};

use crate::backend::db::now_unix_ms;
use crate::backend::models::PlaylistItem;
use crate::backend::Backend;
use crate::events::{BackendEvent, ToastKind};
use crate::state::AppState;
use crate::ui::design_system::{FontRole, RadiusToken};
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::views::home::{handle_track_row_action, render_track_list_actions};
use crate::ui::views::{
    action_pill_button, back_nav_button, format_ru_tracks_count, format_total_duration_ru,
    show_adaptive_hero_banner, shuffle_tracks,
};
use crate::ui::widgets::{accent_button, draw_cover_art};

fn parse_hex_color(hex_str: &str) -> Option<Color32> {
    let clean = hex_str.trim().trim_start_matches('#');
    if clean.len() == 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
        let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
        let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
        Some(Color32::from_rgb(r, g, b))
    } else {
        None
    }
}

/// Exact 1:1 Curated Playlist View matching `src/views/curated_playlist_view.tsx`
pub fn show_curated_view(
    ui: &mut Ui,
    curated_id: &str,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    // «← Назад» button
    if back_nav_button(ui, ("curated_back", curated_id), "Назад", colors).clicked() {
        state.go_back(backend);
        return;
    }
    ui.add_space(12.0);

    let is_daily_slot = curated_id == "daily-mix";
    let curated_idx = if is_daily_slot {
        None
    } else {
        let found = state
            .curated_playlists
            .iter()
            .position(|p| p.id == curated_id);
        if found.is_none() {
            egui::Frame::NONE
                .fill(colors.bg_surface)
                .stroke(Stroke::new(1.0_f32, colors.border))
                .corner_radius(RadiusToken::Lg.corner())
                .inner_margin(egui::Margin::symmetric(24, 26))
                .show(ui, |ui| {
                    ui.label(FontRole::Body.text("Подборка не найдена", colors.text_muted));
                });
            return;
        }
        found
    };

    let (
        display_title,
        badge,
        description,
        subtitle,
        cover_url,
        cover_key,
        accent_hex,
        is_daily,
        tracks_len,
        total_secs,
        is_curated_current,
    ) = {
        let pl = if let Some(idx) = curated_idx {
            &state.curated_playlists[idx]
        } else {
            &state.daily_mix
        };
        let norm_title = if (is_daily_slot || pl.is_daily)
            && (pl.title == "Микс дня" || pl.title.trim().is_empty())
        {
            "Плейлист дня".to_string()
        } else {
            pl.title.clone()
        };
        let secs: u64 = pl.tracks.iter().map(|t| t.duration_seconds).sum();
        let is_cur = !state.is_wave_active
            && state
                .current_track
                .as_ref()
                .map(|cur| pl.tracks.iter().any(|t| t.id == cur.id))
                .unwrap_or(false);
        (
            norm_title,
            pl.badge.clone(),
            pl.description.clone(),
            pl.subtitle.clone(),
            pl.cover_url.clone(),
            pl.cover_key.clone(),
            pl.accent_hex.clone(),
            pl.is_daily,
            pl.tracks.len(),
            secs,
            is_cur,
        )
    };
    let is_curated_playing = is_curated_current && state.playback.is_playing;

    if let Some(ref url) = cover_url {
        let _ = images.get_or_load(ui.ctx(), url);
    } else {
        let _ = images.get_bundled_cover(ui.ctx(), &cover_key);
    }

    let bundled_dom_key = format!("bundled:cover:{}", cover_key);
    let banner_tint = cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .or_else(|| images.dominant_color(&bundled_dom_key))
        .or_else(|| parse_hex_color(&accent_hex))
        .unwrap_or(colors.accent);

    let mut hero_play_clicked = false;
    let mut hero_shuffle_clicked = false;
    let mut hero_save_clicked = false;
    let mut hero_refresh_clicked = false;

    show_adaptive_hero_banner(
        ui,
        ("curated_hero", curated_id),
        196.0,
        banner_tint,
        shaders,
        colors,
        |ui| {
            let compact = ui.available_width() < 460.0;
            let cov_side = if compact { 104.0 } else { 148.0 };
            ui.horizontal_top(|ui| {
                let (cov_r, cov_resp) = ui.allocate_exact_size(Vec2::splat(cov_side), Sense::click());
                draw_cover_art(
                    ui,
                    cov_r,
                    14,
                    cover_url.as_deref(),
                    Some(&cover_key),
                    &display_title,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );
                if cov_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    && tracks_len > 0
                {
                    hero_play_clicked = true;
                }

                ui.add_space(if compact { 14.0 } else { 20.0 });

                ui.vertical(|ui| {
                    egui::Frame::NONE
                        .fill(with_alpha(banner_tint, 38))
                        .stroke(Stroke::new(1.0_f32, with_alpha(banner_tint, 110)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(10, 3))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(&badge)
                                    .font(FontId::new(
                                        10.5,
                                        egui::FontFamily::Name("semibold".into()),
                                    ))
                                    .color(colors.text_primary),
                            );
                        });

                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&display_title)
                                .font(FontId::new(28.0, egui::FontFamily::Name("bold".into())))
                                .color(colors.text_primary),
                        )
                        .truncate(),
                    );

                    if !description.trim().is_empty() {
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(FontRole::Caption.text(
                                &description,
                                colors.text_secondary,
                            ))
                            .wrap(),
                        );
                    }

                    ui.add_space(4.0);
                    let mut meta = format_ru_tracks_count(tracks_len);
                    if total_secs > 0 {
                        meta.push_str(" • ");
                        meta.push_str(&format_total_duration_ru(total_secs));
                    }
                    if !subtitle.trim().is_empty() {
                        meta.push_str(" • ");
                        meta.push_str(&subtitle);
                    }
                    ui.label(FontRole::Caption.text(meta, colors.text_muted));

                    ui.add_space(10.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);

                        if tracks_len > 0 {
                            let play_lbl = if is_curated_playing {
                                "Пауза"
                            } else {
                                "Слушать"
                            };
                            let play_ic = if is_curated_playing {
                                Icon::Pause
                            } else {
                                Icon::Play
                            };
                            if accent_button(ui, play_lbl, Some(play_ic), colors)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                hero_play_clicked = true;
                            }

                            if tracks_len > 1
                                && action_pill_button(
                                    ui,
                                    ("curated_shuffle", curated_id),
                                    "Перемешать",
                                    Some(Icon::Shuffle),
                                    false,
                                    colors,
                                )
                                .clicked()
                            {
                                hero_shuffle_clicked = true;
                            }
                        }

                        if action_pill_button(
                            ui,
                            ("curated_save", curated_id),
                            "В мою коллекцию",
                            Some(Icon::Plus),
                            false,
                            colors,
                        )
                        .clicked()
                        {
                            hero_save_clicked = true;
                        }

                        if (is_daily_slot || is_daily)
                            && action_pill_button(
                                ui,
                                "curated_refresh_daily",
                                "Обновить микс",
                                Some(Icon::RefreshCw),
                                false,
                                colors,
                            )
                            .clicked()
                        {
                            hero_refresh_clicked = true;
                        }
                    });
                });
            });
        },
    );

    if hero_play_clicked {
        if is_curated_current {
            state.toggle_play_pause(backend);
        } else {
            let tracks = if let Some(idx) = curated_idx {
                state.curated_playlists[idx].tracks.clone()
            } else {
                state.daily_mix.tracks.clone()
            };
            if let Some(first) = tracks.first().cloned() {
                state.is_wave_active = false;
                state.play_track_in_queue(first, Some(tracks), false, backend);
            }
        }
    } else if hero_shuffle_clicked {
        let shuffled = {
            let tracks = if let Some(idx) = curated_idx {
                &state.curated_playlists[idx].tracks
            } else {
                &state.daily_mix.tracks
            };
            shuffle_tracks(tracks)
        };
        if let Some(first) = shuffled.first().cloned() {
            state.is_wave_active = false;
            state.play_track_in_queue(first, Some(shuffled), false, backend);
        }
    } else if hero_save_clicked {
        let tracks = if let Some(idx) = curated_idx {
            state.curated_playlists[idx].tracks.clone()
        } else {
            state.daily_mix.tracks.clone()
        };
        let pid = format!("cur-pl-{}", now_unix_ms());
        let resolved_cover = cover_url
            .clone()
            .or_else(|| tracks.iter().find_map(|t| t.cover_url.clone()));
        let new_pl = PlaylistItem {
            id: pid.clone(),
            name: display_title.clone(),
            cover_url: resolved_cover,
            track_ids: tracks.iter().map(|t| t.id.clone()).collect(),
        };
        state.playlists.insert(0, new_pl);
        state
            .playlist_tracks_cache
            .insert(pid.clone(), tracks.clone());

        let backend_bg = backend.clone();
        let title_bg = display_title.clone();
        std::thread::spawn(move || match backend_bg.create_playlist(&pid, &title_bg) {
            Ok(_) => {
                for tr in &tracks {
                    let _ = backend_bg.add_track_to_playlist(&pid, tr);
                }
                backend_bg.bus.send(BackendEvent::Toast {
                    kind: ToastKind::Success,
                    message: format!("Подборка «{}» сохранена в вашу коллекцию", title_bg),
                });
            }
            Err(e) => {
                backend_bg.bus.send(BackendEvent::Toast {
                    kind: ToastKind::Error,
                    message: e,
                });
            }
        });
    } else if hero_refresh_clicked {
        state.rebuild_daily_mix(true, backend);
    }

    ui.add_space(18.0);

    let cur_id = state.current_track.as_ref().map(|t| t.id.as_str());
    let action = {
        let tracks = if let Some(idx) = curated_idx {
            &state.curated_playlists[idx].tracks
        } else {
            &state.daily_mix.tracks
        };
        render_track_list_actions(
            ui,
            tracks,
            None,
            false,
            cur_id,
            state.playback.is_playing,
            state.playback.audio_level,
            &state.favorite_ids,
            images,
            colors,
        )
    };
    if let Some((idx, act)) = action {
        let clicked = if let Some(cidx) = curated_idx {
            state.curated_playlists[cidx].tracks.get(idx).cloned()
        } else {
            state.daily_mix.tracks.get(idx).cloned()
        };
        if let Some(track) = clicked {
            handle_track_row_action(
                act,
                track,
                |s| {
                    if let Some(cidx) = curated_idx {
                        s.curated_playlists[cidx].tracks.clone()
                    } else {
                        s.daily_mix.tracks.clone()
                    }
                },
                None,
                state,
                backend,
            );
        }
    }
}
