use egui::{Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::design_system::{font_semibold, BorderKind, FontRole, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::widgets::icon_button;

const BANDS: [(&str, &str); 10] = [
    ("32 Гц", "Суб"),
    ("64 Гц", "Бас"),
    ("125 Гц", "Низ"),
    ("250 Гц", "Тепло"),
    ("500 Гц", "Н.Ср"),
    ("1 кГц", "Ср"),
    ("2 кГц", "В.Ср"),
    ("4 кГц", "Вокал"),
    ("8 кГц", "Ярк"),
    ("16 кГц", "Воздух"),
];

const EQ_PRESETS: [(&str, [f32; 10]); 6] = [
    ("По умолчанию", [0.0; 10]),
    ("Усиление баса", [7.5, 6.5, 4.5, 2.5, 0.0, -1.0, 0.0, 1.5, 2.0, 2.5]),
    ("Электроника", [6.0, 5.0, 2.5, 0.0, -1.5, 0.5, 2.0, 3.5, 4.5, 5.0]),
    ("Хип-хоп / Фонк", [7.0, 6.0, 3.5, 1.0, -2.0, -1.0, 1.0, 2.0, 3.0, 3.5]),
    ("Рок", [4.5, 3.5, 1.5, -0.5, -1.5, 0.5, 2.5, 4.0, 4.5, 4.0]),
    ("Чистый вокал", [-2.5, -1.5, 0.0, 1.5, 3.5, 4.5, 4.5, 3.0, 1.5, 0.5]),
];

fn white_pill(ui: &mut egui::Ui, label: &str, active: bool, colors: &AbyssColors) -> bool {
    let font = FontId::new(12.0, font_semibold());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::WHITE);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(galley.size().x + 22.0, 28.0), Sense::click());
    let bg = if active {
        colors.contrast_btn_bg
    } else if resp.hovered() {
        colors.bg_hover
    } else {
        colors.bg_elevated
    };
    let fg = if active {
        colors.contrast_btn_fg
    } else {
        colors.text_secondary
    };
    ui.painter().rect_filled(r, CornerRadius::same(10), bg);
    if !active {
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(10),
            Stroke::new(1.0_f32, colors.border),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter()
        .galley_with_override_text_color(r.center() - galley.size() * 0.5, galley, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Exact 1:1 Frameless GPU Glass 10-Band Equalizer Modal
pub fn show_equalizer_modal(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let is_open = state.active_overlay.is_equalizer();
    let was_open_id = Id::new("eq_modal_was_open");
    let was_open = ctx
        .data_mut(|d| d.get_temp::<bool>(was_open_id))
        .unwrap_or(false);
    if is_open != was_open {
        ctx.data_mut(|d| d.insert_temp(was_open_id, is_open));
        if is_open {
            backend.refresh_cache_size_async();
        }
    }

    let raw = ctx.animate_bool_with_time(Id::new("eq_modal_anim"), is_open, MotionSpec::BASE_SEC);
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
        680.0_f32.min(screen.width() - 32.0),
        590.0_f32.min((screen.height() - 56.0).max(260.0)),
    );
    let card_pos = Pos2::new(
        screen.center().x - card_size.x * 0.5,
        top_y + ((backdrop_size.y - card_size.y) * 0.5).max(8.0) + (1.0 - anim) * 14.0,
    );
    let card_r = Rect::from_min_size(card_pos, card_size);

    egui::Area::new(Id::new("abyss_eq_overlay"))
        .order(egui::Order::Foreground)
        .constrain(false)
        .fade_in(false)
        .fixed_pos(Pos2::new(screen.left(), top_y))
        .default_size(backdrop_size)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(backdrop_size, Sense::click());
            let dim_a = if colors.is_light { 92.0 } else { 155.0 };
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

            let mut inner = card_ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(22.0)));

            // Header
            inner.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                draw_icon(ui.painter(), ic_r, Icon::Sliders, colors.accent);
                ui.label(FontRole::Title.text("Эквалайзер", colors.text_primary));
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
                    if icon_button(
                        ui,
                        Icon::RotateCcw,
                        28.0,
                        colors.text_secondary,
                        colors.bg_hover,
                        "Сбросить эквалайзер",
                    )
                    .clicked()
                    {
                        state.eq_gains = [0.0; 10];
                        backend.set_eq_gains_live([0.0; 10]);
                        backend.persist_eq_gains_async([0.0; 10], state.frontend_sync_prefs());
                    }
                });
            });

            inner.add_space(12.0);

            egui::ScrollArea::vertical()
                .id_salt("eq_modal_scroll")
                .max_height((card_size.y - 84.0).max(200.0))
                .auto_shrink([false, false])
                .show(&mut inner, |ui| {
                    // Preset Pills (white active!)
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                        for (name, preset) in EQ_PRESETS {
                            let is_match = state
                                .eq_gains
                                .iter()
                                .zip(preset.iter())
                                .all(|(a, b)| (a - b).abs() < 0.15);
                            if white_pill(ui, name, is_match, colors) {
                                state.eq_gains = preset;
                                backend.set_eq_gains_live(preset);
                                backend.persist_eq_gains_async(preset, state.frontend_sync_prefs());
                            }
                        }
                    });

                    ui.add_space(14.0);

                    // Inset Dark Card with 10 Custom Vertical Accent Sliders
                    let mut eq_live_changed = false;
                    let mut eq_persist = false;
                    egui::Frame::NONE
                        .fill(colors.bg_base)
                        .stroke(Stroke::new(1.0_f32, colors.border))
                        .corner_radius(RadiusToken::Md.corner())
                        .inner_margin(egui::Margin::symmetric(10, 14))
                        .show(ui, |ui| {
                            ui.columns(10, |cols| {
                                for i in 0..10 {
                                    cols[i].vertical_centered(|ui| {
                                        let db_val = state.eq_gains[i];
                                        let db_text = if db_val.abs() < 0.05 {
                                            "0.0".to_string()
                                        } else {
                                            format!("{:+.1}", db_val)
                                        };
                                        ui.label(
                                            egui::RichText::new(db_text)
                                                .font(FontId::new(10.5, egui::FontFamily::Monospace))
                                                .color(colors.accent),
                                        );
                                        ui.add_space(6.0);

                                        let (sr, sresp) = ui.allocate_exact_size(
                                            Vec2::new(26.0, 128.0),
                                            Sense::click_and_drag(),
                                        );
                                        if sresp.double_clicked() {
                                            if state.eq_gains[i].abs() > 0.001 {
                                                state.eq_gains[i] = 0.0;
                                                eq_live_changed = true;
                                            }
                                            eq_persist = true;
                                        } else if sresp.dragged() || sresp.clicked() {
                                            if let Some(pos) = sresp.interact_pointer_pos() {
                                                let frac = (1.0 - (pos.y - sr.top()) / sr.height())
                                                    .clamp(0.0, 1.0);
                                                let snapped = (((-12.0 + frac * 24.0) * 2.0)
                                                    .round()
                                                    * 0.5)
                                                    .clamp(-12.0, 12.0);
                                                if (snapped - state.eq_gains[i]).abs() > 0.001 {
                                                    state.eq_gains[i] = snapped;
                                                    eq_live_changed = true;
                                                }
                                            }
                                            if sresp.clicked() && !sresp.dragged() {
                                                eq_persist = true;
                                            }
                                        }
                                        if sresp.drag_stopped() {
                                            eq_persist = true;
                                        }
                                        if sresp.dragged() {
                                            ui.ctx().request_repaint();
                                        }
                                        let hovered_or_dragged = sresp.hovered() || sresp.dragged();
                                        let _ = sresp
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text("Двойной клик — сброс в 0 дБ");

                                        // Subtle 0 dB center tick mark
                                        let zero_y = sr.center().y;
                                        ui.painter().line_segment(
                                            [
                                                Pos2::new(sr.center().x - 10.0, zero_y),
                                                Pos2::new(sr.center().x + 10.0, zero_y),
                                            ],
                                            Stroke::new(1.0_f32, with_alpha(colors.text_muted, 95)),
                                        );

                                        let frac =
                                            ((state.eq_gains[i] + 12.0) / 24.0).clamp(0.0, 1.0);
                                        let track_r = Rect::from_center_size(
                                            sr.center(),
                                            Vec2::new(5.5, sr.height()),
                                        );
                                        let knob_y = sr.bottom() - frac * sr.height();
                                        let fill_r = Rect::from_min_max(
                                            Pos2::new(track_r.left(), knob_y),
                                            track_r.right_bottom(),
                                        );
                                        ui.painter().rect_filled(
                                            track_r,
                                            CornerRadius::same(3),
                                            with_alpha(Color32::WHITE, 45),
                                        );
                                        ui.painter().rect_filled(
                                            fill_r,
                                            CornerRadius::same(3),
                                            colors.accent,
                                        );
                                        ui.painter().circle_filled(
                                            Pos2::new(sr.center().x, knob_y),
                                            if hovered_or_dragged { 7.5 } else { 6.5 },
                                            colors.accent,
                                        );

                                        ui.add_space(8.0);
                                        ui.label(
                                            egui::RichText::new(BANDS[i].0)
                                                .font(FontId::new(11.0, font_semibold()))
                                                .color(colors.text_primary),
                                        );
                                        ui.label(
                                            egui::RichText::new(BANDS[i].1)
                                                .size(10.0)
                                                .color(colors.text_muted),
                                        );
                                    });
                                }
                            });
                        });
                    if eq_live_changed {
                        backend.set_eq_gains_live(state.eq_gains);
                    }
                    if eq_persist {
                        backend.persist_eq_gains_async(state.eq_gains, state.frontend_sync_prefs());
                    }

                    ui.add_space(12.0);

                    // Bottom Inset DSP & Cache Card
                    egui::Frame::NONE
                        .fill(colors.bg_base)
                        .stroke(Stroke::new(1.0_f32, colors.border))
                        .corner_radius(RadiusToken::Md.corner())
                        .inner_margin(egui::Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ic_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                draw_icon(ui.painter(), ic_r, Icon::Wave, colors.accent);
                                ui.label(FontRole::Caption.text(
                                    "Плавный переход (Crossfade)",
                                    colors.text_primary,
                                ));
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                for (lbl, ms) in [
                                    ("Выкл", 0u32),
                                    ("0.5 с", 500),
                                    ("1.2 с", 1200),
                                    ("2.5 с", 2500),
                                ] {
                                    if white_pill(ui, lbl, state.crossfade_ms == ms, colors) {
                                        state.crossfade_ms = ms;
                                        backend.set_crossfade_ms(ms);
                                        backend.cloud_push_prefs_async(state.frontend_sync_prefs());
                                    }
                                }
                            });

                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                let (ic_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                draw_icon(ui.painter(), ic_r, Icon::Volume, colors.accent);
                                ui.label(FontRole::Caption.text(
                                    "Выравнивание громкости",
                                    colors.text_primary,
                                ));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let lbl = if state.loudness_norm {
                                            "Включено"
                                        } else {
                                            "Выключено"
                                        };
                                        if white_pill(ui, lbl, state.loudness_norm, colors) {
                                            state.loudness_norm = !state.loudness_norm;
                                            backend.set_loudness_norm(state.loudness_norm);
                                            backend
                                                .cloud_push_prefs_async(state.frontend_sync_prefs());
                                        }
                                    },
                                );
                            });

                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                let (ic_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                draw_icon(ui.painter(), ic_r, Icon::HardDrive, colors.accent);
                                ui.label(FontRole::Micro.text(
                                    format!(
                                        "Кэш: {:.1} / {} МБ",
                                        state.cache_size_mb, state.cache_limit_mb
                                    ),
                                    colors.text_primary,
                                ));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.add_space(2.0);
                                        if icon_button(
                                            ui,
                                            Icon::Trash,
                                            28.0,
                                            colors.text_secondary,
                                            with_alpha(colors.danger, 65),
                                            "Очистить кэш",
                                        )
                                        .clicked()
                                        {
                                            backend.clear_audio_cache_async();
                                        }
                                    },
                                );
                            });
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                for (lbl, mb) in [
                                    ("256 МБ", 256u64),
                                    ("512 МБ", 512),
                                    ("1 ГБ", 1024),
                                    ("2 ГБ", 2048),
                                ] {
                                    if white_pill(ui, lbl, state.cache_limit_mb == mb, colors) {
                                        state.cache_limit_mb = mb;
                                        backend.set_cache_limit_mb(mb);
                                    }
                                }
                            });
                        });
                    ui.add_space(4.0);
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
