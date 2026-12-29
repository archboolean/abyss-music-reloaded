use std::time::Instant;

use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab};
use crate::ui::design_system::{BorderKind, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, AbyssColors};

/// Exact 1:1 port of `src/components/top_search_bar.tsx`
pub fn show_top_search_bar(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let total_w = ui.available_width();
    let is_narrow = total_w < 560.0;
    let right_btns_w = 42.0 * 2.0 + 10.0 * 2.0;
    let search_w = (total_w - right_btns_w).max(120.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;

        // Pill Search Input Container (GPU glass_surface shader)
        let (bar_r, bar_resp) = ui.allocate_exact_size(Vec2::new(search_w, 42.0), Sense::hover());
        let hover_t = MotionSpec::animate_bool(
            ui,
            Id::new("top_search_hover"),
            bar_resp.hovered(),
            MotionPreset::InteractivePress,
        );
        paint_glass_surface(
            ui.painter(),
            bar_r,
            shaders,
            RadiusToken::Pill.px(),
            colors.bg_surface,
            BorderKind::Glow.color(colors, hover_t),
            colors.specular_top,
            colors.accent,
            hover_t,
        );

        // Search icon
        let ic_r = Rect::from_center_size(Pos2::new(bar_r.left() + 20.0, bar_r.center().y), Vec2::splat(16.0));
        draw_icon(ui.painter(), ic_r, Icon::Search, colors.text_muted);

        // Actual text input positioned dead-center vertically inside 42px pill (child UI preserves horizontal cursor!)
        let right_pad = if !state.search_query.is_empty() {
            38.0
        } else if is_narrow {
            16.0
        } else {
            64.0
        };
        let edit_rect = Rect::from_min_max(
            Pos2::new(bar_r.left() + 38.0, bar_r.center().y - 10.5),
            Pos2::new((bar_r.right() - right_pad).max(bar_r.left() + 60.0), bar_r.center().y + 11.5),
        );
        let mut query_edit = state.search_query.clone();
        let mut edit_child = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect));
        let hint = if is_narrow {
            "Поиск треков и артистов..."
        } else {
            "Поиск треков в Яндекс Музыке и локальной медиатеке..."
        };
        let edit_resp = edit_child.add_sized(
            edit_rect.size(),
            egui::TextEdit::singleline(&mut query_edit)
                .frame(false)
                .hint_text(hint)
                .font(FontId::proportional(13.5))
                .text_color(colors.text_primary),
        );
        if edit_resp.changed() {
            state.search_query = query_edit.clone();
            state.pending_search_query = Some(query_edit);
            state.last_search_input_at = Some(Instant::now());
            if !state.search_query.trim().is_empty() && state.active_tab != NavTab::Search {
                state.navigate(NavTab::Search, backend);
            }
        }
        if edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            state.pending_search_query = None;
            if !state.search_query.trim().is_empty() {
                state.navigate(NavTab::Search, backend);
                state.trigger_search(backend);
            }
        }

        // Right side of search pill: Clear X button OR Ctrl K keycap
        if !state.search_query.is_empty() {
            let clr_r = Rect::from_center_size(
                Pos2::new(bar_r.right() - 22.0, bar_r.center().y),
                Vec2::splat(24.0),
            );
            let clr_resp = ui.interact(clr_r, Id::new("top_search_clear"), Sense::click());
            draw_icon(
                ui.painter(),
                clr_r.shrink(5.0),
                Icon::Close,
                if clr_resp.hovered() {
                    colors.text_primary
                } else {
                    colors.text_muted
                },
            );
            if clr_resp.clicked() {
                state.search_query.clear();
                state.search_tracks.clear();
                state.search_artists.clear();
                state.pending_search_query = None;
            }
        } else if !is_narrow {
            let kbd_r = Rect::from_center_size(
                Pos2::new(bar_r.right() - 34.0, bar_r.center().y),
                Vec2::new(46.0, 22.0),
            );
            ui.painter()
                .rect_filled(kbd_r, CornerRadius::same(6), colors.bg_elevated);
            ui.painter().rect_stroke(
                kbd_r,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, colors.border),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                kbd_r.center(),
                Align2::CENTER_CENTER,
                "Ctrl K",
                FontId::proportional(10.5),
                colors.text_muted,
            );
        }

        // Circular Room Trigger Button (moon-theme-btn room-trigger-btn)
        let is_room_active = state.room_snapshot.is_some();
        let (room_r, room_resp) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
        let room_h = MotionSpec::animate_bool(
            ui,
            Id::new("top_room_btn"),
            room_resp.hovered(),
            MotionPreset::InteractivePress,
        );
        paint_glass_surface(
            ui.painter(),
            room_r,
            shaders,
            21.0,
            if is_room_active {
                blend(colors.bg_surface, colors.accent, 0.22)
            } else {
                colors.bg_surface
            },
            if is_room_active {
                BorderKind::Active.color(colors, room_h)
            } else {
                BorderKind::Glow.color(colors, room_h)
            },
            colors.specular_top,
            colors.accent,
            room_h,
        );
        draw_icon(
            ui.painter(),
            room_r.shrink(12.0),
            Icon::Room,
            if is_room_active {
                colors.accent
            } else {
                colors.text_secondary
            },
        );
        if let Some(ref snap) = state.room_snapshot {
            let badge_c = Pos2::new(room_r.right() - 6.0, room_r.top() + 6.0);
            ui.painter().circle_filled(badge_c, 8.0, colors.accent);
            ui.painter().text(
                badge_c,
                Align2::CENTER_CENTER,
                format!("{}", snap.members.len()),
                FontId::proportional(9.5),
                colors.accent_on,
            );
        }
        if room_resp.on_hover_text("Комната прослушивания").clicked() {
            state.toggle_overlay(ActiveOverlay::RoomPanel);
        }

        // Circular Light/Dark Theme Button (moon-theme-btn)
        let (th_r, th_resp) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::click());
        let th_h = MotionSpec::animate_bool(
            ui,
            Id::new("top_theme_btn"),
            th_resp.hovered(),
            MotionPreset::InteractivePress,
        );
        paint_glass_surface(
            ui.painter(),
            th_r,
            shaders,
            21.0,
            colors.bg_surface,
            BorderKind::Glow.color(colors, th_h),
            colors.specular_top,
            colors.accent,
            th_h,
        );
        let th_ic_col = if state.is_light_theme {
            Color32::from_rgb(217, 119, 6)
        } else {
            colors.text_secondary
        };
        draw_icon(
            ui.painter(),
            th_r.shrink(12.0),
            if state.is_light_theme {
                Icon::Sun
            } else {
                Icon::Moon
            },
            th_ic_col,
        );
        if th_resp
            .on_hover_text(if state.is_light_theme {
                "Включить тёмную тему"
            } else {
                "Включить светлую тему"
            })
            .clicked()
        {
            state.is_light_theme = !state.is_light_theme;
            backend.set_setting(
                "ui_light_theme",
                if state.is_light_theme { "1" } else { "0" },
            );
        }
    });
}
