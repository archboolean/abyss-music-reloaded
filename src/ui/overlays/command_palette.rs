use egui::{Color32, CornerRadius, FontId, Id, Sense, Vec2};

use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab};
use crate::ui::design_system::{BorderKind, FontRole, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::AbyssColors;

/// Frameless GPU Glass Command Palette (`Ctrl+K`)
pub fn show_command_palette(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let raw = ctx.animate_bool_with_time(
        Id::new("cmd_palette_anim"),
        state.active_overlay.is_command_palette(),
        MotionSpec::FAST_SEC,
    );
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let screen = ctx.screen_rect();
    egui::Area::new(Id::new("cmd_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, (145.0 * anim) as u8),
            );
            if bg_resp.clicked() {
                state.close_all_overlays();
            }
        });

    let card_size = Vec2::new(540.0_f32.min(screen.width() - 40.0), 380.0);
    let card_pos = egui::Pos2::new(
        screen.center().x - card_size.x * 0.5,
        screen.top() + 82.0 + (1.0 - anim) * 12.0,
    );
    let mut close_now = false;

    egui::Area::new(Id::new("abyss_cmd_palette_card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(card_pos)
        .show(ctx, |ui| {
            let (card_r, _) = ui.allocate_exact_size(card_size, Sense::hover());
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

            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(16.0)));
            let resp = inner.add_sized(
                Vec2::new(inner.available_width(), 38.0),
                egui::TextEdit::singleline(&mut state.command_query)
                    .hint_text("Поиск трека, плейлиста или команды... (Enter для поиска)")
                    .font(FontId::proportional(14.5)),
            );
            resp.request_focus();

            if inner.input(|i| i.key_pressed(egui::Key::Enter))
                && !state.command_query.trim().is_empty()
            {
                state.search_query = state.command_query.trim().to_string();
                state.navigate(NavTab::Search, backend);
                state.trigger_search(backend);
                close_now = true;
            }

            inner.add_space(10.0);
            let q = state.command_query.trim().to_lowercase();
            ScrollKind::Modal
                .area("cmd_scroll")
                .max_height(card_size.y - 84.0)
                .show(&mut inner, |ui| {
                    let actions = [
                        ("Включить Мою волну", "wave"),
                        ("Открыть Эквалайзер", "eq"),
                        ("Открыть Настройки", "settings"),
                        ("Открыть Комнату прослушивания", "room"),
                        ("Перейти в Мне нравится", "favs"),
                        ("Перейти в Статистику", "stats"),
                    ];
                    for (label, id) in actions {
                        if !q.is_empty() && !label.to_lowercase().contains(&q) {
                            continue;
                        }
                        if ui.selectable_label(false, label).clicked() {
                            match id {
                                "wave" => {
                                    state.close_all_overlays();
                                    state.start_wave(false, backend);
                                }
                                "eq" => state.open_overlay(ActiveOverlay::Equalizer),
                                "settings" => state.open_overlay(ActiveOverlay::Settings),
                                "room" => state.open_overlay(ActiveOverlay::RoomPanel),
                                "favs" => state.navigate(NavTab::Favorites, backend),
                                "stats" => state.navigate(NavTab::Stats, backend),
                                _ => {}
                            }
                            state.command_query.clear();
                            return;
                        }
                    }

                    if !q.is_empty() {
                        ui.add_space(8.0);
                        ui.label(FontRole::Micro.text("Треки из медиатеки", colors.text_muted));
                        let matches: Vec<_> = state
                            .tracks
                            .iter()
                            .chain(state.favorite_online.iter())
                            .filter(|t| {
                                t.title.to_lowercase().contains(&q)
                                    || t.artist.to_lowercase().contains(&q)
                            })
                            .take(12)
                            .cloned()
                            .collect();
                        for t in matches {
                            if ui
                                .selectable_label(false, format!("{} — {}", t.artist, t.title))
                                .clicked()
                            {
                                state.play_track_in_queue(t, None, false, backend);
                                close_now = true;
                            }
                        }
                    }
                });
        });

    if close_now {
        state.close_all_overlays();
        state.command_query.clear();
    }
}
