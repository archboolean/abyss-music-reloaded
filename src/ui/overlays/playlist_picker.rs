use egui::{Color32, CornerRadius, Id, Sense, Vec2};

use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{ActiveOverlay, AppState};
use crate::ui::design_system::{BorderKind, FontRole, RadiusToken, ScrollKind};
use crate::ui::icons::Icon;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::AbyssColors;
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

    let card_size = Vec2::new(380.0, 340.0);
    let card_pos = screen.center() - card_size * 0.5;

    egui::Area::new(Id::new("abyss_playlist_picker_card"))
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

            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(20.0)));
            inner.horizontal(|ui| {
                ui.label(FontRole::Section.text("Добавить в плейлист", colors.text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, 26.0, colors.text_secondary, colors.bg_hover, "Закрыть")
                        .clicked()
                    {
                        done = true;
                    }
                });
            });
            inner.label(FontRole::Caption.text(
                format!("{} — {}", track.artist, track.title),
                colors.text_muted,
            ));
            inner.add_space(10.0);

            inner.horizontal(|ui| {
                ui.add_sized(
                    Vec2::new(230.0, 32.0),
                    egui::TextEdit::singleline(&mut state.playlist_picker_new_name)
                        .hint_text("Новый плейлист..."),
                );
                if ui.button("Создать").clicked() && !state.playlist_picker_new_name.trim().is_empty()
                {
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
            });

            inner.add_space(10.0);
            let pls = state.playlists.clone();
            ScrollKind::Modal
                .area("pl_picker_scroll")
                .max_height(190.0)
                .show(&mut inner, |ui| {
                    for pl in pls {
                        if ui
                            .selectable_label(false, format!("{} ({})", pl.name, pl.track_ids.len()))
                            .clicked()
                        {
                            if backend.add_track_to_playlist(&pl.id, &track).is_ok() {
                                if let Some(p) = state.playlists.iter_mut().find(|p| p.id == pl.id) {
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
                    }
                });
        });

    if done {
        state.close_all_overlays();
    }
}
