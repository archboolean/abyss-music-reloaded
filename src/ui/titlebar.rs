use egui::{Align, Color32, CornerRadius, FontId, Layout, Pos2, Rect, Sense, Ui, Vec2, ViewportCommand};

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::design_system::{font_semibold, MotionPreset, MotionSpec};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::widgets::icon_button;

/// Exact 1:1 port of `src/components/app_titlebar.tsx` (height: 34px, clean minimal chrome)
pub fn show_titlebar(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    let rect = ui.max_rect();

    // Drag region across empty titlebar
    let drag_resp = ui.interact(
        Rect::from_min_max(
            Pos2::new(rect.left() + 36.0, rect.top()),
            Pos2::new(rect.right() - 118.0, rect.bottom()),
        ),
        ui.id().with("titlebar_drag"),
        Sense::click_and_drag(),
    );
    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag_resp.double_clicked() {
        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx()
            .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
    }

    ui.horizontal_centered(|ui| {
        ui.add_space(10.0);

        // Small rounded app logo (18x18) first — clean titlebar left anchor
        let (logo_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
        if let Some(tex) = images.get_app_icon_variant(ui.ctx(), &state.app_icon_id) {
            egui::Image::new((tex.id(), logo_r.size()))
                .corner_radius(CornerRadius::same(4))
                .paint_at(ui, logo_r);
        } else {
            ui.painter()
                .rect_filled(logo_r, CornerRadius::same(4), colors.accent);
        }

        ui.add_space(5.0);
        ui.label(
            egui::RichText::new("Abyss Music")
                .font(FontId::new(12.0, font_semibold()))
                .color(colors.text_secondary),
        );

        if !state.nav_history.is_empty() {
            ui.add_space(6.0);
            if icon_button(
                ui,
                Icon::Back,
                22.0,
                colors.text_secondary,
                colors.bg_hover,
                "Назад",
            )
            .clicked()
            {
                state.go_back(backend);
            }
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(6.0);

            let (close_r, close_resp) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::click());
            let close_hover_t = MotionSpec::animate_bool(
                ui,
                close_resp.id,
                close_resp.hovered(),
                MotionPreset::InteractivePress,
            );
            if close_hover_t > 0.01 {
                let bg = with_alpha(colors.danger, (220.0 * close_hover_t) as u8);
                ui.painter()
                    .rect_filled(close_r, CornerRadius::same(14), bg);
            }
            let close_icon_color = if close_resp.hovered() {
                Color32::WHITE
            } else {
                colors.text_secondary
            };
            draw_icon(
                ui.painter(),
                close_r.shrink(28.0 * 0.23),
                Icon::Close,
                close_icon_color,
            );
            if close_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Свернуть в трей")
                .clicked()
            {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }

            let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
            if icon_button(
                ui,
                Icon::Maximize,
                28.0,
                colors.text_secondary,
                colors.bg_hover,
                if maximized { "Восстановить" } else { "Развернуть" },
            )
            .clicked()
            {
                ui.ctx()
                    .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            }

            if icon_button(
                ui,
                Icon::Minimize,
                28.0,
                colors.text_secondary,
                colors.bg_hover,
                "Свернуть",
            )
            .clicked()
            {
                ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        });
    });
}
