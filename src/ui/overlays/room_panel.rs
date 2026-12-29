use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::rooms::{RoomPermissions, RoomQueueEntry};
use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::{accent_button, icon_button};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RoomTab {
    Queue,
    Chat,
    Members,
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
    let top_y = screen.top() + 34.0;
    egui::Area::new(Id::new("room_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(screen.left(), top_y))
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(
                Vec2::new(screen.width(), (screen.height() - 34.0).max(100.0)),
                Sense::click(),
            );
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, (115.0 * anim) as u8),
            );
            if bg_resp.clicked() {
                state.close_all_overlays();
            }
        });

    let panel_w = 372.0;
    let x = screen.right() - (panel_w + 14.0) * anim;
    let panel_rect = Rect::from_min_max(
        Pos2::new(x, top_y + 10.0),
        Pos2::new(x + panel_w, screen.bottom() - 102.0),
    );

    let tab_id = Id::new("room_active_tab");
    let mut active_tab = ctx
        .data_mut(|d| d.get_temp::<RoomTab>(tab_id))
        .unwrap_or(RoomTab::Queue);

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

            inner.add_space(10.0);

            if let Some(snap) = state.room_snapshot.clone() {
                // Room header card with code + copy
                egui::Frame::NONE
                    .fill(with_alpha(colors.accent, 22))
                    .stroke(Stroke::new(1.0_f32, with_alpha(colors.accent, 60)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(12))
                    .show(&mut inner, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(FontRole::Card.text(&snap.name, colors.text_primary));
                                ui.label(FontRole::Caption.text(
                                    format!("Код: {} • {} участн.", snap.code, snap.members.len()),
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

                // Live Now Playing sync strip inside room
                if let Some(ref cur) = snap.current_track {
                    egui::Frame::NONE
                        .fill(colors.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, colors.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(&mut inner, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 44.0).max(120.0));
                                    ui.label(FontRole::Micro.text(
                                        if snap.is_playing {
                                            "СЕЙЧАС ИГРАЕТ В КОМНАТЕ"
                                        } else {
                                            "НА ПАУЗЕ В КОМНАТЕ"
                                        },
                                        colors.accent,
                                    ));
                                    ui.label(FontRole::Caption.text(
                                        format!("{} — {}", cur.title, cur.artist),
                                        colors.text_primary,
                                    ));
                                });
                                if snap.is_host || snap.permissions.allow_playback_control {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if icon_button(
                                                ui,
                                                if state.playback.is_playing {
                                                    Icon::Pause
                                                } else {
                                                    Icon::Play
                                                },
                                                30.0,
                                                colors.accent,
                                                colors.bg_hover,
                                                "Пауза / Воспроизведение",
                                            )
                                            .clicked()
                                            {
                                                state.toggle_play_pause(backend);
                                            }
                                        },
                                    );
                                }
                            });
                        });
                    inner.add_space(8.0);
                }

                // Segmented 3-tab bar: Очередь | Чат | Участники
                let seg_w = inner.available_width();
                let (seg_r, _) = inner.allocate_exact_size(Vec2::new(seg_w, 34.0), Sense::hover());
                inner
                    .painter()
                    .rect_filled(seg_r, CornerRadius::same(10), colors.bg_base);
                let tab_w = (seg_w - 6.0) / 3.0;
                for (i, (tab, lbl)) in [
                    (RoomTab::Queue, format!("Очередь ({})", snap.queue.len())),
                    (RoomTab::Chat, format!("Чат ({})", snap.messages.len())),
                    (RoomTab::Members, format!("Люди ({})", snap.members.len())),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = Rect::from_min_size(
                        Pos2::new(seg_r.left() + 3.0 + i as f32 * tab_w, seg_r.top() + 3.0),
                        Vec2::new(tab_w, 28.0),
                    );
                    let resp = inner.interact(r, Id::new("rm_tab").with(i), Sense::click());
                    let is_act = active_tab == tab;
                    if is_act {
                        inner
                            .painter()
                            .rect_filled(r, CornerRadius::same(8), colors.bg_elevated);
                    }
                    inner.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        lbl,
                        FontId::new(11.5, egui::FontFamily::Name("semibold".into())),
                        if is_act {
                            colors.text_primary
                        } else {
                            colors.text_muted
                        },
                    );
                    if resp.clicked() {
                        active_tab = tab;
                    }
                }

                inner.add_space(8.0);

                match active_tab {
                    RoomTab::Queue => {
                        if (snap.is_host || snap.permissions.allow_add_tracks)
                            && state.current_track.is_some()
                        {
                            if ui_room_btn(
                                &mut inner,
                                "rm_add_cur",
                                "+ Добавить текущий трек в очередь",
                                colors,
                            ) {
                                if let Some(cur) = state.current_track.clone() {
                                    let mut q = snap.queue.clone();
                                    q.push(RoomQueueEntry {
                                        id: format!("rq-{}", crate::backend::db::now_unix_ms()),
                                        track: cur,
                                        added_by: state.room_display_name.clone(),
                                        added_by_uid: snap.my_uid.clone(),
                                        added_at: crate::backend::db::now_unix_ms() as i64,
                                    });
                                    backend.room_update_queue_async(snap.code.clone(), q);
                                }
                            }
                            inner.add_space(6.0);
                        }

                        let q_h = (inner.available_height() - 48.0).max(120.0);
                        ScrollKind::Modal
                            .area("room_queue_scroll")
                            .max_height(q_h)
                            .show(&mut inner, |ui| {
                                if snap.queue.is_empty() {
                                    ui.add_space(16.0);
                                    ui.label(FontRole::Caption.text(
                                        "Общая очередь пуста. Добавьте трек выше!",
                                        colors.text_muted,
                                    ));
                                } else {
                                    let can_edit =
                                        snap.is_host || snap.permissions.allow_reorder_delete;
                                    for (idx, entry) in snap.queue.iter().enumerate() {
                                        let (r, resp) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 44.0),
                                            Sense::click(),
                                        );
                                        if resp.hovered() {
                                            ui.painter().rect_filled(
                                                r,
                                                CornerRadius::same(8),
                                                colors.bg_hover,
                                            );
                                        }
                                        let clip = Rect::from_min_max(
                                            Pos2::new(r.left() + 8.0, r.top() + 4.0),
                                            Pos2::new(r.right() - 36.0, r.bottom() - 4.0),
                                        );
                                        let p = ui.painter().with_clip_rect(clip);
                                        p.text(
                                            Pos2::new(clip.left(), r.top() + 15.0),
                                            Align2::LEFT_CENTER,
                                            &entry.track.title,
                                            FontRole::Caption.font_id(),
                                            colors.text_primary,
                                        );
                                        p.text(
                                            Pos2::new(clip.left(), r.top() + 31.0),
                                            Align2::LEFT_CENTER,
                                            format!(
                                                "{} • от {}",
                                                entry.track.artist, entry.added_by
                                            ),
                                            FontRole::Micro.font_id(),
                                            colors.text_muted,
                                        );
                                        if can_edit {
                                            let del_r = Rect::from_center_size(
                                                Pos2::new(r.right() - 16.0, r.center().y),
                                                Vec2::splat(24.0),
                                            );
                                            let del_resp = ui.interact(
                                                del_r,
                                                Id::new("rq_del").with(&entry.id),
                                                Sense::click(),
                                            );
                                            draw_icon(
                                                ui.painter(),
                                                del_r.shrink(5.0),
                                                Icon::Trash,
                                                if del_resp.hovered() {
                                                    colors.danger
                                                } else {
                                                    colors.text_muted
                                                },
                                            );
                                            if del_resp.clicked() {
                                                let mut q = snap.queue.clone();
                                                q.remove(idx);
                                                backend
                                                    .room_update_queue_async(snap.code.clone(), q);
                                                break;
                                            }
                                        }
                                        if resp.clicked()
                                            && (snap.is_host
                                                || snap.permissions.allow_playback_control)
                                        {
                                            state.play_track_in_queue(
                                                entry.track.clone(),
                                                None,
                                                false,
                                                backend,
                                            );
                                        }
                                    }
                                }
                            });
                    }

                    RoomTab::Chat => {
                        let chat_h = (inner.available_height() - 88.0).max(120.0);
                        ScrollKind::Modal
                            .area("room_chat_scroll")
                            .max_height(chat_h)
                            .stick_to_bottom(true)
                            .show(&mut inner, |ui| {
                                if snap.messages.is_empty() {
                                    ui.add_space(16.0);
                                    ui.label(FontRole::Caption.text(
                                        "Сообщений пока нет. Напишите что-нибудь!",
                                        colors.text_muted,
                                    ));
                                }
                                for msg in &snap.messages {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(FontRole::Caption.text(
                                            format!("{}:", msg.sender_name),
                                            colors.accent,
                                        ));
                                        ui.label(
                                            FontRole::Caption.text(&msg.text, colors.text_primary),
                                        );
                                    });
                                    ui.add_space(2.0);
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
                                || (resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))))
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
                    }

                    RoomTab::Members => {
                        let mem_h = (inner.available_height() - 48.0).max(120.0);
                        ScrollKind::Modal
                            .area("room_members_scroll")
                            .max_height(mem_h)
                            .show(&mut inner, |ui| {
                                for m in &snap.members {
                                    let suffix = if m.is_host { " (Хост)" } else { "" };
                                    ui.label(FontRole::Caption.text(
                                        format!("• {}{}", m.display_name, suffix),
                                        if m.is_host {
                                            colors.accent
                                        } else {
                                            colors.text_primary
                                        },
                                    ));
                                    ui.add_space(4.0);
                                }

                                if snap.is_host {
                                    ui.add_space(12.0);
                                    ui.label(
                                        FontRole::Micro.text("Права гостей", colors.text_muted),
                                    );
                                    ui.add_space(4.0);
                                    let mut perms = snap.permissions.clone();
                                    let mut changed = false;
                                    changed |= ui
                                        .checkbox(
                                            &mut perms.allow_add_tracks,
                                            "Гости могут добавлять треки",
                                        )
                                        .changed();
                                    changed |= ui
                                        .checkbox(
                                            &mut perms.allow_reorder_delete,
                                            "Гости могут редактировать очередь",
                                        )
                                        .changed();
                                    changed |= ui
                                        .checkbox(
                                            &mut perms.allow_playback_control,
                                            "Гости могут управлять паузой",
                                        )
                                        .changed();
                                    if changed {
                                        backend
                                            .room_update_permissions_async(snap.code.clone(), perms);
                                    }
                                }
                            });
                    }
                }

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
                    let room_title = if state.room_name_input.trim().is_empty() {
                        "Комната Abyss".to_string()
                    } else {
                        state.room_name_input.trim().to_string()
                    };
                    let disp = if state.room_display_name.trim().is_empty() {
                        "Слушатель".to_string()
                    } else {
                        state.room_display_name.trim().to_string()
                    };
                    backend.room_create_async(
                        room_title,
                        disp,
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
                        Vec2::new(196.0, 34.0),
                        egui::TextEdit::singleline(&mut state.room_code_input)
                            .hint_text("Код комнаты"),
                    );
                    if ui.button("Войти").clicked()
                        && !state.room_loading
                        && !state.room_code_input.trim().is_empty()
                    {
                        state.room_loading = true;
                        let disp = if state.room_display_name.trim().is_empty() {
                            "Слушатель".to_string()
                        } else {
                            state.room_display_name.trim().to_string()
                        };
                        backend.room_join_async(state.room_code_input.trim().to_string(), disp);
                    }
                });

                if state.room_loading {
                    inner.add_space(10.0);
                    inner.label(FontRole::Caption.text("Подключение к комнате...", colors.accent));
                }
            }
        });

    ctx.data_mut(|d| d.insert_temp(tab_id, active_tab));
}

fn ui_room_btn(ui: &mut egui::Ui, id: &str, label: &str, colors: &AbyssColors) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
    let bg = if resp.hovered() {
        blend(colors.bg_elevated, colors.accent, 0.16)
    } else {
        colors.bg_elevated
    };
    ui.painter().rect_filled(r, CornerRadius::same(8), bg);
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, colors.border),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(12.0, egui::FontFamily::Name("semibold".into())),
        colors.text_primary,
    );
    resp.clicked()
}
