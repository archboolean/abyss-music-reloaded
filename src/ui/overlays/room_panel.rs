use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::rooms::{RoomPermissions, RoomQueueEntry};
use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::{draw_icon, draw_track_source_badge, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::{draw_cover_art, icon_button};

#[derive(Clone, Copy, PartialEq, Eq)]
enum RoomTab {
    Queue,
    Chat,
    Members,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SetupMode {
    Create,
    Join,
}

#[derive(Clone, Copy)]
struct SetupUiState {
    mode: SetupMode,
    allow_add_tracks: bool,
    allow_reorder_delete: bool,
    allow_playback_control: bool,
}

impl Default for SetupUiState {
    fn default() -> Self {
        Self {
            mode: SetupMode::Create,
            allow_add_tracks: true,
            allow_reorder_delete: false,
            allow_playback_control: false,
        }
    }
}

fn draw_room_switch(ui: &mut Ui, id: Id, on: bool, colors: &AbyssColors) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    let t = MotionSpec::animate_bool(ui, id, on, MotionPreset::InteractivePress);
    ui.painter().rect_filled(
        r,
        CornerRadius::same(11),
        blend(Color32::from_rgb(52, 52, 60), colors.accent, t),
    );
    let knob_x = r.left() + 11.0 + t * (r.width() - 22.0);
    ui.painter()
        .circle_filled(Pos2::new(knob_x, r.center().y), 8.0, Color32::WHITE);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn room_full_cta(
    ui: &mut Ui,
    id: Id,
    label: &str,
    icon: Option<Icon>,
    disabled: bool,
    colors: &AbyssColors,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 40.0),
        if disabled { Sense::hover() } else { Sense::click() },
    );
    let ht = MotionSpec::animate_bool(
        ui,
        id,
        resp.hovered() && !disabled,
        MotionPreset::InteractivePress,
    );
    let bg = if disabled {
        with_alpha(colors.accent, 110)
    } else {
        blend(colors.accent, Color32::WHITE, ht * 0.10)
    };
    ui.painter().rect_filled(r, CornerRadius::same(12), bg);

    let font = FontId::new(13.5, egui::FontFamily::Name("semibold".into()));
    let g = ui.painter().layout_no_wrap(label.to_string(), font.clone(), colors.accent_on);
    let total_w = g.size().x + if icon.is_some() { 22.0 } else { 0.0 };
    let mut x = r.center().x - total_w * 0.5;
    if let Some(ic) = icon {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(Pos2::new(x + 8.0, r.center().y), Vec2::splat(16.0)),
            ic,
            colors.accent_on,
        );
        x += 22.0;
    }
    ui.painter()
        .text(Pos2::new(x, r.center().y), Align2::LEFT_CENTER, label, font, colors.accent_on);
    !disabled && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn styled_room_input(ui: &mut Ui, val: &mut String, hint: &str, colors: &AbyssColors) -> egui::Response {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::hover());
    ui.painter()
        .rect_filled(r, CornerRadius::same(10), colors.bg_base);
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, colors.border),
        egui::StrokeKind::Inside,
    );
    let inner_r = Rect::from_min_max(
        Pos2::new(r.left() + 12.0, r.center().y - 10.0),
        Pos2::new(r.right() - 12.0, r.center().y + 11.0),
    );
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner_r));
    child.add_sized(
        inner_r.size(),
        egui::TextEdit::singleline(val)
            .frame(false)
            .hint_text(hint)
            .font(FontId::proportional(13.5))
            .text_color(colors.text_primary),
    )
}

