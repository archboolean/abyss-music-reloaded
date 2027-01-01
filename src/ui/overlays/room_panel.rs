use std::time::Instant;

use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::rooms::{RoomPermissions, RoomQueueEntry};
use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, RadiusToken, ScrollKind};
use crate::ui::icons::{draw_icon, draw_track_source_badge, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::{draw_track_cover_art, icon_button};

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

#[derive(Clone, Copy)]
struct HighFpsSpring {
    pos: f32,
    vel: f32,
    target_bool: bool,
    last_tick: Instant,
}

/// Exact analytical closed-form critically-damped spring driven by `Instant`:
/// 100% frame-rate independent and buttery smooth at 60Hz, 75Hz, 120Hz, 144Hz, 240Hz, and 360Hz!
fn step_spring_240fps(ctx: &egui::Context, id: Id, target: bool, omega: f32) -> (f32, bool) {
    let now = Instant::now();
    let mut st = ctx.data_mut(|d| {
        d.get_temp::<HighFpsSpring>(id).unwrap_or(HighFpsSpring {
            pos: if target { 1.0 } else { 0.0 },
            vel: 0.0,
            target_bool: target,
            last_tick: now,
        })
    });

    let raw_dt = now.duration_since(st.last_tick).as_secs_f32();
    let just_flipped = st.target_bool != target;
    if just_flipped {
        st.target_bool = target;
    }
    st.last_tick = now;

    // On the exact frame the target flips after idle, use a real opening step (8..16ms)
    // so frame 1 is immediately visible with zero 1-frame dead-drop; thereafter use exact real `raw_dt`.
    let dt = if just_flipped {
        raw_dt.clamp(0.008, 0.016)
    } else {
        raw_dt.clamp(0.0005, 0.033)
    };

    let goal = if target { 1.0 } else { 0.0 };
    let x0 = st.pos - goal;
    let v0 = st.vel;
    let active = if x0.abs() < 0.0005 && v0.abs() < 0.002 {
        st.pos = goal;
        st.vel = 0.0;
        false
    } else {
        let e = (-omega * dt).exp();
        let c = v0 + omega * x0;
        st.pos = (goal + (x0 + c * dt) * e).clamp(0.0, 1.0);
        st.vel = (v0 - c * omega * dt) * e;
        true
    };

    ctx.data_mut(|d| d.insert_temp(id, st));
    if active {
        ctx.request_repaint();
    }
    (st.pos, active)
}

fn anim_bool_60fps(ui: &Ui, id: Id, value: bool) -> f32 {
    let (pos, _) = step_spring_240fps(ui.ctx(), id, value, 24.0);
    pos
}

fn draw_room_switch(ui: &mut Ui, id: Id, on: bool, colors: &AbyssColors) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    let t = anim_bool_60fps(ui, id, on);
    let off_col = if colors.is_light {
        Color32::from_rgba_unmultiplied(15, 17, 24, 46)
    } else {
        Color32::from_rgb(52, 52, 60)
    };
    ui.painter().rect_filled(
        r,
        CornerRadius::same(11),
        blend(off_col, colors.accent, t),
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
    let ht = anim_bool_60fps(ui, id, resp.hovered() && !disabled);
    let bg = if disabled {
        with_alpha(colors.accent, 110)
    } else {
        blend(colors.accent, Color32::WHITE, ht * 0.12)
    };
    ui.painter().rect_filled(r, CornerRadius::same(12), bg);

    let font = FontId::new(13.5, crate::ui::design_system::font_semibold());
    let g = ui.painter().layout_no_wrap(label.to_string(), font, colors.accent_on);
    let g_size = g.size();
    let total_w = g_size.x + if icon.is_some() { 22.0 } else { 0.0 };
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
        .galley(Pos2::new(x, r.center().y - g_size.y * 0.5), g, colors.accent_on);
    !disabled && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

fn room_small_pill(
    ui: &mut Ui,
    id: Id,
    label: &str,
    accent: bool,
    colors: &AbyssColors,
) -> bool {
    let font = FontId::new(11.5, crate::ui::design_system::font_semibold());
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::WHITE);
    let g_size = g.size();
    let (r, resp) = ui.allocate_exact_size(Vec2::new(g_size.x + 20.0, 28.0), Sense::click());
    let ht = anim_bool_60fps(ui, id, resp.hovered());
    let (bg, border, fg) = if accent {
        (
            blend(colors.accent, Color32::WHITE, ht * 0.14),
            Color32::TRANSPARENT,
            colors.accent_on,
        )
    } else {
        (
            blend(colors.bg_elevated, colors.bg_hover, ht),
            blend(colors.border, colors.border_hover, ht),
            blend(colors.text_secondary, colors.text_primary, ht),
        )
    };
    ui.painter().rect_filled(r, CornerRadius::same(9), bg);
    if border != Color32::TRANSPARENT {
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(9),
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().galley(
        Pos2::new(r.center().x - g_size.x * 0.5, r.center().y - g_size.y * 0.5),
        g,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn room_danger_btn(ui: &mut Ui, id: Id, label: &str, disabled: bool, colors: &AbyssColors) -> bool {
    let (r, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), 34.0),
        if disabled { Sense::hover() } else { Sense::click() },
    );
    let ht = anim_bool_60fps(ui, id, resp.hovered() && !disabled);
    let bg = with_alpha(colors.danger, (20.0 + 26.0 * ht) as u8);
    let border = with_alpha(colors.danger, (70.0 + 75.0 * ht) as u8);
    ui.painter().rect_filled(r, CornerRadius::same(10), bg);
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::new(12.5, crate::ui::design_system::font_semibold()),
        if disabled {
            with_alpha(colors.danger, 140)
        } else {
            colors.danger
        },
    );
    !disabled
        && resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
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
    let is_open = state.active_overlay.is_room();
    let (anim, anim_active) = step_spring_240fps(
        ctx,
        Id::new("room_panel_spring_anim"),
        is_open,
        17.5,
    );
    ctx.data_mut(|d| d.insert_temp(Id::new("room_panel_animating"), anim_active));
    if !is_open && anim <= 0.001 {
        return;
    }

    let screen = ctx.screen_rect();
    let top_y = screen.top() + 34.0;
    let backdrop_size = Vec2::new(screen.width(), (screen.height() - 34.0).max(100.0));
    let panel_w = 384.0_f32.min((screen.width() - 24.0).max(280.0));
    let bottom_clearance = if screen.width() <= 900.0 { 132.0 } else { 102.0 };
    let x = screen.right() + 18.0 - (panel_w + 32.0) * anim;
    let panel_rect = Rect::from_min_max(
        Pos2::new(x, top_y + 10.0),
        Pos2::new(x + panel_w, (screen.bottom() - bottom_clearance).max(top_y + 220.0)),
    );

    let tab_id = Id::new("room_active_tab");
    let mut active_tab = ctx
        .data_mut(|d| d.get_temp::<RoomTab>(tab_id))
        .unwrap_or(RoomTab::Queue);

    let setup_id = Id::new("room_setup_ui_state");
    let mut setup = ctx
        .data_mut(|d| d.get_temp::<SetupUiState>(setup_id))
        .unwrap_or_default();

    egui::Area::new(Id::new("abyss_room_overlay"))
        .order(egui::Order::Foreground)
        .constrain(false)
        .fade_in(false)
        .default_size(backdrop_size)
        .fixed_pos(Pos2::new(screen.left(), top_y))
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(backdrop_size, Sense::click());
            let dim_a = if colors.is_light { 78.0 } else { 120.0 };
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(10, 12, 18, (dim_a * anim).round() as u8),
            );

            let card_r = panel_rect;
            let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(card_r));
            card_ui.multiply_opacity(anim);
            card_ui.painter().rect_filled(
                card_r.translate(Vec2::new(0.0, 8.0)).expand(2.0),
                RadiusToken::Lg.corner(),
                Color32::from_rgba_unmultiplied(0, 0, 0, if colors.is_light { 24 } else { 96 }),
            );
            let base_border = BorderKind::Subtle.color(colors, 0.0);
            paint_glass_surface(
                card_ui.painter(),
                card_r,
                shaders,
                RadiusToken::Lg.px(),
                colors.bg_surface,
                base_border,
                colors.specular_top,
                colors.accent,
                0.0,
            );

            let mut inner = card_ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(20.0)));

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
                    let title_max_w = (ui.available_width() - 126.0).max(90.0);
                    ui.vertical(|ui| {
                        ui.set_max_width(title_max_w);
                        ui.add(
                            egui::Label::new(FontRole::Card.text(&snap.name, colors.text_primary))
                                .truncate(),
                        );
                        let status_line = if state.room_reconnecting || !state.room_connected {
                            format!(
                                "Код: {} • Переподключение...",
                                snap.code
                            )
                        } else if let Some(ms) = state.room_latency_ms {
                            format!(
                                "Код: {} • {} участн. • {} мс",
                                snap.code,
                                snap.members.len(),
                                ms
                            )
                        } else {
                            format!("Код: {} • {} участн.", snap.code, snap.members.len())
                        };
                        ui.add(
                            egui::Label::new(FontRole::Micro.text(
                                status_line,
                                if state.room_reconnecting || !state.room_connected {
                                    Color32::from_rgb(245, 165, 36)
                                } else {
                                    colors.accent
                                },
                            ))
                            .truncate(),
                        );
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
                        if room_small_pill(ui, Id::new("rm_copy_code"), "Копировать", false, colors)
                        {
                            match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(snap.code.clone())) {
                                Ok(()) => state.push_toast(ToastKind::Success, "Код комнаты скопирован"),
                                Err(_) => state.push_toast(ToastKind::Error, "Не удалось скопировать код"),
                            }
                        }
                    });
                });

                inner.add_space(12.0);

                // Live Now Playing strip inside room (with cover art + source badge)
                if let Some(ref cur) = snap.current_track {
                    let is_room_playing = if snap.is_host {
                        state.playback.is_playing
                    } else {
                        snap.is_playing
                    };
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
                                draw_track_cover_art(
                                    ui,
                                    cov_r,
                                    8,
                                    cur,
                                    images,
                                    is_room_playing,
                                    is_room_playing,
                                    state.playback.audio_level,
                                    colors,
                                );
                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 44.0).max(110.0));
                                    ui.label(FontRole::Micro.text(
                                        if is_room_playing {
                                            "СЕЙЧАС ИГРАЕТ"
                                        } else {
                                            "НА ПАУЗЕ"
                                        },
                                        colors.accent,
                                    ));
                                    ui.add(
                                        egui::Label::new(
                                            FontRole::Caption.text(&cur.title, colors.text_primary),
                                        )
                                        .truncate(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            FontRole::Micro.text(&cur.artist, colors.text_muted),
                                        )
                                        .truncate(),
                                    );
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
                    (
                        RoomTab::Members,
                        format!("Участники ({})", snap.members.len()),
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = Rect::from_min_size(
                        Pos2::new(seg_r.left() + 3.0 + i as f32 * tab_w, seg_r.top() + 3.0),
                        Vec2::new(tab_w, 28.0),
                    );
                    let resp = inner
                        .interact(r, Id::new("rm_tab").with(i), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let is_act = active_tab == tab;
                    let act_t = anim_bool_60fps(&inner, Id::new("rm_tab_act").with(i), is_act);
                    let hov_t = anim_bool_60fps(
                        &inner,
                        Id::new("rm_tab_hov").with(i),
                        resp.hovered() && !is_act,
                    );
                    let bg_alpha = (act_t * 255.0 + hov_t * 80.0).min(255.0) as u8;
                    if bg_alpha > 2 {
                        inner.painter().rect_filled(
                            r,
                            CornerRadius::same(8),
                            with_alpha(
                                blend(colors.bg_hover, colors.bg_elevated, act_t),
                                bg_alpha,
                            ),
                        );
                    }
                    if act_t > 0.02 {
                        inner.painter().rect_stroke(
                            r,
                            CornerRadius::same(8),
                            Stroke::new(
                                1.0_f32,
                                with_alpha(colors.border_hover, (255.0 * act_t) as u8),
                            ),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let fg = blend(
                        colors.text_muted,
                        colors.text_primary,
                        act_t.max(hov_t * 0.75),
                    );
                    inner.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        lbl,
                        FontId::new(11.0, egui::FontFamily::Name("semibold".into())),
                        fg,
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
                                    if cur.source_type == "local" || !cur.audio_url.contains("://") {
                                        state.push_toast(
                                            ToastKind::Warning,
                                            "Локальный файл нельзя добавить в общую очередь комнаты",
                                        );
                                    } else {
                                        let added_by = if state.room_display_name.trim().is_empty() {
                                            "Слушатель".to_string()
                                        } else {
                                            state.room_display_name.trim().to_string()
                                        };
                                        let entry = RoomQueueEntry {
                                            id: format!("rq-{}", crate::backend::db::now_unix_ms()),
                                            track: cur,
                                            added_by,
                                            added_by_uid: snap.my_uid.clone(),
                                            added_at: crate::backend::db::now_unix_ms() as i64,
                                        };
                                        if let Some(ref mut live_snap) = state.room_snapshot {
                                            live_snap.queue.push(entry.clone());
                                        }
                                        backend.room_queue_add_async(snap.code.clone(), entry);
                                    }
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
                                    let can_reorder =
                                        snap.is_host || snap.permissions.allow_reorder_delete;
                                    let total_q = snap.queue.len();
                                    for (idx, entry) in snap.queue.iter().enumerate() {
                                        let can_delete = can_reorder
                                            || (entry.added_by_uid == snap.my_uid
                                                && snap.permissions.allow_add_tracks);
                                        let actions_w = if can_reorder {
                                            76.0
                                        } else if can_delete {
                                            32.0
                                        } else {
                                            6.0
                                        };
                                        let (r, resp) = ui.allocate_exact_size(
                                            Vec2::new(ui.available_width(), 48.0),
                                            Sense::click(),
                                        );
                                        let row_ht = anim_bool_60fps(
                                            ui,
                                            Id::new("rq_row_hov").with(&entry.id),
                                            resp.hovered(),
                                        );
                                        if row_ht > 0.01 {
                                            ui.painter().rect_filled(
                                                r,
                                                CornerRadius::same(8),
                                                with_alpha(
                                                    colors.bg_hover,
                                                    (colors.bg_hover.a() as f32 * row_ht * 1.4)
                                                        .min(48.0)
                                                        as u8,
                                                ),
                                            );
                                        }
                                        let cov_r = Rect::from_min_size(
                                            Pos2::new(r.left() + 6.0, r.top() + 6.0),
                                            Vec2::splat(36.0),
                                        );
                                        draw_track_cover_art(
                                            ui,
                                            cov_r,
                                            6,
                                            &entry.track,
                                            images,
                                            false,
                                            false,
                                            0.0,
                                            colors,
                                        );
                                        let clip = Rect::from_min_max(
                                            Pos2::new(cov_r.right() + 10.0, r.top() + 4.0),
                                            Pos2::new(r.right() - actions_w, r.bottom() - 4.0),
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
                                        let mut action_consumed = false;
                                        if can_reorder && idx > 0 {
                                            let up_r = Rect::from_center_size(
                                                Pos2::new(r.right() - 62.0, r.center().y),
                                                Vec2::splat(22.0),
                                            );
                                            let up_resp = ui
                                                .interact(
                                                    up_r,
                                                    Id::new("rq_up").with(&entry.id),
                                                    Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text("Выше в очереди");
                                            if up_resp.hovered() {
                                                ui.painter().circle_filled(
                                                    up_r.center(),
                                                    11.0,
                                                    colors.bg_hover,
                                                );
                                            }
                                            ui.painter().text(
                                                up_r.center(),
                                                Align2::CENTER_CENTER,
                                                "↑",
                                                FontId::proportional(12.0),
                                                if up_resp.hovered() {
                                                    colors.text_primary
                                                } else {
                                                    colors.text_muted
                                                },
                                            );
                                            if up_resp.clicked() {
                                                let eid = entry.id.clone();
                                                if let Some(ref mut live_snap) = state.room_snapshot {
                                                    if idx < live_snap.queue.len() && idx > 0 {
                                                        live_snap.queue.swap(idx, idx - 1);
                                                    }
                                                }
                                                backend.room_queue_reorder_async(
                                                    snap.code.clone(),
                                                    eid,
                                                    -1,
                                                );
                                                action_consumed = true;
                                            }
                                        }
                                        if !action_consumed && can_reorder && idx + 1 < total_q {
                                            let dn_r = Rect::from_center_size(
                                                Pos2::new(r.right() - 39.0, r.center().y),
                                                Vec2::splat(22.0),
                                            );
                                            let dn_resp = ui
                                                .interact(
                                                    dn_r,
                                                    Id::new("rq_dn").with(&entry.id),
                                                    Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                                .on_hover_text("Ниже в очереди");
                                            if dn_resp.hovered() {
                                                ui.painter().circle_filled(
                                                    dn_r.center(),
                                                    11.0,
                                                    colors.bg_hover,
                                                );
                                            }
                                            ui.painter().text(
                                                dn_r.center(),
                                                Align2::CENTER_CENTER,
                                                "↓",
                                                FontId::proportional(12.0),
                                                if dn_resp.hovered() {
                                                    colors.text_primary
                                                } else {
                                                    colors.text_muted
                                                },
                                            );
                                            if dn_resp.clicked() {
                                                let eid = entry.id.clone();
                                                if let Some(ref mut live_snap) = state.room_snapshot {
                                                    if idx + 1 < live_snap.queue.len() {
                                                        live_snap.queue.swap(idx, idx + 1);
                                                    }
                                                }
                                                backend.room_queue_reorder_async(
                                                    snap.code.clone(),
                                                    eid,
                                                    1,
                                                );
                                                action_consumed = true;
                                            }
                                        }
                                        if !action_consumed && can_delete {
                                            let del_r = Rect::from_center_size(
                                                Pos2::new(r.right() - 16.0, r.center().y),
                                                Vec2::splat(26.0),
                                            );
                                            let del_resp = ui
                                                .interact(
                                                    del_r,
                                                    Id::new("rq_del").with(&entry.id),
                                                    Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            let del_ht = anim_bool_60fps(
                                                ui,
                                                Id::new("rq_del_hov").with(&entry.id),
                                                del_resp.hovered(),
                                            );
                                            if del_ht > 0.01 {
                                                ui.painter().circle_filled(
                                                    del_r.center(),
                                                    13.0,
                                                    with_alpha(
                                                        colors.danger,
                                                        (36.0 * del_ht) as u8,
                                                    ),
                                                );
                                            }
                                            draw_icon(
                                                ui.painter(),
                                                del_r.shrink(5.5),
                                                Icon::Trash,
                                                blend(colors.text_muted, colors.danger, del_ht),
                                            );
                                            if del_resp.clicked() {
                                                let eid = entry.id.clone();
                                                if let Some(ref mut live_snap) = state.room_snapshot {
                                                    live_snap.queue.retain(|q| q.id != eid);
                                                }
                                                backend.room_queue_remove_async(
                                                    snap.code.clone(),
                                                    eid,
                                                );
                                                break;
                                            }
                                        }
                                        if action_consumed {
                                            break;
                                        }
                                        let can_control = snap.is_host
                                            || snap.permissions.allow_playback_control;
                                        let row_resp = if can_control {
                                            resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                                        } else {
                                            resp
                                        };
                                        if can_control && row_resp.clicked() {
                                            let room_tracks: Vec<_> =
                                                snap.queue.iter().map(|e| e.track.clone()).collect();
                                            state.play_track_in_queue(
                                                entry.track.clone(),
                                                Some(room_tracks),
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
                            let input_w = (ui.available_width() - 78.0).max(120.0);
                            let (in_r, _) =
                                ui.allocate_exact_size(Vec2::new(input_w, 34.0), Sense::hover());
                            ui.painter()
                                .rect_filled(in_r, CornerRadius::same(10), colors.bg_base);
                            ui.painter().rect_stroke(
                                in_r,
                                CornerRadius::same(10),
                                Stroke::new(1.0_f32, colors.border),
                                egui::StrokeKind::Inside,
                            );
                            let inner_in = Rect::from_min_max(
                                Pos2::new(in_r.left() + 10.0, in_r.center().y - 9.0),
                                Pos2::new(in_r.right() - 10.0, in_r.center().y + 10.0),
                            );
                            let mut child_in =
                                ui.new_child(egui::UiBuilder::new().max_rect(inner_in));
                            let resp = child_in.add_sized(
                                inner_in.size(),
                                egui::TextEdit::singleline(&mut state.room_chat_input)
                                    .frame(false)
                                    .hint_text("Сообщение...")
                                    .font(FontId::proportional(13.0))
                                    .text_color(colors.text_primary),
                            );
                            let send_clicked = room_small_pill(
                                ui,
                                Id::new("rm_chat_send"),
                                "Отпр.",
                                true,
                                colors,
                            );
                            let enter_pressed =
                                resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if (send_clicked || enter_pressed)
                                && !state.room_chat_input.trim().is_empty()
                            {
                                let txt = state.room_chat_input.trim().to_string();
                                state.room_chat_input.clear();
                                let sender = if state.room_display_name.trim().is_empty() {
                                    "Слушатель".to_string()
                                } else {
                                    state.room_display_name.trim().to_string()
                                };
                                // Optimistic instant chat echo (0ms perceived latency; replaced on server reply)
                                if let Some(ref mut live_snap) = state.room_snapshot {
                                    live_snap.messages.push(
                                        crate::backend::rooms::RoomChatMessage {
                                            id: -(crate::backend::db::now_unix_ms() as i64),
                                            sender_uid: snap.my_uid.clone(),
                                            sender_name: sender.clone(),
                                            text: txt.clone(),
                                            created_at: String::new(),
                                        },
                                    );
                                }
                                backend.room_send_message_async(snap.code.clone(), sender, txt);
                                if enter_pressed {
                                    resp.request_focus();
                                }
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
                                        if let Some(ref mut live_snap) = state.room_snapshot {
                                            live_snap.permissions = perms.clone();
                                        }
                                        backend
                                            .room_update_permissions_async(snap.code.clone(), perms);
                                    }
                                }
                            });
                    }
                }

                inner.add_space(8.0);
                if room_danger_btn(
                    &mut inner,
                    Id::new("rm_leave_close"),
                    if state.room_loading {
                        "Выходим..."
                    } else if snap.is_host {
                        "Закрыть комнату"
                    } else {
                        "Выйти из комнаты"
                    },
                    state.room_loading,
                    colors,
                ) {
                    state.room_loading = true;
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
                    let resp = inner
                        .interact(r, Id::new("rm_setup_tab").with(idx), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    let act = setup.mode == m;
                    let act_t = anim_bool_60fps(&inner, Id::new("rm_setup_act").with(idx), act);
                    let hov_t = anim_bool_60fps(
                        &inner,
                        Id::new("rm_setup_hov").with(idx),
                        resp.hovered() && !act,
                    );
                    let bg_alpha = (act_t * 255.0 + hov_t * 80.0).min(255.0) as u8;
                    if bg_alpha > 2 {
                        inner.painter().rect_filled(
                            r,
                            CornerRadius::same(9),
                            with_alpha(
                                blend(colors.bg_hover, colors.bg_elevated, act_t),
                                bg_alpha,
                            ),
                        );
                    }
                    if act_t > 0.02 {
                        inner.painter().rect_stroke(
                            r,
                            CornerRadius::same(9),
                            Stroke::new(
                                1.0_f32,
                                with_alpha(colors.border_hover, (255.0 * act_t) as u8),
                            ),
                            egui::StrokeKind::Inside,
                        );
                    }
                    inner.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        lbl,
                        FontId::new(12.5, egui::FontFamily::Name("semibold".into())),
                        blend(
                            colors.text_muted,
                            colors.text_primary,
                            act_t.max(hov_t * 0.75),
                        ),
                    );
                    if resp.clicked() {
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
                                            draw_track_cover_art(
                                                ui,
                                                cov_r,
                                                8,
                                                cur,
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
                            let r_name = styled_room_input(ui, &mut state.room_name_input, "для двоих", colors);

                            ui.add_space(10.0);
                            ui.label(FontRole::Micro.text("ВАШЕ ИМЯ", colors.text_muted));
                            ui.add_space(4.0);
                            let r_disp = styled_room_input(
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
                            let enter_create = (r_name.lost_focus() || r_disp.lost_focus())
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                && !state.room_loading;
                            if enter_create
                                || room_full_cta(
                                    ui,
                                    Id::new("rm_create_cta"),
                                    cta_lbl,
                                    Some(Icon::Room),
                                    state.room_loading,
                                    colors,
                                )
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
                                state.room_display_name = disp.clone();
                                backend.set_setting_async("room_display_name".to_string(), disp.clone());
                                backend.room_create_async(
                                    room_title,
                                    disp,
                                    RoomPermissions {
                                        allow_add_tracks: setup.allow_add_tracks,
                                        allow_reorder_delete: setup.allow_reorder_delete,
                                        allow_playback_control: setup.allow_playback_control,
                                    },
                                    state.current_track.clone(),
                                    state.playback.position_ms as f64 / 1000.0,
                                    state.playback.is_playing,
                                );
                            }
                        }

                        SetupMode::Join => {
                            ui.label(FontRole::Micro.text("КОД ПРИГЛАШЕНИЯ", colors.text_muted));
                            ui.add_space(4.0);
                            let r_code = styled_room_input(
                                ui,
                                &mut state.room_code_input,
                                "Например: ABYSS1",
                                colors,
                            );

                            ui.add_space(12.0);
                            ui.label(FontRole::Micro.text("ВАШЕ ИМЯ", colors.text_muted));
                            ui.add_space(4.0);
                            let r_jdisp = styled_room_input(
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
                            let enter_join = (r_code.lost_focus() || r_jdisp.lost_focus())
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                && !disabled;
                            if enter_join
                                || room_full_cta(
                                    ui,
                                    Id::new("rm_join_cta"),
                                    cta_lbl,
                                    Some(Icon::LogIn),
                                    disabled,
                                    colors,
                                )
                            {
                                state.room_loading = true;
                                let disp = if state.room_display_name.trim().is_empty() {
                                    "Слушатель".to_string()
                                } else {
                                    state.room_display_name.trim().to_string()
                                };
                                state.room_display_name = disp.clone();
                                backend.set_setting_async("room_display_name".to_string(), disp.clone());
                                backend.room_join_async(
                                    state.room_code_input.trim().to_uppercase(),
                                    disp,
                                );
                            }
                        }
                    });
            }

            if bg_resp.clicked() {
                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                    if !card_r.contains(pos) {
                        state.close_all_overlays();
                    }
                }
            }
        });

    ctx.data_mut(|d| {
        d.insert_temp(tab_id, active_tab);
        d.insert_temp(setup_id, setup);
    });
}

fn ui_room_btn(ui: &mut Ui, label: &str, colors: &AbyssColors) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let ht = anim_bool_60fps(ui, Id::new("rm_add_cur_btn").with(label), resp.hovered());
    let bg = blend(colors.bg_elevated, colors.accent, 0.16 * ht);
    let border = blend(colors.border, colors.border_hover, ht);
    ui.painter().rect_filled(r, CornerRadius::same(10), bg);
    ui.painter().rect_stroke(
        r,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, border),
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
