use egui::{Color32, CornerRadius, Id, Pos2, Rect, Sense, Vec2};

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::widgets::{draw_cover_art, icon_button};

pub fn show_queue_drawer(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let raw = ctx.animate_bool_with_time(
        Id::new("queue_drawer_anim"),
        state.active_overlay.is_queue(),
        MotionSpec::BASE_SEC,
    );
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let screen = ctx.screen_rect();
    egui::Area::new(Id::new("queue_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, (110.0 * anim) as u8),
            );
            if bg_resp.clicked() {
                state.close_all_overlays();
            }
        });

    let drawer_w = 346.0;
    let x = screen.right() - (drawer_w + 14.0) * anim;
    let drawer_rect = Rect::from_min_max(
        Pos2::new(x, screen.top() + 44.0),
        Pos2::new(x + drawer_w, screen.bottom() - 102.0),
    );

    egui::Area::new(Id::new("queue_drawer_area"))
        .order(egui::Order::Tooltip)
        .fixed_pos(drawer_rect.min)
        .show(ctx, |ui| {
            let (card_r, _) = ui.allocate_exact_size(drawer_rect.size(), Sense::hover());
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
            inner.horizontal(|ui| {
                ui.label(FontRole::Section.text(
                    format!("Очередь ({})", state.queue.len()),
                    colors.text_primary,
                ));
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
                    if ui.small_button("Очистить").clicked() {
                        state.queue.clear();
                        state.queue_index = 0;
                    }
                });
            });

            inner.add_space(10.0);

            let queue = state.queue.clone();
            let cur_idx = state.queue_index;
            let mut remove_idx: Option<usize> = None;

            ScrollKind::Modal
                .area("queue_drawer_scroll")
                .show(&mut inner, |ui| {
                    for (i, t) in queue.iter().enumerate() {
                        let is_cur = i == cur_idx
                            && state.current_track.as_ref().map(|c| c.id.as_str())
                                == Some(t.id.as_str());
                        let (r, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 50.0),
                            Sense::click(),
                        );
                        if is_cur {
                            ui.painter().rect_filled(
                                r,
                                CornerRadius::same(10),
                                with_alpha(colors.accent, 28),
                            );
                        } else if resp.hovered() {
                            ui.painter()
                                .rect_filled(r, CornerRadius::same(10), colors.bg_hover);
                        }
                        let cov = Rect::from_min_size(r.min + Vec2::new(6.0, 7.0), Vec2::splat(36.0));
                        draw_cover_art(
                            ui,
                            cov,
                            7,
                            t.cover_url.as_deref(),
                            None,
                            &t.title,
                            images,
                            is_cur,
                            state.playback.is_playing,
                            state.playback.audio_level,
                            colors,
                        );
                        let clip = Rect::from_min_max(
                            Pos2::new(r.left() + 50.0, r.top()),
                            Pos2::new(r.right() - 32.0, r.bottom()),
                        );
                        let p = ui.painter().with_clip_rect(clip);
                        p.text(
                            Pos2::new(clip.left(), r.top() + 17.0),
                            egui::Align2::LEFT_CENTER,
                            &t.title,
                            FontRole::Card.font_id(),
                            if is_cur { colors.accent } else { colors.text_primary },
                        );
                        p.text(
                            Pos2::new(clip.left(), r.top() + 35.0),
                            egui::Align2::LEFT_CENTER,
                            &t.artist,
                            FontRole::Micro.font_id(),
                            colors.text_muted,
                        );

                        let del_r = Rect::from_center_size(
                            Pos2::new(r.right() - 16.0, r.center().y),
                            Vec2::splat(22.0),
                        );
                        let del_resp = ui.interact(del_r, resp.id.with("qdel"), Sense::click());
                        if resp.hovered() || del_resp.hovered() {
                            crate::ui::icons::draw_icon(
                                ui.painter(),
                                del_r.shrink(5.0),
                                Icon::Close,
                                colors.text_muted,
                            );
                        }
                        if del_resp.clicked() {
                            remove_idx = Some(i);
                        } else if resp.clicked() {
                            state.queue_index = i;
                            state.play_track_in_queue(t.clone(), None, false, backend);
                        }
                    }
                });

            if let Some(ri) = remove_idx {
                if ri < state.queue.len() {
                    state.queue.remove(ri);
                    if ri < state.queue_index && state.queue_index > 0 {
                        state.queue_index -= 1;
                    }
                }
            }
        });
}
