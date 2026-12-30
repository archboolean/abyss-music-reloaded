use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::db::QueueState;
use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::design_system::{
    font_semibold, BorderKind, FontRole, MotionSpec, RadiusToken, ScrollKind,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::{draw_track_cover_art, icon_button};

enum QueueAction {
    Play(usize),
    Remove(usize),
    Clear,
}

fn persist_queue_async(state: &AppState, backend: &Backend) {
    let qstate = QueueState {
        track_ids: state.queue.iter().map(|t| t.id.clone()).collect(),
        current_track_id: state.current_track.as_ref().map(|t| t.id.clone()),
        position_sec: state.playback.position_sec,
        queue_tracks: state.queue.iter().take(120).cloned().collect(),
    };
    backend.save_queue_state_async(qstate);
}

pub fn show_queue_drawer(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let is_open = state.active_overlay.is_queue();
    let raw = ctx.animate_bool_with_time(
        Id::new("queue_drawer_anim"),
        is_open,
        MotionSpec::BASE_SEC,
    );
    let animating = raw > 0.001 && raw < 0.999;
    ctx.data_mut(|d| d.insert_temp(Id::new("queue_drawer_animating"), animating));
    if animating {
        ctx.request_repaint();
    }
    let anim = MotionSpec::ease_standard(raw);
    if !is_open && anim <= 0.003 {
        return;
    }

    let screen = ctx.screen_rect();
    let top_y = screen.top() + 34.0;
    let backdrop_size = Vec2::new(screen.width(), (screen.height() - 34.0).max(100.0));
    let drawer_w = 346.0_f32.min((screen.width() - 28.0).max(260.0));
    let bottom_clearance = if screen.width() <= 900.0 { 132.0 } else { 102.0 };
    let x = screen.right() + 14.0 - (drawer_w + 28.0) * anim;
    let drawer_rect = Rect::from_min_max(
        Pos2::new(x, top_y + 10.0),
        Pos2::new(x + drawer_w, (screen.bottom() - bottom_clearance).max(top_y + 180.0)),
    );

    let mut action: Option<QueueAction> = None;

    egui::Area::new(Id::new("abyss_queue_overlay"))
        .order(egui::Order::Foreground)
        .constrain(false)
        .fade_in(false)
        .fixed_pos(Pos2::new(screen.left(), top_y))
        .default_size(backdrop_size)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(backdrop_size, Sense::click());
            let dim_a = if colors.is_light { 74.0 } else { 110.0 };
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(10, 12, 18, (dim_a * anim).round() as u8),
            );

            let card_r = drawer_rect;
            let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(card_r));
            card_ui.multiply_opacity(anim);
            card_ui.painter().rect_filled(
                card_r.translate(Vec2::new(0.0, 8.0)).expand(2.0),
                RadiusToken::Lg.corner(),
                Color32::from_rgba_unmultiplied(0, 0, 0, if colors.is_light { 24 } else { 96 }),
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
                    if !state.queue.is_empty() {
                        ui.add_space(4.0);
                        let font = FontId::new(11.5, font_semibold());
                        let g = ui
                            .painter()
                            .layout_no_wrap("Очистить".to_string(), font, Color32::WHITE);
                        let (cr, cresp) = ui.allocate_exact_size(
                            Vec2::new(g.size().x + 20.0, 26.0),
                            Sense::click(),
                        );
                        let bg = if cresp.hovered() {
                            with_alpha(colors.danger, 36)
                        } else {
                            colors.bg_elevated
                        };
                        let bd = if cresp.hovered() {
                            with_alpha(colors.danger, 120)
                        } else {
                            colors.border
                        };
                        let fg = if cresp.hovered() {
                            colors.danger
                        } else {
                            colors.text_secondary
                        };
                        ui.painter().rect_filled(cr, CornerRadius::same(8), bg);
                        ui.painter().rect_stroke(
                            cr,
                            CornerRadius::same(8),
                            Stroke::new(1.0_f32, bd),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().galley_with_override_text_color(
                            cr.center() - g.size() * 0.5,
                            g,
                            fg,
                        );
                        if cresp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            action = Some(QueueAction::Clear);
                        }
                    }
                });
            });

            inner.add_space(10.0);

            if state.queue.is_empty() {
                inner.add_space(48.0);
                inner.vertical_centered(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                    draw_icon(ui.painter(), ic_r, Icon::Queue, colors.text_muted);
                    ui.add_space(8.0);
                    ui.label(FontRole::Card.text("Очередь пуста", colors.text_secondary));
                    ui.add_space(2.0);
                    ui.label(FontRole::Micro.text(
                        "Включите любой трек или Мою волну",
                        colors.text_muted,
                    ));
                });
                return;
            }

            let cur_idx = state.queue_index;
            let cur_track_id = state.current_track.as_ref().map(|c| c.id.as_str());
            let is_playing = state.playback.is_playing;
            let audio_level = state.playback.audio_level;
            let queue_len = state.queue.len();

            ScrollKind::Modal
                .area("queue_drawer_scroll")
                .auto_shrink([false, false])
                .show_rows(&mut inner, 50.0, queue_len, |ui, row_range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for i in row_range {
                        let Some(t) = state.queue.get(i) else {
                            continue;
                        };
                        let is_cur = i == cur_idx && cur_track_id == Some(t.id.as_str());
                        let (r, resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 50.0),
                            Sense::click(),
                        );
                        let del_r = Rect::from_center_size(
                            Pos2::new(r.right() - 16.0, r.center().y),
                            Vec2::splat(22.0),
                        );
                        let del_resp = ui
                            .interact(del_r, Id::new("qdel").with(i).with(&t.id), Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);

                        if is_cur {
                            ui.painter().rect_filled(
                                r,
                                CornerRadius::same(10),
                                with_alpha(colors.accent, 28),
                            );
                        } else if resp.hovered() || del_resp.hovered() {
                            ui.painter()
                                .rect_filled(r, CornerRadius::same(10), colors.bg_hover);
                        }

                        let cov = Rect::from_min_size(r.min + Vec2::new(6.0, 7.0), Vec2::splat(36.0));
                        draw_track_cover_art(
                            ui,
                            cov,
                            7,
                            t,
                            images,
                            is_cur,
                            is_playing,
                            audio_level,
                            colors,
                        );
                        let clip = Rect::from_min_max(
                            Pos2::new(r.left() + 50.0, r.top()),
                            Pos2::new(r.right() - 32.0, r.bottom()),
                        );
                        let p = ui.painter().with_clip_rect(clip);
                        p.text(
                            Pos2::new(clip.left(), r.top() + 17.0),
                            Align2::LEFT_CENTER,
                            &t.title,
                            FontRole::Card.font_id(),
                            if is_cur {
                                colors.accent
                            } else {
                                colors.text_primary
                            },
                        );
                        p.text(
                            Pos2::new(clip.left(), r.top() + 35.0),
                            Align2::LEFT_CENTER,
                            &t.artist,
                            FontRole::Micro.font_id(),
                            colors.text_muted,
                        );

                        if resp.hovered() || del_resp.hovered() {
                            if del_resp.hovered() {
                                ui.painter().circle_filled(
                                    del_r.center(),
                                    11.0,
                                    with_alpha(colors.danger, 36),
                                );
                            }
                            draw_icon(
                                ui.painter(),
                                del_r.shrink(5.0),
                                Icon::Close,
                                if del_resp.hovered() {
                                    colors.danger
                                } else {
                                    blend(colors.text_muted, colors.text_primary, 0.25)
                                },
                            );
                        }

                        if del_resp.clicked() {
                            action = Some(QueueAction::Remove(i));
                        } else if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            action = Some(QueueAction::Play(i));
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

    match action {
        Some(QueueAction::Clear) => {
            state.queue.clear();
            state.queue_index = 0;
            state.shuffle_bag.clear();
            state.shuffle_history.clear();
            persist_queue_async(state, backend);
        }
        Some(QueueAction::Remove(ri)) => {
            if ri < state.queue.len() {
                state.queue.remove(ri);
                if state.queue.is_empty() {
                    state.queue_index = 0;
                } else if ri < state.queue_index {
                    state.queue_index = state.queue_index.saturating_sub(1);
                } else if state.queue_index >= state.queue.len() {
                    state.queue_index = state.queue.len() - 1;
                }
                state.shuffle_bag.clear();
                persist_queue_async(state, backend);
            }
        }
        Some(QueueAction::Play(i)) => {
            state.play_queue_index(i, false, backend);
        }
        None => {}
    }
}
