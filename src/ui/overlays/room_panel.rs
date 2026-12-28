use egui::{Color32, CornerRadius, Id, Pos2, Rect, Sense, Vec2};

use crate::backend::rooms::RoomPermissions;
use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::Icon;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::widgets::{accent_button, icon_button};

pub fn show_room_panel(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let raw = ctx.animate_bool_with_time(
        Id::new("room_panel_anim"),
        state.active_overlay.is_room(),
        MotionSpec::BASE_SEC,
    );
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let screen = ctx.screen_rect();
    egui::Area::new(Id::new("room_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, (115.0 * anim) as u8),
            );
            if bg_resp.clicked() {
                state.close_all_overlays();
            }
        });

    let panel_w = 366.0;
    let x = screen.right() - (panel_w + 14.0) * anim;
    let panel_rect = Rect::from_min_max(
        Pos2::new(x, screen.top() + 44.0),
        Pos2::new(x + panel_w, screen.bottom() - 102.0),
    );

    egui::Area::new(Id::new("abyss_room_panel"))
        .order(egui::Order::Tooltip)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            let (card_r, _) = ui.allocate_exact_size(panel_rect.size(), Sense::hover());
            paint_glass_surface(
                ui.painter(),
                card_r,
                shaders,
                RadiusToken::Lg.px(),
                colors.bg_surface,
                BorderKind::Subtle.color(colors, 0.0),
                colors.specular_top,
                colors.accent,
                0.0,
            );

            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(18.0)));
            inner.horizontal(|ui| {
                ui.label(FontRole::Section.text("Комната прослушивания", colors.text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::Close,
                        28.0,
                        colors.text_secondary,
                        colors.bg_hover,
                        "Закрыть",
                    )
                    .clicked()
                    {
                        state.close_all_overlays();
                    }
                });
            });

            inner.add_space(12.0);

            if let Some(snap) = state.room_snapshot.clone() {
                egui::Frame::NONE
                    .fill(with_alpha(colors.accent, 24))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(12))
                    .show(&mut inner, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(FontRole::Card.text(&snap.name, colors.text_primary));
                                ui.label(FontRole::Caption.text(
                                    format!("Код: {}", snap.code),
                                    colors.accent,
                                ));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Копировать").clicked() {
                                    if let Ok(mut cb) = arboard::Clipboard::new() {
                                        let _ = cb.set_text(snap.code.clone());
                                        state.push_toast(
                                            ToastKind::Success,
                                            "Код комнаты скопирован",
                                        );
                                    }
                                }
                            });
                        });
                    });

                inner.add_space(8.0);
                inner.label(FontRole::Micro.text(
                    format!("Участники ({}):", snap.members.len()),
                    colors.text_muted,
                ));
                inner.horizontal_wrapped(|ui| {
                    for m in &snap.members {
                        let suffix = if m.is_host { " (Хост)" } else { "" };
                        ui.label(FontRole::Caption.text(
                            format!("• {}{}", m.display_name, suffix),
                            colors.text_secondary,
                        ));
                    }
                });

                if snap.is_host {
                    inner.add_space(8.0);
                    let mut perms = snap.permissions.clone();
                    let mut changed = false;
                    changed |= inner
                        .checkbox(&mut perms.allow_add_tracks, "Гости могут добавлять треки")
                        .changed();
                    changed |= inner
                        .checkbox(&mut perms.allow_playback_control, "Гости могут управлять паузой")
                        .changed();
                    if changed {
                        backend.room_update_permissions_async(snap.code.clone(), perms);
                    }
                }

                inner.add_space(10.0);
                inner.label(FontRole::Micro.text("Чат комнаты", colors.text_muted));
                let chat_h = (inner.available_height() - 88.0).max(120.0);
                ScrollKind::Modal
                    .area("room_chat_scroll")
                    .max_height(chat_h)
                    .stick_to_bottom(true)
                    .show(&mut inner, |ui| {
                        for msg in &snap.messages {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(FontRole::Caption.text(
                                    format!("{}:", msg.sender_name),
                                    colors.accent,
                                ));
                                ui.label(FontRole::Caption.text(&msg.text, colors.text_primary));
                            });
                        }
                    });

                inner.add_space(6.0);
                inner.horizontal(|ui| {
                    let resp = ui.add_sized(
                        Vec2::new(ui.available_width() - 78.0, 32.0),
                        egui::TextEdit::singleline(&mut state.room_chat_input)
                            .hint_text("Сообщение..."),
                    );
                    if (ui.button("Отпр.").clicked()
                        || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                        && !state.room_chat_input.trim().is_empty()
                    {
                        let txt = state.room_chat_input.trim().to_string();
                        state.room_chat_input.clear();
                        backend.room_send_message_async(
                            snap.code.clone(),
                            state.room_display_name.clone(),
                            txt,
                        );
                    }
                });

                inner.add_space(8.0);
                if inner
                    .button(
                        egui::RichText::new(if snap.is_host {
                            "Закрыть комнату"
                        } else {
                            "Выйти из комнаты"
                        })
                        .color(colors.danger),
                    )
                    .clicked()
                {
                    backend.room_leave_or_close_async(snap.code.clone(), snap.is_host);
                }
            } else {
                inner.label(FontRole::Micro.text("Ваше имя", colors.text_muted));
                inner.add_sized(
                    Vec2::new(inner.available_width(), 34.0),
                    egui::TextEdit::singleline(&mut state.room_display_name),
                );

                inner.add_space(14.0);
                inner.label(FontRole::Card.text("Создать комнату", colors.text_primary));
                inner.add_space(4.0);
                inner.add_sized(
                    Vec2::new(inner.available_width(), 34.0),
                    egui::TextEdit::singleline(&mut state.room_name_input)
                        .hint_text("Название комнаты"),
                );
                inner.add_space(8.0);
                if accent_button(&mut inner, "Создать комнату", Some(Icon::Room), colors).clicked()
                    && !state.room_loading
                {
                    state.room_loading = true;
                    backend.room_create_async(
                        state.room_name_input.clone(),
                        state.room_display_name.clone(),
                        RoomPermissions {
                            allow_add_tracks: true,
                            allow_reorder_delete: false,
                            allow_playback_control: false,
                        },
                        state.current_track.clone(),
                        state.playback.position_sec as f64,
                        state.playback.is_playing,
                    );
                }

                inner.add_space(20.0);
                inner.label(FontRole::Card.text("Присоединиться по коду", colors.text_primary));
                inner.add_space(6.0);
                inner.horizontal(|ui| {
                    ui.add_sized(
                        Vec2::new(190.0, 34.0),
                        egui::TextEdit::singleline(&mut state.room_code_input)
                            .hint_text("Код комнаты"),
                    );
                    if ui.button("Войти").clicked()
                        && !state.room_loading
                        && !state.room_code_input.trim().is_empty()
                    {
                        state.room_loading = true;
                        backend.room_join_async(
                            state.room_code_input.trim().to_string(),
                            state.room_display_name.clone(),
                        );
                    }
                });
            }
        });
}
