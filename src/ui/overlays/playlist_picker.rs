use egui::{Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{ActiveOverlay, AppState};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, cover_gradient_colors, with_alpha, AbyssColors};
use crate::ui::widgets::icon_button;

/// Frameless GPU Glass Playlist Picker Modal
pub fn show_playlist_picker(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let track = match &state.active_overlay {
        ActiveOverlay::PlaylistPicker(t) => t.clone(),
        _ => return,
    };

    let screen = ctx.screen_rect();
    let mut done = false;

    egui::Area::new(Id::new("pl_picker_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(bg_r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 155));
            if bg_resp.clicked() {
                done = true;
            }
        });

    let card_w = (screen.width() - 32.0).clamp(320.0, 420.0);
    let card_h = (screen.height() - 48.0).clamp(300.0, 390.0);
    let card_size = Vec2::new(card_w, card_h);
    let card_pos = screen.center() - card_size * 0.5;

    egui::Area::new(Id::new("abyss_playlist_picker_card"))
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

            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(20.0)));
            inner.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                draw_icon(ui.painter(), ic_r, Icon::ListPlus, colors.accent);
                ui.label(FontRole::Section.text("Добавить в плейлист", colors.text_primary));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::Close,
                        26.0,
                        colors.text_secondary,
                        colors.bg_hover,
                        "Закрыть",
                    )
                    .clicked()
                    {
                        done = true;
                    }
                });
            });
            inner.add_space(4.0);
            inner.add(
                egui::Label::new(FontRole::Caption.text(
                    format!("{} — {}", track.artist, track.title),
                    colors.text_muted,
                ))
                .truncate(),
            );
            inner.add_space(12.0);

            // Create new playlist row: vertically centered 36px TextEdit + matching 36px Создать button
            let mut submit_create = false;
            inner.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let btn_w = 94.0;
                let input_w = (ui.available_width() - btn_w - 8.0).max(150.0);

                let edit_resp = ui.add_sized(
                    Vec2::new(input_w, 36.0),
                    egui::TextEdit::singleline(&mut state.playlist_picker_new_name)
                        .hint_text("Новый плейлист...")
                        .font(FontRole::Body.font_id())
                        .vertical_align(Align::Center)
                        .margin(egui::Margin::symmetric(12, 8)),
                );
                if edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    submit_create = true;
                }

                let can_create = !state.playlist_picker_new_name.trim().is_empty();
                let (btn_r, btn_resp) =
                    ui.allocate_exact_size(Vec2::new(btn_w, 36.0), Sense::click());
                let btn_resp = if can_create {
                    btn_resp.on_hover_cursor(CursorIcon::PointingHand)
                } else {
                    btn_resp
                };
                let hover_t = MotionSpec::animate_bool(
                    ui,
                    btn_resp.id,
                    can_create && btn_resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                let btn_bg = if can_create {
                    blend(colors.accent, Color32::WHITE, hover_t * 0.12)
                } else {
                    colors.bg_elevated
                };
                let btn_fg = if can_create {
                    colors.accent_on
                } else {
                    colors.text_muted
                };
                ui.painter()
                    .rect_filled(btn_r, RadiusToken::Sm.corner(), btn_bg);
                if !can_create {
                    ui.painter().rect_stroke(
                        btn_r,
                        RadiusToken::Sm.corner(),
                        Stroke::new(1.0_f32, colors.border),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.painter().text(
                    btn_r.center(),
                    Align2::CENTER_CENTER,
                    "Создать",
                    FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
                    btn_fg,
                );
                if btn_resp.clicked() && can_create {
                    submit_create = true;
                }
            });

            if submit_create && !state.playlist_picker_new_name.trim().is_empty() {
                let name = state.playlist_picker_new_name.trim().to_string();
                let id = format!("pl-{}", crate::backend::db::now_unix_ms());
                if let Ok(mut pl) = backend.create_playlist(&id, &name) {
                    if backend.add_track_to_playlist(&id, &track).is_ok() {
                        pl.track_ids.push(track.id.clone());
                        state.playlists.push(pl);
                        state.playlist_picker_new_name.clear();
                        state.push_toast(
                            ToastKind::Success,
                            format!("Добавлено в «{}»", name),
                        );
                        done = true;
                    }
                }
            }

            inner.add_space(12.0);
            let pls = state.playlists.clone();
            let scroll_max_h = inner.available_height().max(100.0);
            ScrollKind::Modal
                .area("pl_picker_scroll")
                .max_height(scroll_max_h)
                .show(&mut inner, |ui| {
                    if pls.is_empty() {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            ui.label(FontRole::Caption.text(
                                "Пока нет ни одного плейлиста — создай выше",
                                colors.text_muted,
                            ));
                        });
                        return;
                    }

                    for pl in pls {
                        let already_added = pl.track_ids.contains(&track.id);
                        let (row_r, row_resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 44.0),
                            Sense::click(),
                        );
                        let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
                        let hover_t = MotionSpec::animate_bool(
                            ui,
                            row_resp.id,
                            row_resp.hovered(),
                            MotionPreset::InteractivePress,
                        );

                        let base_bg = if already_added {
                            blend(colors.bg_elevated, colors.accent, 0.12)
                        } else {
                            colors.bg_elevated
                        };
                        let bg = blend(base_bg, colors.bg_hover, hover_t);
                        let border_col = if already_added {
                            blend(with_alpha(colors.accent, 110), colors.border_hover, hover_t)
                        } else {
                            blend(colors.border, colors.border_hover, hover_t)
                        };

                        ui.painter()
                            .rect_filled(row_r, RadiusToken::Sm.corner(), bg);
                        ui.painter().rect_stroke(
                            row_r,
                            RadiusToken::Sm.corner(),
                            Stroke::new(1.0_f32, border_col),
                            egui::StrokeKind::Inside,
                        );

                        // Small music icon tile on left
                        let tile_r = Rect::from_center_size(
                            Pos2::new(row_r.left() + 24.0, row_r.center().y),
                            Vec2::splat(28.0),
                        );
                        let (tile_c1, _) = cover_gradient_colors(&pl.id);
                        ui.painter()
                            .rect_filled(tile_r, RadiusToken::Xs.corner(), tile_c1);
                        draw_icon(
                            ui.painter(),
                            tile_r.shrink(7.0),
                            Icon::Music,
                            Color32::WHITE,
                        );

                        // Right-aligned track count pill "(N)" + optional checkmark if already in playlist
                        let count_text = format!("({})", pl.track_ids.len());
                        let count_font = FontRole::Micro.font_id();
                        let count_galley = ui.painter().layout_no_wrap(
                            count_text.clone(),
                            count_font.clone(),
                            colors.text_muted,
                        );
                        let pill_w = (count_galley.size().x + 14.0).max(28.0);
                        let pill_h = 22.0;
                        let mut right_cursor = row_r.right() - 10.0;

                        if already_added {
                            let chk_r = Rect::from_center_size(
                                Pos2::new(right_cursor - 7.0, row_r.center().y),
                                Vec2::splat(14.0),
                            );
                            draw_icon(ui.painter(), chk_r, Icon::Check, colors.accent);
                            right_cursor -= 22.0;
                        }

                        let pill_r = Rect::from_min_max(
                            Pos2::new(right_cursor - pill_w, row_r.center().y - pill_h * 0.5),
                            Pos2::new(right_cursor, row_r.center().y + pill_h * 0.5),
                        );
                        ui.painter().rect_filled(
                            pill_r,
                            CornerRadius::same(11),
                            with_alpha(colors.bg_base, 180),
                        );
                        ui.painter().text(
                            pill_r.center(),
                            Align2::CENTER_CENTER,
                            count_text,
                            count_font,
                            colors.text_secondary,
                        );

                        // Playlist name clipped between icon tile and right pill
                        let text_left = tile_r.right() + 10.0;
                        let text_right = (pill_r.left() - 10.0).max(text_left);
                        let name_clip = Rect::from_min_max(
                            Pos2::new(text_left, row_r.top()),
                            Pos2::new(text_right, row_r.bottom()),
                        );
                        ui.painter().with_clip_rect(name_clip).text(
                            Pos2::new(text_left, row_r.center().y),
                            Align2::LEFT_CENTER,
                            &pl.name,
                            FontRole::Card.font_id(),
                            colors.text_primary,
                        );

                        if row_resp.clicked() {
                            if already_added {
                                done = true;
                            } else if backend.add_track_to_playlist(&pl.id, &track).is_ok() {
                                if let Some(p) =
                                    state.playlists.iter_mut().find(|p| p.id == pl.id)
                                {
                                    if !p.track_ids.contains(&track.id) {
                                        p.track_ids.push(track.id.clone());
                                    }
                                }
                                state.push_toast(
                                    ToastKind::Success,
                                    format!("Добавлено в «{}»", pl.name),
                                );
                                done = true;
                            }
                        }

                        ui.add_space(6.0);
                    }
                });
        });

    if done {
        state.close_all_overlays();
    }
}
