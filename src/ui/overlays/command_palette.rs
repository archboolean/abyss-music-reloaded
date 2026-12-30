use std::collections::HashSet;

use egui::{Color32, CornerRadius, FontId, Id, Pos2, Sense, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab};
use crate::ui::design_system::{BorderKind, FontRole, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::AbyssColors;

const COMMAND_ACTIONS: [(&str, &str); 6] = [
    ("Включить Мою волну", "wave"),
    ("Открыть Эквалайзер", "eq"),
    ("Открыть Настройки", "settings"),
    ("Открыть Комнату прослушивания", "room"),
    ("Перейти в Мне нравится", "favs"),
    ("Перейти в Статистику", "stats"),
];

/// Frameless GPU Glass Command Palette (`Ctrl+K`)
pub fn show_command_palette(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let is_open = state.active_overlay.is_command_palette();
    let raw = ctx.animate_bool_with_time(Id::new("cmd_palette_anim"), is_open, MotionSpec::FAST_SEC);
    if raw > 0.001 && raw < 0.999 {
        ctx.request_repaint();
    }
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let screen = ctx.screen_rect();
    let top_y = screen.top() + 34.0;
    let backdrop_size = Vec2::new(screen.width(), (screen.height() - 34.0).max(100.0));
    let card_size = Vec2::new(
        540.0_f32.min(screen.width() - 40.0),
        380.0_f32.min((screen.height() - 104.0).max(200.0)),
    );
    let card_pos = Pos2::new(
        screen.center().x - card_size.x * 0.5,
        (top_y + 48.0).min(screen.bottom() - card_size.y - 12.0).max(top_y + 8.0)
            + (1.0 - anim) * 12.0,
    );
    let card_r = egui::Rect::from_min_size(card_pos, card_size);

    let mut exec_action: Option<&'static str> = None;
    let mut play_track: Option<TrackItem> = None;
    let mut run_search = false;

    egui::Area::new(Id::new("abyss_cmd_palette_overlay"))
        .order(egui::Order::Foreground)
        .constrain(false)
        .fade_in(false)
        .fixed_pos(Pos2::new(screen.left(), top_y))
        .default_size(backdrop_size)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(backdrop_size, Sense::click());
            let dim_a = if colors.is_light { 84.0 } else { 145.0 };
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(10, 12, 18, (dim_a * anim).round() as u8),
            );

            let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(card_r));
            card_ui.multiply_opacity(anim);
            card_ui.painter().rect_filled(
                card_r.translate(Vec2::new(0.0, 10.0)).expand(2.0),
                RadiusToken::Lg.corner(),
                Color32::from_rgba_unmultiplied(0, 0, 0, if colors.is_light { 28 } else { 110 }),
            );
            paint_glass_surface(
                card_ui.painter(),
                card_r,
                shaders,
                RadiusToken::Lg.px(),
                colors.bg_surface,
                BorderKind::Subtle.color(colors, 0.0),
                colors.specular_top,
                colors.accent,
                0.0,
            );

            let mut inner = card_ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(16.0)));
            let resp = inner.add_sized(
                Vec2::new(inner.available_width(), 38.0),
                egui::TextEdit::singleline(&mut state.command_query)
                    .hint_text("Поиск трека, плейлиста или команды... (Enter для запуска)")
                    .font(FontId::proportional(14.5)),
            );
            if is_open {
                resp.request_focus();
            }

            let q = state.command_query.trim().to_lowercase();
            let top_matching_action = COMMAND_ACTIONS
                .iter()
                .copied()
                .find(|(label, _)| q.is_empty() || label.to_lowercase().contains(&q))
                .map(|(_, id)| id);

            if is_open && inner.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Some(top_id) = top_matching_action {
                    if !q.is_empty() {
                        exec_action = Some(top_id);
                    }
                } else if !q.is_empty() {
                    run_search = true;
                }
            }

            inner.add_space(10.0);
            ScrollKind::Modal
                .area("cmd_scroll")
                .max_height((card_size.y - 84.0).max(100.0))
                .show(&mut inner, |ui| {
                    for (label, id) in COMMAND_ACTIONS {
                        if !q.is_empty() && !label.to_lowercase().contains(&q) {
                            continue;
                        }
                        if ui
                            .selectable_label(false, label)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            exec_action = Some(id);
                        }
                    }

                    if !q.is_empty() {
                        let mut seen_ids: HashSet<&str> = HashSet::new();
                        let mut shown = 0usize;
                        for t in state.tracks.iter().chain(state.favorite_online.iter()) {
                            if shown >= 12 {
                                break;
                            }
                            if !seen_ids.insert(t.id.as_str()) {
                                continue;
                            }
                            if !t.title.to_lowercase().contains(&q)
                                && !t.artist.to_lowercase().contains(&q)
                            {
                                continue;
                            }
                            if shown == 0 {
                                ui.add_space(8.0);
                                ui.label(
                                    FontRole::Micro.text("Треки из медиатеки", colors.text_muted),
                                );
                            }
                            shown += 1;
                            if ui
                                .selectable_label(false, format!("{} — {}", t.artist, t.title))
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                play_track = Some(t.clone());
                            }
                        }
                    }
                });

            if bg_resp.clicked() {
                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                    if !card_r.contains(pos) {
                        state.close_all_overlays();
                    }
                }
            }
        });

    if let Some(id) = exec_action {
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
    } else if let Some(track) = play_track {
        state.is_wave_active = false;
        state.active_artist_wave = None;
        state.play_track_in_queue(track, None, false, backend);
        state.close_all_overlays();
        state.command_query.clear();
    } else if run_search {
        state.search_query = state.command_query.trim().to_string();
        state.navigate(NavTab::Search, backend);
        state.trigger_search(backend);
        state.close_all_overlays();
        state.command_query.clear();
    }
}
