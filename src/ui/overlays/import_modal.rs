use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Align2, Color32, CornerRadius, Id, Pos2, Sense, Vec2};

use crate::backend::Backend;
use crate::events::{BackendEvent, ToastKind};
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::Icon;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::widgets::{icon_button, pill_chip};

static M3U_DIALOG_OPEN: AtomicBool = AtomicBool::new(false);

/// Frameless GPU Glass Import Modal (zero egui::Window chrome!)
pub fn show_import_modal(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let is_open = state.active_overlay.is_import();
    let was_open_id = Id::new("import_modal_was_open");
    let was_open = ctx
        .data_mut(|d| d.get_temp::<bool>(was_open_id))
        .unwrap_or(false);
    if is_open != was_open {
        ctx.data_mut(|d| d.insert_temp(was_open_id, is_open));
        if is_open && !state.import_loading {
            state.import_result = None;
        }
    }

    let raw = ctx.animate_bool_with_time(Id::new("import_modal_anim"), is_open, MotionSpec::BASE_SEC);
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
        (screen.height() - 56.0).min(410.0).max(240.0),
    );
    let card_pos = Pos2::new(
        screen.center().x - card_size.x * 0.5,
        top_y + ((backdrop_size.y - card_size.y) * 0.5).max(8.0) + (1.0 - anim) * 14.0,
    );
    let card_r = egui::Rect::from_min_size(card_pos, card_size);

    egui::Area::new(Id::new("abyss_import_overlay"))
        .order(egui::Order::Foreground)
        .constrain(false)
        .fade_in(false)
        .fixed_pos(Pos2::new(screen.left(), top_y))
        .default_size(backdrop_size)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(backdrop_size, Sense::click());
            let dim_a = if colors.is_light { 92.0 } else { 160.0 };
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(10, 12, 18, (dim_a * anim).round() as u8),
            );

            let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(card_r));
            card_ui.multiply_opacity(anim);
            card_ui.painter().rect_filled(
                card_r.translate(Vec2::new(0.0, 10.0)).expand(2.0),
                RadiusToken::Xl.corner(),
                Color32::from_rgba_unmultiplied(0, 0, 0, if colors.is_light { 28 } else { 110 }),
            );
            paint_glass_surface(
                card_ui.painter(),
                card_r,
                shaders,
                RadiusToken::Xl.px(),
                colors.bg_surface,
                BorderKind::Subtle.color(colors, 0.0),
                colors.specular_top,
                colors.accent,
                0.0,
            );

            let mut inner = card_ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(24.0)));
            inner.horizontal(|ui| {
                ui.label(FontRole::Title.text("Импорт плейлистов", colors.text_primary));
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

            inner.add_space(6.0);

            ScrollKind::Modal
                .area("import_modal_scroll")
                .max_height((card_size.y - 90.0).max(140.0))
                .auto_shrink([false, false])
                .show(&mut inner, |ui| {
                    ui.add(
                        egui::Label::new(FontRole::Caption.text(
                            "Вставьте ссылку Spotify, SoundCloud, Abyss или список треков (Исполнитель - Название):",
                            colors.text_muted,
                        ))
                        .wrap(),
                    );
                    ui.add_space(10.0);
                    ui.add_sized(
                        Vec2::new(ui.available_width(), 96.0),
                        egui::TextEdit::multiline(&mut state.import_input)
                            .hint_text("https://open.spotify.com/playlist/... или https://soundcloud.com/..."),
                    );
                    ui.add_space(12.0);

                    ui.horizontal_wrapped(|ui| {
                        ui.label(FontRole::Caption.text("Куда:", colors.text_secondary));
                        for (id, lbl) in [
                            ("new_playlist", "Новый плейлист"),
                            ("favorites", "Мне нравится"),
                        ] {
                            if pill_chip(ui, lbl, state.import_destination == id, colors)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                state.import_destination = id.to_string();
                            }
                        }
                    });

                    if state.import_destination == "new_playlist" {
                        ui.add_space(8.0);
                        ui.add_sized(
                            Vec2::new(ui.available_width(), 34.0),
                            egui::TextEdit::singleline(&mut state.import_playlist_name)
                                .hint_text("Название плейлиста (необязательно)"),
                        );
                    }

                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        let m3u_disabled =
                            state.import_loading || M3U_DIALOG_OPEN.load(Ordering::Acquire);
                        let (m3u_r, m3u_resp) = ui.allocate_exact_size(
                            Vec2::new(156.0, 38.0),
                            if m3u_disabled {
                                Sense::hover()
                            } else {
                                Sense::click()
                            },
                        );
                        let m3u_bg = if m3u_disabled {
                            with_alpha(colors.bg_elevated, 110)
                        } else if m3u_resp.hovered() {
                            colors.bg_hover
                        } else {
                            colors.bg_elevated
                        };
                        let m3u_fg = if m3u_disabled {
                            colors.text_muted
                        } else {
                            colors.text_primary
                        };
                        ui.painter()
                            .rect_filled(m3u_r, CornerRadius::same(10), m3u_bg);
                        ui.painter().rect_stroke(
                            m3u_r,
                            CornerRadius::same(10),
                            egui::Stroke::new(
                                1.0_f32,
                                if m3u_disabled {
                                    colors.border
                                } else {
                                    colors.border_hover
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().text(
                            m3u_r.center(),
                            Align2::CENTER_CENTER,
                            "Файл .m3u / .m3u8",
                            FontRole::Caption.font_id(),
                            m3u_fg,
                        );
                        let m3u_clicked = if m3u_disabled {
                            false
                        } else {
                            m3u_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                        };
                        if m3u_clicked && !M3U_DIALOG_OPEN.swap(true, Ordering::AcqRel) {
                            let backend_bg = backend.clone();
                            let dest = state.import_destination.clone();
                            let pl_name = if state.import_playlist_name.trim().is_empty() {
                                None
                            } else {
                                Some(state.import_playlist_name.clone())
                            };
                            std::thread::spawn(move || {
                                let picked = rfd::FileDialog::new()
                                    .add_filter("M3U Playlist", &["m3u8", "m3u"])
                                    .pick_file();
                                M3U_DIALOG_OPEN.store(false, Ordering::Release);
                                if let Some(path) = picked {
                                    backend_bg.bus.send(BackendEvent::Toast {
                                        kind: ToastKind::Info,
                                        message: "Импортируем плейлист .m3u...".to_string(),
                                    });
                                    backend_bg.import_m3u_file_async(
                                        path.to_string_lossy().to_string(),
                                        dest,
                                        None,
                                        pl_name,
                                    );
                                }
                            });
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let import_disabled =
                                state.import_loading || state.import_input.trim().is_empty();
                            let (btn_r, btn_resp) = ui.allocate_exact_size(
                                Vec2::new(152.0, 38.0),
                                if import_disabled {
                                    Sense::hover()
                                } else {
                                    Sense::click()
                                },
                            );
                            let btn_bg = if import_disabled {
                                with_alpha(colors.contrast_btn_bg, 95)
                            } else {
                                colors.contrast_btn_bg
                            };
                            let btn_fg = if import_disabled {
                                with_alpha(colors.contrast_btn_fg, 160)
                            } else {
                                colors.contrast_btn_fg
                            };
                            ui.painter()
                                .rect_filled(btn_r, CornerRadius::same(10), btn_bg);
                            ui.painter().text(
                                btn_r.center(),
                                Align2::CENTER_CENTER,
                                if state.import_loading {
                                    "Импортируется..."
                                } else {
                                    "Импортировать"
                                },
                                FontRole::Card.font_id(),
                                btn_fg,
                            );
                            let import_clicked = if import_disabled {
                                false
                            } else {
                                btn_resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                            };
                            if import_clicked {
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
                        ui.add_space(10.0);
                        ui.add(
                            egui::Label::new(FontRole::Caption.text(
                                format!(
                                    "Готово! Найдено {}, сопоставлено: Яндекс {}, SoundCloud {}",
                                    res.total_found, res.matched_yandex, res.matched_soundcloud
                                ),
                                colors.success,
                            ))
                            .wrap(),
                        );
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
}
