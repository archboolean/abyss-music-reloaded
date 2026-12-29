use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::db::now_unix_ms;
use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{ActiveOverlay, AppState, NavTab};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, cover_gradient_colors, with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::views::{
    action_pill_button, draw_pencil_icon, format_ru_tracks_count, show_load_more_button,
    INITIAL_RENDER_LIMIT,
};
use crate::ui::widgets::{accent_button, draw_cover_art};

/// Exact 1:1 Library / Collection View matching `src/views/library_view.tsx`
pub fn show_library_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    let form_open_id = Id::new("lib_new_pl_form_open");
    let form_name_id = Id::new("lib_new_pl_form_name");
    let pag_lim_id = Id::new("lib_local_tracks_limit");

    let mut show_new_form = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(form_open_id))
        .unwrap_or(false);
    let mut new_pl_name = ui
        .ctx()
        .data_mut(|d| d.get_temp::<String>(form_name_id))
        .unwrap_or_default();
    let mut render_limit = ui
        .ctx()
        .data_mut(|d| d.get_temp::<usize>(pag_lim_id))
        .unwrap_or(INITIAL_RENDER_LIMIT);

    ui.add_space(4.0);

    // ── Header: «Коллекция» + Импорт, Папка, + Плейлист ───────────────────────
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new("Коллекция")
                .font(FontId::new(26.0, egui::FontFamily::Name("bold".into())))
                .color(colors.text_primary),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            if accent_button(ui, "Плейлист", Some(Icon::Plus), colors).clicked() {
                show_new_form = !show_new_form;
                new_pl_name.clear();
                ui.ctx().data_mut(|d| {
                    d.insert_temp(form_open_id, show_new_form);
                    d.insert_temp(form_name_id, new_pl_name.clone());
                });
            }

            if action_pill_button(ui, "lib_scan_folder", "Папка", Some(Icon::Folder), false, colors)
                .clicked()
            {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title("Выберите папку с музыкой")
                    .pick_folder()
                {
                    backend.scan_folder_async(folder.to_string_lossy().to_string());
                }
            }

            if action_pill_button(
                ui,
                "lib_open_import",
                "Импорт",
                Some(Icon::Download),
                false,
                colors,
            )
            .clicked()
            {
                state.open_overlay(ActiveOverlay::ImportModal);
            }
        });
    });

    // ── Undo Deleted Playlist Banner (6-second undo window) ──────────────────
    if let Some((ref deleted_pl, _, deleted_at)) = state.pending_deleted_playlist.clone() {
        let secs_left = 6u64.saturating_sub(deleted_at.elapsed().as_secs());
        ui.add_space(12.0);
        egui::Frame::NONE
            .fill(with_alpha(colors.accent, 22))
            .stroke(Stroke::new(1.0_f32, with_alpha(colors.accent, 90)))
            .corner_radius(RadiusToken::Md.corner())
            .inner_margin(egui::Margin::symmetric(16, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(FontRole::Body.text(
                        format!(
                            "Плейлист «{}» удалён ({} с)",
                            deleted_pl.name,
                            secs_left.max(1)
                        ),
                        colors.text_primary,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if action_pill_button(
                            ui,
                            "lib_undo_del_pl",
                            "Отменить",
                            Some(Icon::RotateCcw),
                            false,
                            colors,
                        )
                        .clicked()
                        {
                            state.undo_delete_playlist(backend);
                        }
                    });
                });
            });
        ui.ctx().request_repaint();
    }

    // ── Inline `+ Плейлист` Creation Form ────────────────────────────────────
    if show_new_form {
        ui.add_space(12.0);
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Md.corner())
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let input_w = (ui.available_width() - 210.0).max(160.0);
                    let resp = ui.add_sized(
                        Vec2::new(input_w, 34.0),
                        egui::TextEdit::singleline(&mut new_pl_name)
                            .hint_text("Название нового плейлиста...")
                            .font(FontId::proportional(13.5)),
                    );
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

                    if accent_button(ui, "Создать", Some(Icon::Check), colors).clicked()
                        || (resp.lost_focus() && enter)
                    {
                        let final_name = if new_pl_name.trim().is_empty() {
                            format!("Плейлист #{}", state.playlists.len() + 1)
                        } else {
                            new_pl_name.trim().to_string()
                        };
                        let pid = format!("pl-{}", now_unix_ms());
                        match backend.create_playlist(&pid, &final_name) {
                            Ok(created) => {
                                state.playlists.push(created);
                                state.push_toast(
                                    ToastKind::Success,
                                    format!("Создан плейлист «{}»", final_name),
                                );
                            }
                            Err(e) => state.push_toast(ToastKind::Error, e),
                        }
                        show_new_form = false;
                        new_pl_name.clear();
                    } else if esc
                        || action_pill_button(ui, "lib_cancel_new_pl", "Отмена", None, false, colors)
                            .clicked()
                    {
                        show_new_form = false;
                        new_pl_name.clear();
                    }
                });
            });
        ui.ctx().data_mut(|d| {
            d.insert_temp(form_open_id, show_new_form);
            d.insert_temp(form_name_id, new_pl_name);
        });
    }

    ui.add_space(16.0);

    // ── Playlist Cards Grid (Pinned «Мне нравится» + User Playlists) ──────────
    let avail_w = ui.available_width();
    let cols = if avail_w > 980.0 {
        3
    } else if avail_w > 560.0 {
        2
    } else {
        1
    };
    let gap = 12.0;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(220.0);
    let card_h = 68.0;

    let playlists_snapshot = state.playlists.clone();
    let mut open_favorites = false;
    let mut open_playlist_id: Option<String> = None;
    let mut share_playlist: Option<(String, String)> = None;
    let mut delete_playlist_id: Option<String> = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(gap);

        // 1. Pinned «Мне нравится» card
        {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
            let ht = MotionSpec::animate_bool(
                ui,
                Id::new("lib_fav_card"),
                resp.hovered(),
                MotionPreset::InteractivePress,
            );
            ui.painter().rect_filled(
                rect,
                RadiusToken::Md.corner(),
                blend(colors.bg_surface, colors.bg_elevated, ht),
            );
            ui.painter().rect_stroke(
                rect,
                RadiusToken::Md.corner(),
                Stroke::new(1.0_f32, blend(with_alpha(colors.accent, 65), colors.accent, ht * 0.7)),
                egui::StrokeKind::Inside,
            );

            let cov_r = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::splat(52.0));
            ui.painter().rect_filled(
                cov_r,
                CornerRadius::same(11),
                blend(colors.accent, colors.accent2, 0.35),
            );
            draw_icon(
                ui.painter(),
                cov_r.shrink(14.0),
                Icon::HeartFilled,
                Color32::WHITE,
            );

            let clip = Rect::from_min_max(
                Pos2::new(cov_r.right() + 12.0, rect.top() + 8.0),
                Pos2::new(rect.right() - 12.0, rect.bottom() - 8.0),
            );
            let p = ui.painter().with_clip_rect(clip);
            p.text(
                Pos2::new(clip.left(), rect.top() + 24.0),
                Align2::LEFT_CENTER,
                "Мне нравится",
                FontRole::Card.font_id(),
                colors.text_primary,
            );
            p.text(
                Pos2::new(clip.left(), rect.top() + 44.0),
                Align2::LEFT_CENTER,
                format!("Избранные треки • {}", state.favorite_ids.len()),
                FontRole::Caption.font_id(),
                colors.text_secondary,
            );

            if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                open_favorites = true;
            }
        }

        // 2. User Playlists
        for pl in &playlists_snapshot {
            let is_editing = state.renaming_playlist_id.as_deref() == Some(pl.id.as_str());
            let (rect, resp) = ui.allocate_exact_size(
                Vec2::new(card_w, card_h),
                if is_editing {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            let ht = MotionSpec::animate_bool(
                ui,
                Id::new("lib_pl_card").with(&pl.id),
                resp.hovered(),
                MotionPreset::InteractivePress,
            );
            ui.painter().rect_filled(
                rect,
                RadiusToken::Md.corner(),
                blend(colors.bg_surface, colors.bg_elevated, ht),
            );
            ui.painter().rect_stroke(
                rect,
                RadiusToken::Md.corner(),
                BorderKind::Glow.stroke(colors, ht),
                egui::StrokeKind::Inside,
            );

            // 52x52 Cover
            let cov_r = Rect::from_min_size(rect.min + Vec2::new(8.0, 8.0), Vec2::splat(52.0));
            if pl.cover_url.is_some() {
                draw_cover_art(
                    ui,
                    cov_r,
                    11,
                    pl.cover_url.as_deref(),
                    None,
                    &pl.name,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );
            } else {
                let (c1, c2) = cover_gradient_colors(&pl.id);
                ui.painter()
                    .rect_filled(cov_r, CornerRadius::same(11), blend(c1, c2, 0.35));
                draw_icon(
                    ui.painter(),
                    cov_r.shrink(14.0),
                    Icon::Music,
                    with_alpha(Color32::WHITE, 210),
                );
            }

            if is_editing {
                let edit_r = Rect::from_min_max(
                    Pos2::new(cov_r.right() + 10.0, rect.center().y - 15.0),
                    Pos2::new(rect.right() - 40.0, rect.center().y + 15.0),
                );
                let mut eui = ui.new_child(egui::UiBuilder::new().max_rect(edit_r));
                let eresp = eui.add_sized(
                    edit_r.size(),
                    egui::TextEdit::singleline(&mut state.renaming_playlist_name)
                        .font(FontRole::Card.font_id()),
                );
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));

                let ok_r = Rect::from_center_size(
                    Pos2::new(rect.right() - 22.0, rect.center().y),
                    Vec2::splat(26.0),
                );
                let ok_resp = ui.interact(ok_r, Id::new("lib_ren_ok").with(&pl.id), Sense::click());
                draw_icon(
                    ui.painter(),
                    ok_r.shrink(5.5),
                    Icon::Check,
                    colors.accent,
                );

                if ok_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    || (eresp.lost_focus() && enter)
                {
                    let trimmed = state.renaming_playlist_name.trim().to_string();
                    if !trimmed.is_empty() && backend.rename_playlist(&pl.id, &trimmed).is_ok() {
                        if let Some(target) = state.playlists.iter_mut().find(|p| p.id == pl.id) {
                            target.name = trimmed;
                        }
                    }
                    state.renaming_playlist_id = None;
                } else if esc {
                    state.renaming_playlist_id = None;
                }
            } else {
                // 3 action icons on right: Share | Pencil Rename | Trash Delete
                let del_r = Rect::from_center_size(
                    Pos2::new(rect.right() - 20.0, rect.center().y),
                    Vec2::splat(26.0),
                );
                let pen_r = Rect::from_center_size(
                    Pos2::new(rect.right() - 48.0, rect.center().y),
                    Vec2::splat(26.0),
                );
                let shr_r = Rect::from_center_size(
                    Pos2::new(rect.right() - 76.0, rect.center().y),
                    Vec2::splat(26.0),
                );

                let shr_resp =
                    ui.interact(shr_r, Id::new("lib_pl_shr").with(&pl.id), Sense::click());
                let pen_resp =
                    ui.interact(pen_r, Id::new("lib_pl_pen").with(&pl.id), Sense::click());
                let del_resp =
                    ui.interact(del_r, Id::new("lib_pl_del").with(&pl.id), Sense::click());

                draw_icon(
                    ui.painter(),
                    shr_r.shrink(6.0),
                    Icon::Share,
                    if shr_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_muted
                    },
                );
                draw_pencil_icon(
                    ui.painter(),
                    pen_r.shrink(6.0),
                    if pen_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_muted
                    },
                );
                draw_icon(
                    ui.painter(),
                    del_r.shrink(6.0),
                    Icon::Trash,
                    if del_resp.hovered() {
                        colors.danger
                    } else {
                        colors.text_muted
                    },
                );

                let clip = Rect::from_min_max(
                    Pos2::new(cov_r.right() + 12.0, rect.top() + 8.0),
                    Pos2::new(shr_r.left() - 6.0, rect.bottom() - 8.0),
                );
                let p = ui.painter().with_clip_rect(clip);
                p.text(
                    Pos2::new(clip.left(), rect.top() + 24.0),
                    Align2::LEFT_CENTER,
                    &pl.name,
                    FontRole::Card.font_id(),
                    colors.text_primary,
                );
                p.text(
                    Pos2::new(clip.left(), rect.top() + 44.0),
                    Align2::LEFT_CENTER,
                    format_ru_tracks_count(pl.track_ids.len()),
                    FontRole::Caption.font_id(),
                    colors.text_secondary,
                );

                if shr_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Поделиться ссылкой")
                    .clicked()
                {
                    share_playlist = Some((pl.id.clone(), pl.name.clone()));
                } else if pen_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Переименовать")
                    .clicked()
                {
                    state.renaming_playlist_id = Some(pl.id.clone());
                    state.renaming_playlist_name = pl.name.clone();
                } else if del_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Удалить плейлист")
                    .clicked()
                {
                    delete_playlist_id = Some(pl.id.clone());
                } else if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    open_playlist_id = Some(pl.id.clone());
                }
            }
        }
    });

    if open_favorites {
        state.navigate(NavTab::Favorites, backend);
        return;
    }
    if let Some(pid) = open_playlist_id {
        state.navigate(NavTab::Playlist(pid), backend);
        return;
    }
    if let Some((pid, pname)) = share_playlist {
        let pl_tracks: Vec<TrackItem> = if let Some(cached) = state.playlist_tracks_cache.get(&pid)
        {
            cached.clone()
        } else {
            let conn = backend.db.lock().unwrap_or_else(|e| e.into_inner());
            crate::backend::db::get_playlist_tracks(&conn, &pid).unwrap_or_default()
        };
        state.share_playlist_to_clipboard(pname, pl_tracks, backend);
    }
    if let Some(pid) = delete_playlist_id {
        state.delete_playlist_with_undo(&pid, backend);
    }

    // ── «Локальные треки (N)» with `+40` pagination ──────────────────────────
    let local_tracks: Vec<TrackItem> = state
        .tracks
        .iter()
        .filter(|t| t.source_type == "local" || t.id.starts_with("local-"))
        .cloned()
        .collect();

    ui.add_space(26.0);

    if local_tracks.is_empty() {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 28))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    draw_icon(ui.painter(), ic_r, Icon::Folder, colors.text_muted);
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new("Локальных треков пока нет")
                            .font(FontId::new(16.0, egui::FontFamily::Name("semibold".into())))
                            .color(colors.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(FontRole::Caption.text(
                        "Нажмите «Папка» сверху, чтобы добавить музыку с компьютера (MP3, FLAC, OGG, WAV, M4A)",
                        colors.text_muted,
                    ));
                });
            });
    } else {
        let total = local_tracks.len();
        ui.horizontal(|ui| {
            ui.label(FontRole::Section.text(
                format!("Локальные треки ({})", total),
                colors.text_primary,
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if action_pill_button(
                    ui,
                    "lib_play_all_local",
                    "Слушать всё",
                    Some(Icon::Play),
                    false,
                    colors,
                )
                .clicked()
                {
                    if let Some(first) = local_tracks.first().cloned() {
                        state.is_wave_active = false;
                        state.play_track_in_queue(
                            first,
                            Some(local_tracks.clone()),
                            false,
                            backend,
                        );
                    }
                }
            });
        });
        ui.add_space(10.0);

        let limit = render_limit.min(total);
        let visible: Vec<_> = local_tracks[..limit].to_vec();
        render_track_list(ui, &visible, false, None, state, backend, images, colors);

        let remaining = total.saturating_sub(limit);
        if show_load_more_button(ui, remaining, colors) {
            render_limit += 40;
            ui.ctx().data_mut(|d| d.insert_temp(pag_lim_id, render_limit));
        }
    }
}
