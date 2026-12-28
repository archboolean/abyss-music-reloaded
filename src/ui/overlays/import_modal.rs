use egui::{Align, Align2, Color32, CornerRadius, Id, Sense, Stroke, Vec2};

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::Icon;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::AbyssColors;
use crate::ui::widgets::{icon_button, pill_chip};

/// Frameless GPU Glass Import Modal (с выбором «Новый плейлист» / «В плейлист» / «Мне нравится» и .m3u8)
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

    let target_pl_mem_id = Id::new("import_target_playlist_id");
    let mut selected_pl_id: Option<String> = ctx.data(|d| d.get_temp(target_pl_mem_id));
    if selected_pl_id.is_none() {
        selected_pl_id = state.playlists.first().map(|p| p.id.clone());
    }

    let desired_h = if state.import_destination == "existing_playlist" {
        500.0_f32
    } else {
        445.0_f32
    };
    let card_size = Vec2::new(
        560.0_f32.min(screen.width() - 40.0),
        desired_h.min(screen.height() - 48.0),
    );
    let card_pos = screen.center() - card_size * 0.5 + Vec2::new(0.0, (1.0 - anim) * 14.0);

    egui::Area::new(Id::new("abyss_import_modal_card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(card_pos)
        .show(ctx, |ui| {
            let (card_r, _) = ui.allocate_exact_size(card_size, Sense::click());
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
            inner.add(
                egui::Label::new(FontRole::Caption.text(
                    "Вставьте ссылку Spotify, SoundCloud, Abyss, список треков или выберите файл .m3u8:",
                    colors.text_muted,
                ))
                .wrap(),
            );
            inner.add_space(10.0);
            inner.add_sized(
                Vec2::new(inner.available_width(), 92.0),
                egui::TextEdit::multiline(&mut state.import_input)
                    .margin(egui::Margin::symmetric(12, 8))
                    .hint_text("https://open.spotify.com/playlist/... или https://soundcloud.com/..."),
            );
            inner.add_space(10.0);

            inner.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                ui.label(FontRole::Caption.text("Куда:", colors.text_secondary));
                for (id, lbl) in [
                    ("new_playlist", "Новый плейлист"),
                    ("existing_playlist", "В плейлист"),
                    ("favorites", "Мне нравится"),
                ] {
                    if pill_chip(ui, lbl, state.import_destination == id, colors).clicked() {
                        state.import_destination = id.to_string();
                    }
                }
            });

            if state.import_destination == "new_playlist" {
                inner.add_space(10.0);
                inner.add_sized(
                    Vec2::new(inner.available_width(), 36.0),
                    egui::TextEdit::singleline(&mut state.import_playlist_name)
                        .vertical_align(Align::Center)
                        .margin(egui::Margin::symmetric(12, 8))
                        .hint_text("Название плейлиста (необязательно)"),
                );
            } else if state.import_destination == "existing_playlist" {
                inner.add_space(10.0);
                if state.playlists.is_empty() {
                    inner.label(FontRole::Caption.text(
                        "У вас пока нет плейлистов — выберите «Новый плейлист».",
                        colors.text_muted,
                    ));
                } else {
                    ScrollKind::Modal
                        .area("import_existing_pl_list")
                        .max_height(104.0)
                        .show(&mut inner, |ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            let pls = state.playlists.clone();
                            for pl in pls {
                                let is_sel = selected_pl_id.as_deref() == Some(pl.id.as_str());
                                let (r, resp) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 34.0),
                                    Sense::click(),
                                );
                                ui.painter().rect_filled(
                                    r,
                                    CornerRadius::same(8),
                                    if is_sel {
                                        colors.bg_elevated
                                    } else if resp.hovered() {
                                        colors.bg_hover
                                    } else {
                                        Color32::TRANSPARENT
                                    },
                                );
                                if is_sel {
                                    ui.painter().rect_stroke(
                                        r,
                                        CornerRadius::same(8),
                                        Stroke::new(1.0_f32, colors.accent),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                ui.painter().text(
                                    egui::Pos2::new(r.left() + 12.0, r.center().y),
                                    Align2::LEFT_CENTER,
                                    &pl.name,
                                    FontRole::Caption.font_id(),
                                    if is_sel {
                                        colors.text_primary
                                    } else {
                                        colors.text_secondary
                                    },
                                );
                                ui.painter().text(
                                    egui::Pos2::new(r.right() - 12.0, r.center().y),
                                    Align2::RIGHT_CENTER,
                                    format!("{} тр.", pl.track_ids.len()),
                                    FontRole::Micro.font_id(),
                                    colors.text_muted,
                                );
                                if resp
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    selected_pl_id = Some(pl.id.clone());
                                    ctx.data_mut(|d| {
                                        d.insert_temp(target_pl_mem_id, selected_pl_id.clone());
                                    });
                                }
                            }
                        });
                }
            }

            inner.add_space(14.0);
            inner.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(FontRole::Caption.text("Файл .m3u8", colors.text_primary))
                            .fill(colors.bg_elevated)
                            .stroke(Stroke::new(1.0_f32, colors.border))
                            .corner_radius(CornerRadius::same(10))
                            .min_size(Vec2::new(112.0, 38.0)),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Выберите файл .m3u8")
                        .add_filter("M3U8 Playlist", &["m3u8", "m3u"])
                        .pick_file()
                    {
                        if let Ok(content) = std::fs::read_to_string(&path) {
                            state.import_input = content;
                            if state.import_playlist_name.trim().is_empty() {
                                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                    state.import_playlist_name = stem.to_string();
                                }
                            }
                        }
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_submit = !state.import_loading
                        && !state.import_input.trim().is_empty()
                        && (state.import_destination != "existing_playlist"
                            || selected_pl_id.is_some());
                    let (btn_r, btn_resp) =
                        ui.allocate_exact_size(Vec2::new(152.0, 38.0), Sense::click());
                    ui.painter().rect_filled(
                        btn_r,
                        CornerRadius::same(10),
                        if can_submit {
                            colors.contrast_btn_bg
                        } else {
                            colors.bg_elevated
                        },
                    );
                    ui.painter().text(
                        btn_r.center(),
                        Align2::CENTER_CENTER,
                        if state.import_loading {
                            "Импортируется..."
                        } else {
                            "Импортировать"
                        },
                        FontRole::Card.font_id(),
                        if can_submit {
                            colors.contrast_btn_fg
                        } else {
                            colors.text_muted
                        },
                    );
                    if btn_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && can_submit
                    {
                        state.import_loading = true;
                        state.import_result = None;
                        let target_pl = if state.import_destination == "existing_playlist" {
                            selected_pl_id.clone()
                        } else {
                            None
                        };
                        let pl_name = if state.import_destination == "new_playlist"
                            && !state.import_playlist_name.trim().is_empty()
                        {
                            Some(state.import_playlist_name.clone())
                        } else {
                            None
                        };
                        backend.import_external_async(
                            state.import_input.clone(),
                            state.import_destination.clone(),
                            target_pl,
                            pl_name,
                        );
                    }
                });
            });

            if let Some(ref res) = state.import_result {
                inner.add_space(8.0);
                inner.add(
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
}
