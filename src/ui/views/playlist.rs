use egui::{CornerRadius, FontId, Id, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::events::{BackendEvent, ToastKind};
use crate::state::AppState;
use crate::ui::design_system::{FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::home::{handle_track_row_action, render_track_list_actions};
use crate::ui::views::{
    action_pill_button, back_nav_button, draw_pencil_icon, format_ru_tracks_count,
    format_total_duration_ru, paint_skeleton_track_rows, sanitize_filename,
    show_adaptive_hero_banner, shuffle_tracks,
};
use crate::ui::widgets::{accent_button, draw_cover_art};

/// Exact 1:1 Playlist View matching `src/views/playlist_view.tsx`
pub fn show_playlist_view(
    ui: &mut Ui,
    playlist_id: &str,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    // «← Назад» button at top
    if back_nav_button(ui, ("playlist_back", playlist_id), "Назад", colors).clicked() {
        state.go_back(backend);
        return;
    }
    ui.add_space(12.0);

    let Some(playlist) = state.playlists.iter().find(|p| p.id == playlist_id).cloned() else {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 26))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(FontRole::Body.text("Плейлист не найден", colors.text_muted));
                });
            });
        return;
    };

    let is_tracks_loading = !state.playlist_tracks_cache.contains_key(playlist_id)
        && !playlist.track_ids.is_empty();

    let (tracks_len, total_secs, banner_cover_url, is_pl_current) = {
        let cached = state.playlist_tracks_cache.get(playlist_id);
        let len = cached.map(|v| v.len()).unwrap_or(0);
        let secs: u64 = cached
            .map(|v| v.iter().map(|t| t.duration_seconds).sum())
            .unwrap_or(0);
        let cov = playlist.cover_url.clone().or_else(|| {
            cached.and_then(|v| v.iter().find_map(|t| t.cover_url.clone()))
        });
        let cur_in = !state.is_wave_active
            && state
                .current_track
                .as_ref()
                .and_then(|cur| cached.map(|v| v.iter().any(|t| t.id == cur.id)))
                .unwrap_or(false);
        (len, secs, cov, cur_in)
    };
    let is_playlist_playing = is_pl_current && state.playback.is_playing;

    if let Some(ref url) = banner_cover_url {
        let _ = images.get_or_load(ui.ctx(), url);
    }
    let banner_tint = banner_cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    let mut hero_play_clicked = false;
    let mut hero_shuffle_clicked = false;
    let mut hero_offline_clicked = false;
    let mut hero_share_clicked = false;
    let mut hero_export_clicked = false;
    let mut delete_requested = false;
    let rename_focus_id = Id::new("pl_rename_autofocus");

    // Responsive dynamic-height adaptive hero banner
    show_adaptive_hero_banner(
        ui,
        ("playlist_hero", playlist_id),
        192.0,
        banner_tint,
        shaders,
        colors,
        |ui| {
            let compact = ui.available_width() < 460.0;
            let cov_side = if compact { 104.0 } else { 144.0 };
            ui.horizontal_top(|ui| {
                let (cov_r, cov_resp) = ui.allocate_exact_size(Vec2::splat(cov_side), Sense::click());
                draw_cover_art(
                    ui,
                    cov_r,
                    14,
                    banner_cover_url.as_deref(),
                    None,
                    &playlist.name,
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
                    ui.label(FontRole::Eyebrow.text("Плейлист", colors.accent));
                    ui.add_space(2.0);

                    // Title row with inline rename support
                    if state.renaming_playlist_id.as_deref() == Some(playlist_id) {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                            let edit_w = (ui.available_width() - 180.0).clamp(140.0, 320.0);
                            let resp = ui.add_sized(
                                Vec2::new(edit_w, 34.0),
                                egui::TextEdit::singleline(&mut state.renaming_playlist_name)
                                    .id(Id::new("pl_rename_input").with(playlist_id))
                                    .hint_text("Название плейлиста...")
                                    .font(FontId::new(18.0, egui::FontFamily::Name("bold".into()))),
                            );
                            let should_focus = ui
                                .ctx()
                                .data(|d| d.get_temp::<bool>(rename_focus_id))
                                .unwrap_or(false);
                            if should_focus {
                                resp.request_focus();
                                ui.ctx().data_mut(|d| d.insert_temp(rename_focus_id, false));
                            }
                            let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));

                            if action_pill_button(
                                ui,
                                ("pl_rename_save", playlist_id),
                                "Сохранить",
                                Some(Icon::Check),
                                false,
                                colors,
                            )
                            .clicked()
                                || (resp.lost_focus() && enter_pressed)
                            {
                                let new_name = state.renaming_playlist_name.trim().to_string();
                                if !new_name.is_empty() {
                                    match backend.rename_playlist(playlist_id, &new_name) {
                                        Ok(()) => {
                                            if let Some(p) = state
                                                .playlists
                                                .iter_mut()
                                                .find(|p| p.id == playlist_id)
                                            {
                                                p.name = new_name;
                                            }
                                        }
                                        Err(e) => {
                                            state.push_toast(ToastKind::Error, e);
                                        }
                                    }
                                }
                                state.renaming_playlist_id = None;
                            } else if esc_pressed
                                || action_pill_button(
                                    ui,
                                    ("pl_rename_cancel", playlist_id),
                                    "Отмена",
                                    None,
                                    false,
                                    colors,
                                )
                                .clicked()
                            {
                                state.renaming_playlist_id = None;
                            }
                        });
                    } else {
                        let max_title_w = (ui.available_width() - 38.0).max(80.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.allocate_ui_with_layout(
                                Vec2::new(max_title_w, 34.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&playlist.name)
                                                .font(FontId::new(
                                                    28.0,
                                                    egui::FontFamily::Name("bold".into()),
                                                ))
                                                .color(colors.text_primary),
                                        )
                                        .truncate(),
                                    );
                                },
                            );
                            let (pen_r, pen_resp) =
                                ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
                            let pht = MotionSpec::animate_bool(
                                ui,
                                Id::new("pl_hdr_pen").with(playlist_id),
                                pen_resp.hovered(),
                                MotionPreset::InteractivePress,
                            );
                            ui.painter().rect_filled(
                                pen_r,
                                CornerRadius::same(14),
                                with_alpha(colors.bg_elevated, (170.0 + 70.0 * pht) as u8),
                            );
                            draw_pencil_icon(
                                ui.painter(),
                                pen_r.shrink(7.0),
                                blend(colors.text_secondary, colors.text_primary, pht),
                            );
                            if pen_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .on_hover_text("Переименовать плейлист")
                                .clicked()
                            {
                                state.renaming_playlist_id = Some(playlist_id.to_string());
                                state.renaming_playlist_name = playlist.name.clone();
                                ui.ctx().data_mut(|d| d.insert_temp(rename_focus_id, true));
                            }
                        });
                    }

                    ui.add_space(4.0);

                    let shown_count = if is_tracks_loading {
                        playlist.track_ids.len()
                    } else {
                        tracks_len
                    };
                    let mut meta = format_ru_tracks_count(shown_count);
                    if total_secs > 0 {
                        meta.push_str(" • ");
                        meta.push_str(&format_total_duration_ru(total_secs));
                    }
                    ui.label(FontRole::Caption.text(meta, colors.text_secondary));

                    ui.add_space(12.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

                        if tracks_len > 0 {
                            let play_lbl = if is_playlist_playing {
                                "Пауза"
                            } else {
                                "Слушать"
                            };
                            let play_ic = if is_playlist_playing {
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
                                    ("pl_shuffle", playlist_id),
                                    "Перемешать",
                                    Some(Icon::Shuffle),
                                    false,
                                    colors,
                                )
                                .clicked()
                            {
                                hero_shuffle_clicked = true;
                            }

                            if action_pill_button(
                                ui,
                                ("pl_offline", playlist_id),
                                "Скачать оффлайн",
                                Some(Icon::HardDrive),
                                false,
                                colors,
                            )
                            .clicked()
                            {
                                hero_offline_clicked = true;
                            }

                            if action_pill_button(
                                ui,
                                ("pl_share", playlist_id),
                                "Поделиться",
                                Some(Icon::Share),
                                false,
                                colors,
                            )
                            .clicked()
                            {
                                hero_share_clicked = true;
                            }

                            if action_pill_button(
                                ui,
                                ("pl_export", playlist_id),
                                "Экспорт .m3u8",
                                Some(Icon::Download),
                                false,
                                colors,
                            )
                            .clicked()
                            {
                                hero_export_clicked = true;
                            }
                        }

                        if action_pill_button(
                            ui,
                            ("pl_delete", playlist_id),
                            "Удалить",
                            Some(Icon::Trash),
                            true,
                            colors,
                        )
                        .clicked()
                        {
                            delete_requested = true;
                        }
                    });
                });
            });
        },
    );

    if delete_requested {
        state.delete_playlist_with_undo(playlist_id, backend);
        return;
    }

    if hero_play_clicked {
        if is_pl_current {
            state.toggle_play_pause(backend);
        } else if let Some(tracks) = state.playlist_tracks_cache.get(playlist_id).cloned() {
            if let Some(first) = tracks.first().cloned() {
                state.is_wave_active = false;
                state.play_track_in_queue(first, Some(tracks), false, backend);
            }
        }
    } else if hero_shuffle_clicked {
        if let Some(tracks) = state.playlist_tracks_cache.get(playlist_id) {
            let shuffled = shuffle_tracks(tracks);
            if let Some(first) = shuffled.first().cloned() {
                state.is_wave_active = false;
                state.play_track_in_queue(first, Some(shuffled), false, backend);
            }
        }
    } else if hero_offline_clicked {
        let mut online_cnt = 0usize;
        if let Some(tracks) = state.playlist_tracks_cache.get(playlist_id) {
            for t in tracks {
                if t.source_type != "local" && !t.audio_url.trim().is_empty() {
                    backend.prefetch_track_async(t.audio_url.clone());
                    online_cnt += 1;
                }
            }
        }
        if online_cnt > 0 {
            state.push_toast(
                ToastKind::Info,
                format!(
                    "Кэширование плейлиста запущено ({})",
                    format_ru_tracks_count(online_cnt)
                ),
            );
        } else {
            state.push_toast(
                ToastKind::Info,
                "Все треки этого плейлиста уже доступны локально",
            );
        }
    } else if hero_share_clicked {
        if let Some(tracks) = state.playlist_tracks_cache.get(playlist_id).cloned() {
            state.share_playlist_to_clipboard(playlist.name.clone(), tracks, backend);
        }
    } else if hero_export_clicked {
        let backend_bg = backend.clone();
        let pid = playlist_id.to_string();
        let fname = format!("{}.m3u8", sanitize_filename(&playlist.name));
        std::thread::spawn(move || {
            if let Some(path) = rfd::FileDialog::new()
                .set_file_name(fname)
                .add_filter("M3U8 Playlist", &["m3u8", "m3u"])
                .save_file()
            {
                match backend_bg.export_playlist_m3u(&pid, &path.to_string_lossy()) {
                    Ok(n) => backend_bg.bus.send(BackendEvent::Toast {
                        kind: ToastKind::Success,
                        message: format!(
                            "Экспортировано {} в M3U8",
                            format_ru_tracks_count(n)
                        ),
                    }),
                    Err(e) => backend_bg.bus.send(BackendEvent::Toast {
                        kind: ToastKind::Error,
                        message: e,
                    }),
                }
            }
        });
    }

    ui.add_space(18.0);

    if is_tracks_loading {
        paint_skeleton_track_rows(ui, 6, colors);
    } else if tracks_len == 0 {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 28))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                    draw_icon(ui.painter(), ic_r, Icon::Music, colors.text_muted);
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new("Плейлист пуст")
                            .font(FontId::new(16.0, egui::FontFamily::Name("semibold".into())))
                            .color(colors.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(FontRole::Caption.text(
                        "Добавляйте треки в этот плейлист из поиска или медиатеки кнопкой «+»",
                        colors.text_muted,
                    ));
                });
            });
    } else {
        let cur_id = state.current_track.as_ref().map(|t| t.id.as_str());
        let action = state
            .playlist_tracks_cache
            .get(playlist_id)
            .and_then(|tracks| {
                render_track_list_actions(
                    ui,
                    tracks,
                    None,
                    true,
                    cur_id,
                    state.playback.is_playing,
                    state.playback.audio_level,
                    &state.favorite_ids,
                    images,
                    colors,
                )
            });
        if let Some((idx, act)) = action {
            let clicked = state
                .playlist_tracks_cache
                .get(playlist_id)
                .and_then(|v| v.get(idx))
                .cloned();
            if let Some(track) = clicked {
                handle_track_row_action(
                    act,
                    track,
                    |s| {
                        s.playlist_tracks_cache
                            .get(playlist_id)
                            .cloned()
                            .unwrap_or_default()
                    },
                    Some(playlist_id),
                    state,
                    backend,
                );
            }
        }
    }
}
