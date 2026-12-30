use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{ActiveOverlay, AppState};
use crate::ui::design_system::{
    font_semibold, BorderKind, FontRole, MotionSpec, RadiusToken, ScrollKind,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::widgets::icon_button;

enum PickerAction {
    Create(String),
    AddToExisting { id: String, name: String, already_in: bool },
}

/// Frameless GPU Glass Playlist Picker Modal
pub fn show_playlist_picker(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let is_open = matches!(state.active_overlay, ActiveOverlay::PlaylistPicker(_));
    let cache_id = Id::new("pl_picker_last_track");
    if let ActiveOverlay::PlaylistPicker(ref t) = state.active_overlay {
        ctx.data_mut(|d| d.insert_temp(cache_id, t.clone()));
    }

    let raw = ctx.animate_bool_with_time(Id::new("pl_picker_anim"), is_open, MotionSpec::BASE_SEC);
    if raw > 0.001 && raw < 0.999 {
        ctx.request_repaint();
    }
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let Some(track) = (match &state.active_overlay {
        ActiveOverlay::PlaylistPicker(t) => Some(t.clone()),
        _ => ctx.data_mut(|d| d.get_temp::<TrackItem>(cache_id)),
    }) else {
        return;
    };

    let screen = ctx.screen_rect();
    let top_y = screen.top() + 34.0;
    let backdrop_size = Vec2::new(screen.width(), (screen.height() - 34.0).max(100.0));
    let card_size = Vec2::new(
        380.0_f32.min(screen.width() - 32.0),
        360.0_f32.min((screen.height() - 56.0).max(220.0)),
    );
    let card_pos = Pos2::new(
        screen.center().x - card_size.x * 0.5,
        top_y + ((backdrop_size.y - card_size.y) * 0.5).max(8.0) + (1.0 - anim) * 12.0,
    );
    let card_r = Rect::from_min_size(card_pos, card_size);
    let mut done = false;
    let mut action: Option<PickerAction> = None;

    egui::Area::new(Id::new("abyss_playlist_picker_overlay"))
        .order(egui::Order::Foreground)
        .constrain(false)
        .fade_in(false)
        .fixed_pos(Pos2::new(screen.left(), top_y))
        .default_size(backdrop_size)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(backdrop_size, Sense::click());
            let dim_a = if colors.is_light { 90.0 } else { 150.0 };
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(10, 12, 18, (dim_a * anim).round() as u8),
            );

            let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(card_r));
            card_ui.multiply_opacity(anim);
            card_ui.painter().rect_filled(
                card_r.translate(Vec2::new(0.0, 10.0)).expand(2.0),
                RadiusToken::Xl.corner(),
                Color32::from_rgba_unmultiplied(0, 0, 0, if colors.is_light { 28 } else { 110 }),
            );
            paint_glass_surface(
                card_ui.painter(),
                card_r,
                shaders,
                RadiusToken::Xl.px(),
                colors.bg_surface,
                BorderKind::Subtle.color(colors, 0.0),
                colors.specular_top,
                colors.accent,
                0.0,
            );

            let mut inner = card_ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(20.0)));
            inner.horizontal(|ui| {
                ui.label(FontRole::Section.text("Добавить в плейлист", colors.text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::Close,
                        26.0,
                        colors.text_secondary,
                        colors.bg_hover,
                        "Закрыть",
                    )
                    .clicked()
                    {
                        done = true;
                    }
                });
            });
            let meta_w = inner.available_width();
            let (meta_r, _) = inner.allocate_exact_size(Vec2::new(meta_w, 18.0), Sense::hover());
            inner.painter().with_clip_rect(meta_r).text(
                Pos2::new(meta_r.left(), meta_r.center().y),
                Align2::LEFT_CENTER,
                format!("{} — {}", track.artist, track.title),
                FontRole::Caption.font_id(),
                colors.text_muted,
            );
            inner.add_space(10.0);

            inner.horizontal(|ui| {
                let input_w = (ui.available_width() - 92.0).max(110.0);
                let input_resp = ui.add_sized(
                    Vec2::new(input_w, 32.0),
                    egui::TextEdit::singleline(&mut state.playlist_picker_new_name)
                        .hint_text("Новый плейлист..."),
                );
                let can_create = !state.playlist_picker_new_name.trim().is_empty();
                let (cr, cresp) = ui.allocate_exact_size(
                    Vec2::new(84.0, 32.0),
                    if can_create {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                ui.painter().rect_filled(
                    cr,
                    CornerRadius::same(9),
                    if can_create {
                        colors.accent
                    } else {
                        with_alpha(colors.bg_elevated, 140)
                    },
                );
                ui.painter().text(
                    cr.center(),
                    Align2::CENTER_CENTER,
                    "Создать",
                    FontId::new(12.0, font_semibold()),
                    if can_create {
                        colors.accent_on
                    } else {
                        colors.text_muted
                    },
                );
                let btn_clicked = can_create
                    && cresp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked();
                let enter_submit = can_create
                    && input_resp.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if btn_clicked || enter_submit {
                    action = Some(PickerAction::Create(
                        state.playlist_picker_new_name.trim().to_string(),
                    ));
                }
            });

            inner.add_space(10.0);

            let list_h = (card_size.y - 156.0).max(100.0);
            ScrollKind::Modal
                .area("pl_picker_scroll")
                .max_height(list_h)
                .auto_shrink([false, false])
                .show(&mut inner, |ui| {
                    if state.playlists.is_empty() {
                        ui.add_space(28.0);
                        ui.vertical_centered(|ui| {
                            ui.label(FontRole::Caption.text(
                                "Плейлистов пока нет",
                                colors.text_secondary,
                            ));
                            ui.add_space(2.0);
                            ui.label(FontRole::Micro.text(
                                "Создайте первый плейлист выше",
                                colors.text_muted,
                            ));
                        });
                    } else {
                        for pl in &state.playlists {
                            let already_in = pl.track_ids.iter().any(|id| id == &track.id);
                            let (r, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 36.0),
                                Sense::click(),
                            );
                            if resp.hovered() {
                                ui.painter().rect_filled(
                                    r,
                                    CornerRadius::same(9),
                                    colors.bg_hover,
                                );
                            } else if already_in {
                                ui.painter().rect_filled(
                                    r,
                                    CornerRadius::same(9),
                                    with_alpha(colors.accent, 20),
                                );
                            }
                            if already_in {
                                ui.painter().rect_stroke(
                                    r,
                                    CornerRadius::same(9),
                                    Stroke::new(1.0_f32, with_alpha(colors.accent, 65)),
                                    egui::StrokeKind::Inside,
                                );
                            }

                            let text_clip = Rect::from_min_max(
                                Pos2::new(r.left() + 10.0, r.top()),
                                Pos2::new(r.right() - if already_in { 34.0 } else { 10.0 }, r.bottom()),
                            );
                            ui.painter().with_clip_rect(text_clip).text(
                                Pos2::new(text_clip.left(), r.center().y),
                                Align2::LEFT_CENTER,
                                format!("{} ({})", pl.name, pl.track_ids.len()),
                                FontRole::Caption.font_id(),
                                if already_in {
                                    colors.accent
                                } else {
                                    colors.text_primary
                                },
                            );

                            if already_in {
                                draw_icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        Pos2::new(r.right() - 18.0, r.center().y),
                                        Vec2::splat(15.0),
                                    ),
                                    Icon::Check,
                                    colors.accent,
                                );
                            }

                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                action = Some(PickerAction::AddToExisting {
                                    id: pl.id.clone(),
                                    name: pl.name.clone(),
                                    already_in,
                                });
                            }
                            ui.add_space(2.0);
                        }
                    }
                });

            if bg_resp.clicked() {
                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                    if !card_r.contains(pos) {
                        done = true;
                    }
                }
            }
        });

    match action {
        Some(PickerAction::Create(name)) => {
            let id = format!("pl-{}", crate::backend::db::now_unix_ms());
            match backend.create_playlist(&id, &name) {
                Ok(mut pl) => match backend.add_track_to_playlist(&id, &track) {
                    Ok(()) => {
                        pl.track_ids.push(track.id.clone());
                        state.playlists.push(pl);
                        state
                            .playlist_tracks_cache
                            .insert(id, vec![track.clone()]);
                        state.playlist_picker_new_name.clear();
                        state.push_toast(ToastKind::Success, format!("Добавлено в «{}»", name));
                        done = true;
                    }
                    Err(e) => {
                        state.playlists.push(pl);
                        state.push_toast(
                            ToastKind::Error,
                            format!("Плейлист создан, но трек не добавлен: {}", e),
                        );
                    }
                },
                Err(e) => {
                    state.push_toast(
                        ToastKind::Error,
                        format!("Не удалось создать плейлист: {}", e),
                    );
                }
            }
        }
        Some(PickerAction::AddToExisting {
            id,
            name,
            already_in,
        }) => {
            if already_in {
                state.push_toast(ToastKind::Info, format!("Трек уже есть в «{}»", name));
                done = true;
            } else {
                match backend.add_track_to_playlist(&id, &track) {
                    Ok(()) => {
                        if let Some(p) = state.playlists.iter_mut().find(|p| p.id == id) {
                            if !p.track_ids.contains(&track.id) {
                                p.track_ids.push(track.id.clone());
                            }
                        }
                        if let Some(cached) = state.playlist_tracks_cache.get_mut(&id) {
                            if !cached.iter().any(|t| t.id == track.id) {
                                cached.push(track.clone());
                            }
                        }
                        state.push_toast(ToastKind::Success, format!("Добавлено в «{}»", name));
                        done = true;
                    }
                    Err(e) => {
                        state.push_toast(
                            ToastKind::Error,
                            format!("Не удалось добавить в плейлист: {}", e),
                        );
                    }
                }
            }
        }
        None => {}
    }

    if done {
        state.close_all_overlays();
    }
}