/// Exact 1:1 port of `src/components/room_panel.tsx`
pub fn show_room_panel(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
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
                Color32::from_rgba_unmultiplied(0, 0, 0, (120.0 * anim) as u8),
            );
            if bg_resp.clicked() {
                state.close_all_overlays();
            }
        });

    let panel_w = 384.0;
    let x = screen.right() - (panel_w + 14.0) * anim;
    let panel_rect = Rect::from_min_max(
        Pos2::new(x, top_y + 10.0),
        Pos2::new(x + panel_w, screen.bottom() - 102.0),
    );

    let tab_id = Id::new("room_active_tab");
    let mut active_tab = ctx
        .data_mut(|d| d.get_temp::<RoomTab>(tab_id))
        .unwrap_or(RoomTab::Queue);

    let setup_id = Id::new("room_setup_ui_state");
    let mut setup = ctx
        .data_mut(|d| d.get_temp::<SetupUiState>(setup_id))
        .unwrap_or_default();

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

            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(20.0)));

            if let Some(snap) = state.room_snapshot.clone() {
                // ── ACTIVE ROOM HEADER ───────────────────────────────────────
                inner.horizontal(|ui| {
                    let (ic_box, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    ui.painter().rect_filled(
                        ic_box,
                        CornerRadius::same(10),
                        with_alpha(colors.accent, 34),
                    );
                    draw_icon(ui.painter(), ic_box.shrink(9.0), Icon::Room, colors.accent);
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.label(FontRole::Card.text(&snap.name, colors.text_primary));
                        ui.label(FontRole::Micro.text(
                            format!("Код: {} • {} участн.", snap.code, snap.members.len()),
                            colors.accent,
                        ));
                    });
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
                        if ui.small_button("Копировать").clicked() {
                            if let Ok(mut cb) = arboard::Clipboard::new() {
                                let _ = cb.set_text(snap.code.clone());
                                state.push_toast(ToastKind::Success, "Код комнаты скопирован");
                            }
                        }
                    });
                });

                inner.add_space(12.0);

                // Live Now Playing strip inside room (with cover art + source badge)
                if let Some(ref cur) = snap.current_track {
                    egui::Frame::NONE
                        .fill(colors.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, colors.border))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(10, 10))
                        .show(&mut inner, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (cov_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
                                draw_cover_art(
                                    ui,
                                    cov_r,
                                    8,
                                    cur.cover_url.as_deref(),
                                    None,
                                    &cur.title,
                                    images,
                                    snap.is_playing,
                                    snap.is_playing,
                                    state.playback.audio_level,
                                    colors,
                                );
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 44.0).max(110.0));
                                    ui.label(FontRole::Micro.text(
                                        if snap.is_playing {
                                            "СЕЙЧАС ИГРАЕТ"
                                        } else {
                                            "НА ПАУЗЕ"
                                        },
                                        colors.accent,
                                    ));
                                    ui.label(FontRole::Caption.text(&cur.title, colors.text_primary));
                                    ui.label(FontRole::Micro.text(&cur.artist, colors.text_muted));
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
                                                32.0,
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
                    inner.add_space(10.0);
                }

                // Segmented 3-tab bar: Очередь | Чат | Люди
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

                inner.add_space(10.0);

                match active_tab {
                    RoomTab::Queue => {
                        if (snap.is_host || snap.permissions.allow_add_tracks)
                            && state.current_track.is_some()
                        {
                            if ui_room_btn(
                                &mut inner,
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

                        let q_h = (inner.available_height() - 46.0).max(120.0);
                        ScrollKind::Modal
                            .area("room_queue_scroll")
                            .max_height(q_h)
                            .show(&mut inner, |ui| {
                                if snap.queue.is_empty() {
                                    ui.add_space(20.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(FontRole::Caption.text(
                                            "Общая очередь пуста",
                                            colors.text_muted,
                                        ));
                                    });
                                } else {
                                    let can_edit =
                                        snap.is_host || snap.permissions.allow_reorder_delete;
                                    for (idx, entry) in snap.queue.iter().enumerate() {
                                        let (r, resp) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 48.0),
                                            Sense::click(),
                                        );
                                        if resp.hovered() {
                                            ui.painter().rect_filled(
                                                r,
                                                CornerRadius::same(8),
                                                colors.bg_hover,
                                            );
                                        }
                                        let cov_r = Rect::from_min_size(
                                            Pos2::new(r.left() + 6.0, r.top() + 6.0),
                                            Vec2::splat(36.0),
                                        );
                                        draw_cover_art(
                                            ui,
                                            cov_r,
                                            6,
                                            entry.track.cover_url.as_deref(),
                                            None,
                                            &entry.track.title,
                                            images,
                                            false,
                                            false,
                                            0.0,
                                            colors,
                                        );
                                        let clip = Rect::from_min_max(
                                            Pos2::new(cov_r.right() + 10.0, r.top() + 4.0),
                                            Pos2::new(r.right() - 34.0, r.bottom() - 4.0),
                                        );
                                        let p = ui.painter().with_clip_rect(clip);
                                        p.text(
                                            Pos2::new(clip.left(), r.top() + 16.0),
                                            Align2::LEFT_CENTER,
                                            &entry.track.title,
                                            FontRole::Caption.font_id(),
                                            colors.text_primary,
                                        );
                                        p.text(
                                            Pos2::new(clip.left(), r.top() + 33.0),
                                            Align2::LEFT_CENTER,
                                            format!(
                                                "{} • {}",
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
                                    ui.add_space(20.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(FontRole::Caption.text(
                                            "Сообщений пока нет",
                                            colors.text_muted,
                                        ));
                                    });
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
                                    ui.add_space(3.0);
                                }
                            });

                        inner.add_space(6.0);
                        inner.horizontal(|ui| {
                            let resp = ui.add_sized(
                                Vec2::new(ui.available_width() - 78.0, 34.0),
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
                        let mem_h = (inner.available_height() - 46.0).max(120.0);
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
                                    ui.label(FontRole::Micro.text(
                                        "ЧТО МОГУТ ГОСТИ",
                                        colors.text_muted,
                                    ));
                                    ui.add_space(6.0);
                                    let mut perms = snap.permissions.clone();
                                    let mut changed = false;
                                    egui::Frame::NONE
                                        .fill(colors.bg_elevated)
                                        .stroke(Stroke::new(1.0_f32, colors.border))
                                        .corner_radius(CornerRadius::same(12))
                                        .inner_margin(egui::Margin::symmetric(12, 10))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            for (idx, (lbl, flag)) in [
                                                ("Добавлять треки", &mut perms.allow_add_tracks),
                                                (
                                                    "Менять порядок и удалять",
                                                    &mut perms.allow_reorder_delete,
                                                ),
                                                (
                                                    "Управлять плеером",
                                                    &mut perms.allow_playback_control,
                                                ),
                                            ]
                                            .into_iter()
                                            .enumerate()
                                            {
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        FontRole::Caption
                                                            .text(lbl, colors.text_primary),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if draw_room_switch(
                                                                ui,
                                                                Id::new("rm_live_sw").with(idx),
                                                                *flag,
                                                                colors,
                                                            ) {
                                                                *flag = !*flag;
                                                                changed = true;
                                                            }
                                                        },
                                                    );
                                                });
                                                if idx < 2 {
                                                    ui.add_space(6.0);
                                                }
                                            }
                                        });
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
                // ── SETUP HEADER (`room_panel.tsx:332-356`) ──────────────────
                inner.horizontal(|ui| {
                    let (ic_box, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    ui.painter().rect_filled(
                        ic_box,
                        CornerRadius::same(10),
                        with_alpha(colors.accent, 34),
                    );
                    draw_icon(ui.painter(), ic_box.shrink(9.0), Icon::Room, colors.accent);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(FontRole::Section.text(
                            if setup.mode == SetupMode::Create {
                                "Новая комната"
                            } else {
                                "Войти в комнату"
                            },
                            colors.text_primary,
                        ));
                        ui.label(FontRole::Micro.text(
                            "Слушайте музыку вместе в реальном времени",
                            colors.text_muted,
                        ));
                    });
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

                inner.add_space(14.0);

                // ── SEGMENTED MODE SWITCHER (`Создать комнату` | `Войти по коду`) ──
                let seg_w = inner.available_width();
                let (seg_r, _) = inner.allocate_exact_size(Vec2::new(seg_w, 38.0), Sense::hover());
                inner
                    .painter()
                    .rect_filled(seg_r, CornerRadius::same(12), colors.bg_base);
                inner.painter().rect_stroke(
                    seg_r,
                    CornerRadius::same(12),
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                let half = (seg_w - 8.0) * 0.5;
                for (idx, (m, lbl)) in [
                    (SetupMode::Create, "Создать комнату"),
                    (SetupMode::Join, "Войти по коду"),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = Rect::from_min_size(
                        Pos2::new(seg_r.left() + 4.0 + idx as f32 * half, seg_r.top() + 4.0),
                        Vec2::new(half, 30.0),
                    );
                    let resp = inner.interact(r, Id::new("rm_setup_tab").with(idx), Sense::click());
                    let act = setup.mode == m;
                    if act {
                        inner
                            .painter()
                            .rect_filled(r, CornerRadius::same(9), colors.bg_elevated);
                        inner.painter().rect_stroke(
                            r,
                            CornerRadius::same(9),
                            Stroke::new(1.0_f32, colors.border_hover),
                            egui::StrokeKind::Inside,
                        );
                    }
                    inner.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        lbl,
                        FontId::new(12.5, egui::FontFamily::Name("semibold".into())),
                        if act {
                            colors.text_primary
                        } else {
                            colors.text_muted
                        },
                    );
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        setup.mode = m;
                    }
                }

                inner.add_space(14.0);

                ScrollKind::Modal
                    .area("room_setup_scroll")
                    .max_height((panel_rect.height() - 148.0).max(200.0))
                    .show(&mut inner, |ui| match setup.mode {
                        SetupMode::Create => {
                            // 1. First Track preview card (`.room-first-track-card`)
                            ui.label(FontRole::Micro.text("ПЕРВЫЙ ТРЕК", colors.text_muted));
                            ui.add_space(5.0);
                            egui::Frame::NONE
                                .fill(colors.bg_elevated)
                                .stroke(Stroke::new(1.0_f32, colors.border))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(egui::Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (cov_r, _) = ui.allocate_exact_size(
                                            Vec2::splat(42.0),
                                            Sense::hover(),
                                        );
                                        if let Some(ref cur) = state.current_track {
                                            draw_cover_art(
                                                ui,
                                                cov_r,
                                                8,
                                                cur.cover_url.as_deref(),
                                                None,
                                                &cur.title,
                                                images,
                                                false,
                                                false,
                                                0.0,
                                                colors,
                                            );
                                            ui.add_space(6.0);
                                            let info_r = Rect::from_min_size(
                                                ui.cursor().min,
                                                Vec2::new((ui.available_width() - 4.0).max(80.0), 40.0),
                                            );
                                            let _ = ui.allocate_exact_size(info_r.size(), Sense::hover());
                                            let p = ui.painter().with_clip_rect(info_r);
                                            p.text(
                                                Pos2::new(info_r.left(), info_r.top() + 12.0),
                                                Align2::LEFT_CENTER,
                                                &cur.title,
                                                FontRole::Card.font_id(),
                                                colors.text_primary,
                                            );
                                            let bw = draw_track_source_badge(
                                                &p,
                                                Pos2::new(info_r.left() + 6.0, info_r.top() + 30.0),
                                                12.0,
                                                cur,
                                                colors.text_muted,
                                            );
                                            p.text(
                                                Pos2::new(info_r.left() + bw + 5.0, info_r.top() + 30.0),
                                                Align2::LEFT_CENTER,
                                                &cur.artist,
                                                FontRole::Micro.font_id(),
                                                colors.text_secondary,
                                            );
                                        } else {
                                            ui.painter().rect_filled(
                                                cov_r,
                                                CornerRadius::same(8),
                                                colors.bg_base,
                                            );
                                            draw_icon(
                                                ui.painter(),
                                                cov_r.shrink(11.0),
                                                Icon::Music,
                                                colors.text_muted,
                                            );
                                            ui.add_space(6.0);
                                            ui.vertical(|ui| {
                                                ui.label(FontRole::Card.text(
                                                    "Трек ещё не выбран",
                                                    colors.text_primary,
                                                ));
                                                ui.label(FontRole::Micro.text(
                                                    "Можно включить любой трек после создания",
                                                    colors.text_muted,
                                                ));
                                            });
                                        }
                                    });
                                });

                            ui.add_space(12.0);
                            ui.label(FontRole::Micro.text("НАЗВАНИЕ КОМНАТЫ", colors.text_muted));
                            ui.add_space(4.0);
                            styled_room_input(ui, &mut state.room_name_input, "для двоих", colors);

                            ui.add_space(10.0);
                            ui.label(FontRole::Micro.text("ВАШЕ ИМЯ", colors.text_muted));
                            ui.add_space(4.0);
                            styled_room_input(
                                ui,
                                &mut state.room_display_name,
                                "Как вас показать участникам",
                                colors,
                            );

                            ui.add_space(12.0);
                            ui.label(FontRole::Micro.text("ЧТО МОГУТ ГОСТИ", colors.text_muted));
                            ui.add_space(5.0);
                            egui::Frame::NONE
                                .fill(colors.bg_elevated)
                                .stroke(Stroke::new(1.0_f32, colors.border))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(egui::Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    for (idx, (lbl, flag)) in [
                                        ("Добавлять треки", &mut setup.allow_add_tracks),
                                        ("Менять порядок и удалять", &mut setup.allow_reorder_delete),
                                        ("Управлять плеером", &mut setup.allow_playback_control),
                                    ]
                                    .into_iter()
                                    .enumerate()
                                    {
                                        ui.horizontal(|ui| {
                                            ui.label(FontRole::Caption.text(lbl, colors.text_primary));
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if draw_room_switch(
                                                        ui,
                                                        Id::new("rm_setup_sw").with(idx),
                                                        *flag,
                                                        colors,
                                                    ) {
                                                        *flag = !*flag;
                                                    }
                                                },
                                            );
                                        });
                                        if idx < 2 {
                                            ui.add_space(8.0);
                                        }
                                    }
                                });

                            ui.add_space(16.0);
                            let cta_lbl = if state.room_loading {
                                "Создаём комнату..."
                            } else {
                                "Создать комнату"
                            };
                            if room_full_cta(
                                ui,
                                Id::new("rm_create_cta"),
                                cta_lbl,
                                Some(Icon::Room),
                                state.room_loading,
                                colors,
                            ) {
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
                                        allow_add_tracks: setup.allow_add_tracks,
                                        allow_reorder_delete: setup.allow_reorder_delete,
                                        allow_playback_control: setup.allow_playback_control,
                                    },
                                    state.current_track.clone(),
                                    state.playback.position_sec as f64,
                                    state.playback.is_playing,
                                );
                            }
                        }

                        SetupMode::Join => {
                            ui.label(FontRole::Micro.text("КОД ПРИГЛАШЕНИЯ", colors.text_muted));
                            ui.add_space(4.0);
                            styled_room_input(
                                ui,
                                &mut state.room_code_input,
                                "Например: ABYSS1",
                                colors,
                            );

                            ui.add_space(12.0);
                            ui.label(FontRole::Micro.text("ВАШЕ ИМЯ", colors.text_muted));
                            ui.add_space(4.0);
                            styled_room_input(
                                ui,
                                &mut state.room_display_name,
                                "Как вас показать участникам",
                                colors,
                            );

                            ui.add_space(18.0);
                            let disabled =
                                state.room_loading || state.room_code_input.trim().is_empty();
                            let cta_lbl = if state.room_loading {
                                "Подключаемся..."
                            } else {
                                "Войти в комнату"
                            };
                            if room_full_cta(
                                ui,
                                Id::new("rm_join_cta"),
                                cta_lbl,
                                Some(Icon::LogIn),
                                disabled,
                                colors,
                            ) {
                                state.room_loading = true;
                                let disp = if state.room_display_name.trim().is_empty() {
                                    "Слушатель".to_string()
                                } else {
                                    state.room_display_name.trim().to_string()
                                };
                                backend.room_join_async(
                                    state.room_code_input.trim().to_uppercase(),
                                    disp,
                                );
                            }
                        }
                    });
            }
        });

    ctx.data_mut(|d| {
        d.insert_temp(tab_id, active_tab);
        d.insert_temp(setup_id, setup);
    });
}

fn ui_room_btn(ui: &mut Ui, label: &str, colors: &AbyssColors) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let bg = if resp.hovered() {
        blend(colors.bg_elevated, colors.accent, 0.16)
    } else {
        colors.bg_elevated
    };
    ui.painter().rect_filled(r, CornerRadius::same(10), bg);
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(10),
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
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
