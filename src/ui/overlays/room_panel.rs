use egui::{Align, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::rooms::RoomPermissions;
use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::icon_button;

fn room_toggle_row(
    ui: &mut egui::Ui,
    id: Id,
    label: &str,
    value: &mut bool,
    colors: &AbyssColors,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    ui.painter().text(
        Pos2::new(r.left() + 4.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontRole::Caption.font_id(),
        colors.text_primary,
    );
    let sw_r = Rect::from_center_size(
        Pos2::new(r.right() - 22.0, r.center().y),
        Vec2::new(38.0, 20.0),
    );
    let sw_t = MotionSpec::animate_bool(ui, id, *value, MotionPreset::InteractivePress);
    ui.painter().rect_filled(
        sw_r,
        CornerRadius::same(10),
        blend(colors.bg_elevated, colors.accent, sw_t),
    );
    let knob_x = sw_r.left() + 10.0 + (sw_r.width() - 20.0) * sw_t;
    ui.painter()
        .circle_filled(Pos2::new(knob_x, sw_r.center().y), 7.5, Color32::WHITE);
    if resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        *value = !*value;
        true
    } else {
        false
    }
}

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
                Color32::from_rgba_unmultiplied(0, 0, 0, (130.0 * anim) as u8),
            );
            if bg_resp.clicked() {
                state.close_all_overlays();
            }
        });

    let panel_w = 376.0;
    let x = screen.right() - (panel_w + 14.0) * anim;
    let panel_rect = Rect::from_min_max(
        Pos2::new(x, screen.top() + 44.0),
        Pos2::new(x + panel_w, screen.bottom() - 102.0),
    );

    // Состояния вкладок (Создать / Войти и Очередь / Чат / Участники) + права создания
    let create_tab_id = Id::new("room_create_or_join_tab");
    let active_tab_id = Id::new("room_active_subtab");
    let perms_mem_id = Id::new("room_create_perms");

    let mut create_tab: u8 = ctx.data(|d| d.get_temp(create_tab_id)).unwrap_or(0);
    let mut active_tab: u8 = ctx.data(|d| d.get_temp(active_tab_id)).unwrap_or(1);
    let mut create_perms: (bool, bool, bool) = ctx
        .data(|d| d.get_temp(perms_mem_id))
        .unwrap_or((true, false, false));

    egui::Area::new(Id::new("abyss_room_panel"))
        .order(egui::Order::Tooltip)
        .fixed_pos(panel_rect.min)
        .show(ctx, |ui| {
            let (card_r, _) = ui.allocate_exact_size(panel_rect.size(), Sense::click());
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

            if let Some(snap) = state.room_snapshot.clone() {
                // ── ACTIVE ROOM (1:1 со скринами 7–9) ──
                inner.horizontal(|ui| {
                    let (av_r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    ui.painter()
                        .circle_filled(av_r.center(), 18.0, with_alpha(colors.accent, 36));
                    draw_icon(ui.painter(), av_r.shrink(9.0), Icon::Room, colors.accent);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(FontRole::Card.text(&snap.name, colors.text_primary));
                        let role = if snap.is_host { "Вы ведущий" } else { "Участник" };
                        ui.label(FontRole::Micro.text(
                            format!("{} • Код: {}", role, snap.code),
                            colors.text_secondary,
                        ));
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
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

                inner.add_space(10.0);

                // Карточка текущего трека в комнате
                if let Some(tr) = snap.current_track.clone().or_else(|| state.current_track.clone()) {
                    egui::Frame::NONE
                        .fill(colors.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, colors.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(12, 10))
                        .show(&mut inner, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(FontRole::Card.text(&tr.title, colors.text_primary));
                                    ui.label(FontRole::Micro.text(&tr.artist, colors.text_secondary));
                                });
                                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                    let (pr, presp) =
                                        ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                                    ui.painter()
                                        .circle_filled(pr.center(), 17.0, colors.contrast_btn_bg);
                                    draw_icon(
                                        ui.painter(),
                                        pr.shrink(9.0),
                                        if state.playback.is_playing {
                                            Icon::Pause
                                        } else {
                                            Icon::Play
                                        },
                                        colors.contrast_btn_fg,
                                    );
                                    if presp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        state.toggle_play_pause(backend);
                                    }
                                });
                            });
                        });
                    inner.add_space(10.0);
                }

                // Ряд: кол-во участников + «Пригласить» + «Завершить / Выйти»
                inner.horizontal(|ui| {
                    ui.label(FontRole::Caption.text(
                        format!("Участников: {}", snap.members.len()),
                        colors.text_secondary,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(if snap.is_host {
                                        "Завершить"
                                    } else {
                                        "Выйти"
                                    })
                                    .size(12.0)
                                    .color(colors.danger),
                                )
                                .fill(with_alpha(colors.danger, 22))
                                .stroke(Stroke::new(1.0_f32, with_alpha(colors.danger, 95)))
                                .corner_radius(CornerRadius::same(10))
                                .min_size(Vec2::new(86.0, 28.0)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            backend.room_leave_or_close_async(snap.code.clone(), snap.is_host);
                        }
                        if ui
                            .add(
                                egui::Button::new(FontRole::Micro.text("Пригласить", colors.text_primary))
                                    .fill(colors.bg_elevated)
                                    .stroke(Stroke::new(1.0_f32, colors.border))
                                    .corner_radius(CornerRadius::same(10))
                                    .min_size(Vec2::new(92.0, 28.0)),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                let _ = cb.set_text(snap.code.clone());
                                state.push_toast(
                                    ToastKind::Success,
                                    format!("Код комнаты {} скопирован", snap.code),
                                );
                            }
                        }
                    });
                });

                inner.add_space(10.0);

                // Сегментированные вкладки: Очередь | Чат | Участники
                egui::Frame::NONE
                    .fill(colors.bg_base)
                    .stroke(Stroke::new(1.0_f32, colors.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(3))
                    .show(&mut inner, |ui| {
                        let tab_w = (ui.available_width() - 8.0) / 3.0;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (idx, lbl) in [
                                (0u8, format!("Очередь ({})", snap.queue.len())),
                                (1u8, "Чат".to_string()),
                                (2u8, format!("Участники ({})", snap.members.len())),
                            ] {
                                let active = active_tab == idx;
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::new(tab_w, 28.0), Sense::click());
                                if active {
                                    ui.painter().rect_filled(
                                        r,
                                        CornerRadius::same(8),
                                        colors.bg_elevated,
                                    );
                                }
                                ui.painter().text(
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    lbl,
                                    FontRole::Micro.font_id(),
                                    if active { colors.text_primary } else { colors.text_muted },
                                );
                                if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    active_tab = idx;
                                    ctx.data_mut(|d| d.insert_temp(active_tab_id, active_tab));
                                }
                            }
                        });
                    });

                inner.add_space(10.0);

                match active_tab {
                    0 => {
                        // Очередь комнаты
                        if snap.queue.is_empty() {
                            inner.add_space(36.0);
                            inner.vertical_centered(|ui| {
                                ui.label(FontRole::Caption.text(
                                    "Очередь комнаты пока пуста.",
                                    colors.text_muted,
                                ));
                            });
                        } else {
                            let h = (inner.available_height() - 12.0).max(120.0);
                            ScrollKind::Modal
                                .area("room_queue_scroll")
                                .max_height(h)
                                .show(&mut inner, |ui| {
                                    for entry in &snap.queue {
                                        egui::Frame::NONE
                                            .fill(colors.bg_elevated)
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(egui::Margin::symmetric(10, 8))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.label(FontRole::Caption.text(
                                                    &entry.track.title,
                                                    colors.text_primary,
                                                ));
                                                ui.label(FontRole::Micro.text(
                                                    format!("{} • {}", entry.track.artist, entry.added_by),
                                                    colors.text_muted,
                                                ));
                                            });
                                        ui.add_space(4.0);
                                    }
                                });
                        }
                    }
                    2 => {
                        // Участники + настройки прав для ведущего
                        for m in &snap.members {
                            egui::Frame::NONE
                                .fill(colors.bg_elevated)
                                .stroke(Stroke::new(1.0_f32, colors.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(egui::Margin::symmetric(12, 8))
                                .show(&mut inner, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (av, _) =
                                            ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                                        ui.painter().circle_filled(av.center(), 14.0, colors.accent);
                                        let initials: String = m
                                            .display_name
                                            .chars()
                                            .take(2)
                                            .collect::<String>()
                                            .to_uppercase();
                                        ui.painter().text(
                                            av.center(),
                                            Align2::CENTER_CENTER,
                                            initials,
                                            FontId::new(10.5, egui::FontFamily::Name("bold".into())),
                                            colors.accent_on,
                                        );
                                        ui.vertical(|ui| {
                                            ui.label(FontRole::Caption.text(
                                                &m.display_name,
                                                colors.text_primary,
                                            ));
                                            ui.label(FontRole::Micro.text(
                                                if m.is_host {
                                                    "Ведущий комнаты"
                                                } else {
                                                    "Участник"
                                                },
                                                colors.text_muted,
                                            ));
                                        });
                                    });
                                });
                            inner.add_space(6.0);
                        }
                        if snap.is_host {
                            inner.add_space(10.0);
                            inner.label(FontRole::Micro.text("Что могут гости", colors.text_muted));
                            inner.add_space(4.0);
                            let mut perms = snap.permissions.clone();
                            let mut changed = false;
                            changed |= room_toggle_row(
                                &mut inner,
                                Id::new("rm_p_add"),
                                "Добавлять треки",
                                &mut perms.allow_add_tracks,
                                colors,
                            );
                            changed |= room_toggle_row(
                                &mut inner,
                                Id::new("rm_p_reord"),
                                "Менять порядок и удалять",
                                &mut perms.allow_reorder_delete,
                                colors,
                            );
                            changed |= room_toggle_row(
                                &mut inner,
                                Id::new("rm_p_play"),
                                "Управлять плеером",
                                &mut perms.allow_playback_control,
                                colors,
                            );
                            if changed {
                                backend.room_update_permissions_async(snap.code.clone(), perms);
                            }
                        }
                    }
                    _ => {
                        // Чат комнаты
                        let chat_h = (inner.available_height() - 48.0).max(120.0);
                        ScrollKind::Modal
                            .area("room_chat_scroll")
                            .max_height(chat_h)
                            .stick_to_bottom(true)
                            .show(&mut inner, |ui| {
                                if snap.messages.is_empty() {
                                    ui.add_space(28.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(FontRole::Caption.text(
                                            "Напишите первое сообщение участникам комнаты",
                                            colors.text_muted,
                                        ));
                                    });
                                } else {
                                    for msg in &snap.messages {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(FontRole::Caption.text(
                                                format!("{}:", msg.sender_name),
                                                colors.accent,
                                            ));
                                            ui.label(FontRole::Caption.text(
                                                &msg.text,
                                                colors.text_primary,
                                            ));
                                        });
                                        ui.add_space(4.0);
                                    }
                                }
                            });

                        inner.add_space(8.0);
                        inner.horizontal(|ui| {
                            let resp = ui.add_sized(
                                Vec2::new((ui.available_width() - 44.0).max(120.0), 36.0),
                                egui::TextEdit::singleline(&mut state.room_chat_input)
                                    .vertical_align(Align::Center)
                                    .margin(egui::Margin::symmetric(12, 8))
                                    .hint_text("Написать в чат..."),
                            );
                            let (send_r, send_resp) =
                                ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                            ui.painter().rect_filled(
                                send_r,
                                CornerRadius::same(10),
                                colors.accent,
                            );
                            // Официальная Lucide SVG-иконка отправки (resvg, 1-в-1 как в старой версии!)
                            draw_icon(
                                ui.painter(),
                                send_r.shrink(9.0),
                                Icon::Send,
                                colors.accent_on,
                            );
                            let send_clicked = send_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked();
                            if (send_clicked
                                || (resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                                && !state.room_chat_input.trim().is_empty()
                            {
                                let txt = state.room_chat_input.trim().to_string();
                                state.room_chat_input.clear();
                                // Мгновенное оптимистичное добавление в чат (0 мс задержки!)
                                if let Some(ref mut live_snap) = state.room_snapshot {
                                    live_snap.messages.push(
                                        crate::backend::rooms::RoomChatMessage {
                                            id: crate::backend::db::now_unix_ms(),
                                            sender_uid: live_snap.my_uid.clone(),
                                            sender_name: state.room_display_name.clone(),
                                            text: txt.clone(),
                                            created_at: String::new(),
                                        },
                                    );
                                }
                                backend.room_send_message_async(
                                    snap.code.clone(),
                                    state.room_display_name.clone(),
                                    txt,
                                );
                            }
                        });
                    }
                }
            } else {
                // ── CREATE / JOIN ROOM (1:1 со скрином 6) ──
                inner.horizontal(|ui| {
                    let (av_r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    ui.painter()
                        .circle_filled(av_r.center(), 18.0, with_alpha(colors.accent, 36));
                    draw_icon(ui.painter(), av_r.shrink(9.0), Icon::Room, colors.accent);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(FontRole::Card.text("Новая комната", colors.text_primary));
                        ui.label(FontRole::Micro.text(
                            "Слушайте музыку вместе в реальном времени",
                            colors.text_muted,
                        ));
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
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

                // Сегментированный переключатель «Создать комнату | Войти по коду»
                egui::Frame::NONE
                    .fill(colors.bg_base)
                    .stroke(Stroke::new(1.0_f32, colors.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(3))
                    .show(&mut inner, |ui| {
                        let tw = (ui.available_width() - 4.0) * 0.5;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (idx, lbl) in [(0u8, "Создать комнату"), (1u8, "Войти по коду")] {
                                let active = create_tab == idx;
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::new(tw, 30.0), Sense::click());
                                if active {
                                    ui.painter().rect_filled(
                                        r,
                                        CornerRadius::same(8),
                                        colors.bg_elevated,
                                    );
                                }
                                ui.painter().text(
                                    r.center(),
                                    Align2::CENTER_CENTER,
                                    lbl,
                                    FontRole::Caption.font_id(),
                                    if active { colors.text_primary } else { colors.text_muted },
                                );
                                if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    create_tab = idx;
                                    ctx.data_mut(|d| d.insert_temp(create_tab_id, create_tab));
                                }
                            }
                        });
                    });

                inner.add_space(14.0);

                if create_tab == 0 {
                    if let Some(ref tr) = state.current_track {
                        inner.label(FontRole::Micro.text("Первый трек", colors.text_muted));
                        inner.add_space(4.0);
                        egui::Frame::NONE
                            .fill(colors.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, colors.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(12, 8))
                            .show(&mut inner, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(FontRole::Caption.text(&tr.title, colors.text_primary));
                                ui.label(FontRole::Micro.text(&tr.artist, colors.text_secondary));
                            });
                        inner.add_space(12.0);
                    }

                    inner.label(FontRole::Micro.text("Название комнаты", colors.text_muted));
                    inner.add_space(4.0);
                    inner.add_sized(
                        Vec2::new(inner.available_width(), 36.0),
                        egui::TextEdit::singleline(&mut state.room_name_input)
                            .vertical_align(Align::Center)
                            .margin(egui::Margin::symmetric(12, 8))
                            .hint_text("для двоих"),
                    );

                    inner.add_space(10.0);
                    inner.label(FontRole::Micro.text("Ваше имя", colors.text_muted));
                    inner.add_space(4.0);
                    inner.add_sized(
                        Vec2::new(inner.available_width(), 36.0),
                        egui::TextEdit::singleline(&mut state.room_display_name)
                            .vertical_align(Align::Center)
                            .margin(egui::Margin::symmetric(12, 8)),
                    );

                    inner.add_space(12.0);
                    inner.label(FontRole::Micro.text("Что могут гости", colors.text_muted));
                    inner.add_space(4.0);
                    egui::Frame::NONE
                        .fill(colors.bg_base)
                        .stroke(Stroke::new(1.0_f32, colors.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(&mut inner, |ui| {
                            ui.set_width(ui.available_width());
                            let mut changed = false;
                            changed |= room_toggle_row(
                                ui,
                                Id::new("rc_add"),
                                "Добавлять треки",
                                &mut create_perms.0,
                                colors,
                            );
                            changed |= room_toggle_row(
                                ui,
                                Id::new("rc_reord"),
                                "Менять порядок и удалять",
                                &mut create_perms.1,
                                colors,
                            );
                            changed |= room_toggle_row(
                                ui,
                                Id::new("rc_play"),
                                "Управлять плеером",
                                &mut create_perms.2,
                                colors,
                            );
                            if changed {
                                ctx.data_mut(|d| d.insert_temp(perms_mem_id, create_perms));
                            }
                        });

                    inner.with_layout(egui::Layout::bottom_up(Align::Center), |ui| {
                        let (btn_r, btn_resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 42.0),
                            Sense::click(),
                        );
                        ui.painter().rect_filled(
                            btn_r,
                            CornerRadius::same(12),
                            colors.contrast_btn_bg,
                        );
                        ui.painter().text(
                            btn_r.center(),
                            Align2::CENTER_CENTER,
                            if state.room_loading {
                                "Создание..."
                            } else {
                                "Создать комнату"
                            },
                            FontRole::Card.font_id(),
                            colors.contrast_btn_fg,
                        );
                        if btn_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && !state.room_loading
                        {
                            state.room_loading = true;
                            let name = if state.room_name_input.trim().is_empty() {
                                "Комната Abyss".to_string()
                            } else {
                                state.room_name_input.trim().to_string()
                            };
                            backend.room_create_async(
                                name,
                                state.room_display_name.clone(),
                                RoomPermissions {
                                    allow_add_tracks: create_perms.0,
                                    allow_reorder_delete: create_perms.1,
                                    allow_playback_control: create_perms.2,
                                },
                                state.current_track.clone(),
                                state.playback.position_sec as f64,
                                state.playback.is_playing,
                            );
                        }
                    });
                } else {
                    inner.label(FontRole::Micro.text("Ваше имя", colors.text_muted));
                    inner.add_space(4.0);
                    inner.add_sized(
                        Vec2::new(inner.available_width(), 36.0),
                        egui::TextEdit::singleline(&mut state.room_display_name)
                            .vertical_align(Align::Center)
                            .margin(egui::Margin::symmetric(12, 8)),
                    );

                    inner.add_space(12.0);
                    inner.label(FontRole::Micro.text("Код комнаты", colors.text_muted));
                    inner.add_space(4.0);
                    inner.add_sized(
                        Vec2::new(inner.available_width(), 36.0),
                        egui::TextEdit::singleline(&mut state.room_code_input)
                            .vertical_align(Align::Center)
                            .margin(egui::Margin::symmetric(12, 8))
                            .hint_text("Например: 4XPGYU"),
                    );

                    inner.with_layout(egui::Layout::bottom_up(Align::Center), |ui| {
                        let can_join = !state.room_loading && !state.room_code_input.trim().is_empty();
                        let (btn_r, btn_resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 42.0),
                            Sense::click(),
                        );
                        ui.painter().rect_filled(
                            btn_r,
                            CornerRadius::same(12),
                            if can_join {
                                colors.contrast_btn_bg
                            } else {
                                colors.bg_elevated
                            },
                        );
                        ui.painter().text(
                            btn_r.center(),
                            Align2::CENTER_CENTER,
                            if state.room_loading {
                                "Подключение..."
                            } else {
                                "Войти в комнату"
                            },
                            FontRole::Card.font_id(),
                            if can_join {
                                colors.contrast_btn_fg
                            } else {
                                colors.text_muted
                            },
                        );
                        if btn_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && can_join
                        {
                            state.room_loading = true;
                            backend.room_join_async(
                                state.room_code_input.trim().to_string(),
                                state.room_display_name.clone(),
                            );
                        }
                    });
                }
            }
        });
}
