use egui::{Align2, Color32, CornerRadius, Id, Sense, Vec2};

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionSpec, RadiusToken};
use crate::ui::icons::Icon;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::AbyssColors;
use crate::ui::widgets::{icon_button, pill_chip};

/// Frameless GPU Glass Import Modal (zero egui::Window chrome!)
pub fn show_import_modal(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let raw = ctx.animate_bool_with_time(
        Id::new("import_modal_anim"),
        state.active_overlay.is_import(),
        MotionSpec::BASE_SEC,
    );
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let screen = ctx.screen_rect();
    egui::Area::new(Id::new("import_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, (165.0 * anim) as u8),
            );
            if bg_resp.clicked() {
                state.close_all_overlays();
            }
        });

    let card_size = Vec2::new(540.0_f32.min(screen.width() - 40.0), 390.0);
    let card_pos = screen.center() - card_size * 0.5 + Vec2::new(0.0, (1.0 - anim) * 14.0);

    egui::Area::new(Id::new("abyss_import_modal_card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(card_pos)
        .show(ctx, |ui| {
            let (card_r, _) = ui.allocate_exact_size(card_size, Sense::hover());
            paint_glass_surface(
                ui.painter(),
                card_r,
                shaders,
                RadiusToken::Xl.px(),
                colors.bg_surface,
                BorderKind::Subtle.color(colors, 0.0),
                colors.specular_top,
                colors.accent,
                0.0,
            );

            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(24.0)));
            inner.horizontal(|ui| {
                ui.label(FontRole::Title.text("Импорт плейлистов", colors.text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, 28.0, colors.text_secondary, colors.bg_hover, "Закрыть")
                        .clicked()
                    {
                        state.close_all_overlays();
                    }
                });
            });

            inner.add_space(6.0);
            inner.label(FontRole::Caption.text(
                "Вставьте ссылку Spotify, SoundCloud, Abyss или список треков (Исполнитель - Название):",
                colors.text_muted,
            ));
            inner.add_space(10.0);
            inner.add_sized(
                Vec2::new(inner.available_width(), 96.0),
                egui::TextEdit::multiline(&mut state.import_input)
                    .hint_text("https://open.spotify.com/playlist/... или https://soundcloud.com/..."),
            );
            inner.add_space(12.0);

            inner.horizontal(|ui| {
                ui.label(FontRole::Caption.text("Куда:", colors.text_secondary));
                for (id, lbl) in [
                    ("new_playlist", "Новый плейлист"),
                    ("favorites", "Мне нравится"),
                ] {
                    if pill_chip(ui, lbl, state.import_destination == id, colors).clicked() {
                        state.import_destination = id.to_string();
                    }
                }
            });

            if state.import_destination == "new_playlist" {
                inner.add_space(8.0);
                inner.add_sized(
                    Vec2::new(inner.available_width(), 34.0),
                    egui::TextEdit::singleline(&mut state.import_playlist_name)
                        .hint_text("Название плейлиста (необязательно)"),
                );
            }

            inner.add_space(16.0);
            inner.horizontal(|ui| {
                let (m3u_r, m3u_resp) =
                    ui.allocate_exact_size(Vec2::new(152.0, 38.0), Sense::click());
                ui.painter()
                    .rect_filled(m3u_r, CornerRadius::same(10), colors.bg_elevated);
                ui.painter().rect_stroke(
                    m3u_r,
                    CornerRadius::same(10),
                    egui::Stroke::new(1.0_f32, colors.border_hover),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    m3u_r.center(),
                    Align2::CENTER_CENTER,
                    "Файл .m3u / .m3u8",
                    FontRole::Caption.font_id(),
                    colors.text_primary,
                );
                if m3u_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    && !state.import_loading
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("M3U Playlist", &["m3u8", "m3u"])
                        .pick_file()
                    {
                        state.import_loading = true;
                        state.import_result = None;
                        backend.import_m3u_file_async(
                            path.to_string_lossy().to_string(),
                            state.import_destination.clone(),
                            None,
                            if state.import_playlist_name.trim().is_empty() {
                                None
                            } else {
                                Some(state.import_playlist_name.clone())
                            },
                        );
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (btn_r, btn_resp) =
                        ui.allocate_exact_size(Vec2::new(152.0, 38.0), Sense::click());
                    ui.painter()
                        .rect_filled(btn_r, CornerRadius::same(10), colors.contrast_btn_bg);
                    ui.painter().text(
                        btn_r.center(),
                        Align2::CENTER_CENTER,
                        if state.import_loading {
                            "Импортируется..."
                        } else {
                            "Импортировать"
                        },
                        FontRole::Card.font_id(),
                        colors.contrast_btn_fg,
                    );
                    if btn_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !state.import_loading
                        && !state.import_input.trim().is_empty()
                    {
                        state.import_loading = true;
                        state.import_result = None;
                        backend.import_external_async(
                            state.import_input.clone(),
                            state.import_destination.clone(),
                            None,
                            if state.import_playlist_name.trim().is_empty() {
                                None
                            } else {
                                Some(state.import_playlist_name.clone())
                            },
                        );
                    }
                });
            });

            if let Some(ref res) = state.import_result {
                inner.add_space(8.0);
                inner.label(FontRole::Caption.text(
                    format!(
                        "Готово! Найдено {}, сопоставлено: Яндекс {}, SoundCloud {}",
                        res.total_found, res.matched_yandex, res.matched_soundcloud
                    ),
                    colors.success,
                ));
            }
        });
}
