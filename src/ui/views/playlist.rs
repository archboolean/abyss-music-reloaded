use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::AppState;
use crate::ui::design_system::{FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::views::{
    action_pill_button, back_nav_button, draw_pencil_icon, format_ru_tracks_count,
    format_total_duration_ru, paint_adaptive_banner, show_load_more_button, shuffle_tracks,
    INITIAL_RENDER_LIMIT,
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

    let tracks = state
        .playlist_tracks_cache
        .get(playlist_id)
        .cloned()
        .unwrap_or_default();

    // Pagination keyed by playlist_id
    let sig_id = Id::new("pl_view_pag_sig");
    let lim_id = Id::new("pl_view_pag_limit");
    let mut render_limit = ui.ctx().data_mut(|d| {
        let prev = d.get_temp::<String>(sig_id);
        if prev.as_deref() != Some(playlist_id) {
            d.insert_temp(sig_id, playlist_id.to_string());
            d.insert_temp(lim_id, INITIAL_RENDER_LIMIT);
            INITIAL_RENDER_LIMIT
        } else {
            d.get_temp::<usize>(lim_id).unwrap_or(INITIAL_RENDER_LIMIT)
        }
    });

    // Resolve cover URL from playlist metadata or first track with cover
    let banner_cover_url = playlist
        .cover_url
        .clone()
        .or_else(|| tracks.iter().find_map(|t| t.cover_url.clone()));

    if let Some(ref url) = banner_cover_url {
        let _ = images.get_or_load(ui.ctx(), url);
    }
    let banner_tint = banner_cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    // 192px adaptive banner
    let (hdr_r, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 192.0), Sense::hover());
    paint_adaptive_banner(ui, hdr_r, banner_tint, shaders, colors);

    let total_secs: u64 = tracks.iter().map(|t| t.duration_seconds).sum();
    let is_playlist_playing = state.playback.is_playing
        && state
            .current_track
            .as_ref()
            .map(|cur| tracks.iter().any(|t| t.id == cur.id))
            .unwrap_or(false);

    let mut delete_requested = false;

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(22.0)));
    hdr_ui.horizontal_centered(|ui| {
        // 144px rounded cover
        let (cov_r, cov_resp) = ui.allocate_exact_size(Vec2::splat(144.0), Sense::click());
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
            && !tracks.is_empty()
        {
            if is_playlist_playing {
                state.toggle_play_pause(backend);
            } else if let Some(first) = tracks.first().cloned() {
                state.is_wave_active = false;
                state.play_track_in_queue(first, Some(tracks.clone()), false, backend);
            }
        }

        ui.add_space(20.0);

        ui.vertical(|ui| {
            ui.label(FontRole::Eyebrow.text("Плейлист", colors.accent));
            ui.add_space(2.0);

            // Title row with inline rename support
            if state.renaming_playlist_id.as_deref() == Some(playlist_id) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let edit_w = (ui.available_width() - 180.0).clamp(160.0, 320.0);
                    let resp = ui.add_sized(
                        Vec2::new(edit_w, 34.0),
                        egui::TextEdit::singleline(&mut state.renaming_playlist_name)
                            .hint_text("Название плейлиста...")
                            .font(FontId::new(18.0, egui::FontFamily::Name("bold".into()))),
                    );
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
                        if !new_name.is_empty()
                            && backend.rename_playlist(playlist_id, &new_name).is_ok()
                        {
                            if let Some(p) =
                                state.playlists.iter_mut().find(|p| p.id == playlist_id)
                            {
                                p.name = new_name;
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
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&playlist.name)
                                .font(FontId::new(28.0, egui::FontFamily::Name("bold".into())))
                                .color(colors.text_primary),
                        )
                        .truncate(),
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
                    }
                });
            }

            ui.add_space(4.0);

            // `N треков • X ч Y мин`
            let mut meta = format_ru_tracks_count(tracks.len());
            if total_secs > 0 {
                meta.push_str(" • ");
                meta.push_str(&format_total_duration_ru(total_secs));
            }
            ui.label(FontRole::Caption.text(meta, colors.text_secondary));

            ui.add_space(12.0);

            // Action buttons row
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

                if !tracks.is_empty() {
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
                    if accent_button(ui, play_lbl, Some(play_ic), colors).clicked() {
                        if is_playlist_playing {
                            state.toggle_play_pause(backend);
                        } else if let Some(first) = tracks.first().cloned() {
                            state.is_wave_active = false;
                            state.play_track_in_queue(first, Some(tracks.clone()), false, backend);
                        }
                    }

                    if tracks.len() > 1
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
                        let shuffled = shuffle_tracks(&tracks);
                        if let Some(first) = shuffled.first().cloned() {
                            state.is_wave_active = false;
                            state.play_track_in_queue(first, Some(shuffled), false, backend);
                        }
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
                        let mut online_cnt = 0usize;
                        for t in &tracks {
                            if t.source_type != "local" && !t.audio_url.trim().is_empty() {
                                backend.prefetch_track_async(t.audio_url.clone());
                                online_cnt += 1;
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
                        state.share_playlist_to_clipboard(
                            playlist.name.clone(),
                            tracks.clone(),
                            backend,
                        );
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
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name(format!("{}.m3u8", playlist.name))
                            .add_filter("M3U8 Playlist", &["m3u8", "m3u"])
                            .save_file()
                        {
                            match backend.export_playlist_m3u(playlist_id, &path.to_string_lossy())
                            {
                                Ok(n) => state.push_toast(
                                    ToastKind::Success,
                                    format!(
                                        "Экспортировано {} в M3U8",
                                        format_ru_tracks_count(n)
                                    ),
                                ),
                                Err(e) => state.push_toast(ToastKind::Error, e),
                            }
                        }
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

    if delete_requested {
        state.delete_playlist_with_undo(playlist_id, backend);
        return;
    }

    ui.add_space(18.0);

    if tracks.is_empty() {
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
        let total = tracks.len();
        let limit = render_limit.min(total);
        let visible: Vec<_> = tracks[..limit].to_vec();
        render_track_list(
            ui,
            &visible,
            true,
            Some(playlist_id),
            state,
            backend,
            images,
            colors,
        );

        let remaining = total.saturating_sub(limit);
        if show_load_more_button(ui, remaining, colors) {
            render_limit += 40;
            ui.ctx().data_mut(|d| d.insert_temp(lim_id, render_limit));
        }
    }
}

#[allow(dead_code)]
const _KEEP_COLOR32: Color32 = Color32::WHITE;
