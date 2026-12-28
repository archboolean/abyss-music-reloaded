use egui::{Align2, Color32, CornerRadius, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::icon_button;

const BANDS: [(&str, &str); 5] = [
    ("60 Гц", "Саб-бас"),
    ("230 Гц", "Бас"),
    ("910 Гц", "Середина"),
    ("3.6 кГц", "Вокал"),
    ("14 кГц", "Верха"),
];

const EQ_PRESETS: [(&str, [f32; 5]); 6] = [
    ("По умолчанию", [0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Усиление баса", [7.0, 4.5, -1.0, 1.0, 2.5]),
    ("Электроника", [5.5, 2.0, -1.5, 3.0, 5.0]),
    ("Хип-хоп / Фонк", [6.5, 3.5, -2.0, 1.5, 3.0]),
    ("Рок", [4.0, 1.5, -1.0, 3.5, 4.5]),
    ("Чистый вокал", [-2.0, 0.5, 4.0, 4.5, 1.5]),
];

fn white_pill(ui: &mut egui::Ui, label: &str, active: bool, colors: &AbyssColors) -> bool {
    let font = FontId::new(12.0, egui::FontFamily::Name("semibold".into()));
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(galley.size().x + 22.0, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover_t = MotionSpec::animate_bool(ui, resp.id, resp.hovered(), MotionPreset::InteractivePress);
    let bg = if active {
        colors.contrast_btn_bg
    } else {
        blend(colors.bg_elevated, colors.bg_hover, hover_t)
    };
    let fg = if active {
        colors.contrast_btn_fg
    } else {
        blend(colors.text_secondary, colors.text_primary, hover_t)
    };
    ui.painter().rect_filled(r, CornerRadius::same(10), bg);
    if !active {
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(10),
            Stroke::new(1.0_f32, blend(colors.border, colors.border_hover, hover_t)),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font, fg);
    resp.clicked()
}

/// Exact 1:1 Frameless GPU Glass Equalizer Modal matching `step_29_shot_1.png`
pub fn show_equalizer_modal(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let raw = ctx.animate_bool_with_time(
        Id::new("eq_modal_anim"),
        state.active_overlay.is_equalizer(),
        MotionSpec::BASE_SEC,
    );
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let screen = ctx.screen_rect();
    egui::Area::new(Id::new("eq_backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (bg_r, bg_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                bg_r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, (160.0 * anim) as u8),
            );
            if bg_resp.clicked() {
                state.close_all_overlays();
            }
        });

    let pad_x = 22.0;
    let pad_top = 20.0;
    let pad_bottom = 18.0;
    let content_h_id = Id::new("eq_modal_measured_inner_h");
    let measured_inner_h = ctx
        .data(|d| d.get_temp::<f32>(content_h_id))
        .unwrap_or(560.0);

    let card_w = (screen.width() - 32.0).clamp(360.0, 520.0);
    let max_card_h = (screen.height() - 40.0).max(320.0);
    let card_h = (measured_inner_h + pad_top + pad_bottom).min(max_card_h);
    let card_size = Vec2::new(card_w, card_h);
    let card_pos = screen.center() - card_size * 0.5 + Vec2::new(0.0, (1.0 - anim) * 14.0);

    egui::Area::new(Id::new("abyss_eq_modal_card"))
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

            let inner_rect = Rect::from_min_max(
                Pos2::new(card_r.left() + pad_x, card_r.top() + pad_top),
                Pos2::new(card_r.right() - pad_x, card_r.bottom() - pad_bottom),
            );
            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(inner_rect));

            // Header
            let header_top = inner.cursor().top();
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
                        state.eq_gains = [0.0; 5];
                        backend.set_eq_gains([0.0; 5]);
                    }
                });
            });

            inner.add_space(12.0);
            let header_h = inner.cursor().top() - header_top;

            // Scrollable body when window is compact; fits cleanly with zero overflow on standard sizes
            let body_max_h = inner.available_height().max(120.0);
            let mut measured_body_h = 0.0_f32;
            ScrollKind::Modal
                .area("eq_modal_body_scroll")
                .max_height(body_max_h)
                .show(&mut inner, |ui| {
                    let body_top = ui.cursor().top();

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
                                backend.set_eq_gains(preset);
                            }
                        }
                    });

                    ui.add_space(14.0);

                    // Inset Dark Card with 5 Custom Vertical Purple Sliders
                    let mut eq_changed = false;
                    egui::Frame::NONE
                        .fill(colors.bg_base)
                        .stroke(Stroke::new(1.0_f32, colors.border))
                        .corner_radius(RadiusToken::Md.corner())
                        .inner_margin(egui::Margin::symmetric(14, 14))
                        .show(ui, |ui| {
                            ui.columns(5, |cols| {
                                for i in 0..5 {
                                    cols[i].vertical_centered(|ui| {
                                        let val = state.eq_gains[i];
                                        let db_label = if val > 0.05 {
                                            format!("+{:.1} дБ", val)
                                        } else if val < -0.05 {
                                            format!("{:.1} дБ", val)
                                        } else {
                                            "0.0 дБ".to_string()
                                        };
                                        ui.label(FontRole::Micro.text(db_label, colors.accent));
                                        ui.add_space(6.0);

                                        // Custom vertical slider with 0.5 dB snapping and crisp thumb
                                        let (sr, sresp) = ui.allocate_exact_size(
                                            Vec2::new(36.0, 128.0),
                                            Sense::click_and_drag(),
                                        );
                                        let sresp = if sresp.dragged() {
                                            sresp.on_hover_cursor(CursorIcon::Grabbing)
                                        } else {
                                            sresp.on_hover_cursor(CursorIcon::PointingHand)
                                        };

                                        let knob_pad = 7.0;
                                        let travel_top = sr.top() + knob_pad;
                                        let travel_bottom = sr.bottom() - knob_pad;
                                        let travel_h = (travel_bottom - travel_top).max(1.0);

                                        if sresp.double_clicked() {
                                            if state.eq_gains[i].abs() > 1e-4 {
                                                state.eq_gains[i] = 0.0;
                                                eq_changed = true;
                                            }
                                        } else if sresp.dragged() || sresp.clicked() {
                                            if let Some(pos) = sresp.interact_pointer_pos() {
                                                let frac = (1.0 - (pos.y - travel_top) / travel_h)
                                                    .clamp(0.0, 1.0);
                                                let raw_db = -12.0 + frac * 24.0;
                                                let snapped = (raw_db * 2.0).round() * 0.5;
                                                if (snapped - state.eq_gains[i]).abs() > 1e-4 {
                                                    state.eq_gains[i] = snapped;
                                                    eq_changed = true;
                                                }
                                            }
                                        }

                                        let active_t = MotionSpec::animate_bool(
                                            ui,
                                            sresp.id,
                                            sresp.hovered() || sresp.dragged(),
                                            MotionPreset::InteractivePress,
                                        );
                                        let frac = ((state.eq_gains[i] + 12.0) / 24.0).clamp(0.0, 1.0);
                                        let track_r = Rect::from_min_max(
                                            Pos2::new(sr.center().x - 3.0, travel_top),
                                            Pos2::new(sr.center().x + 3.0, travel_bottom),
                                        );
                                        let knob_y = travel_bottom - frac * travel_h;
                                        let fill_r = Rect::from_min_max(
                                            Pos2::new(track_r.left(), knob_y),
                                            track_r.right_bottom(),
                                        );

                                        // Subtle 0 dB center mark
                                        let mid_y = (travel_top + travel_bottom) * 0.5;
                                        ui.painter().line_segment(
                                            [
                                                Pos2::new(sr.center().x - 8.0, mid_y),
                                                Pos2::new(sr.center().x + 8.0, mid_y),
                                            ],
                                            Stroke::new(1.0, with_alpha(colors.text_muted, 70)),
                                        );

                                        ui.painter().rect_filled(
                                            track_r,
                                            CornerRadius::same(3),
                                            with_alpha(Color32::WHITE, 210),
                                        );
                                        ui.painter().rect_filled(
                                            fill_r,
                                            CornerRadius::same(3),
                                            colors.accent,
                                        );
                                        let knob_r = 6.5 + active_t * 1.5;
                                        ui.painter().circle_filled(
                                            Pos2::new(sr.center().x, knob_y),
                                            knob_r,
                                            colors.accent,
                                        );
                                        if active_t > 0.05 {
                                            ui.painter().circle_stroke(
                                                Pos2::new(sr.center().x, knob_y),
                                                knob_r + 1.5,
                                                Stroke::new(
                                                    1.5,
                                                    with_alpha(
                                                        colors.accent,
                                                        (110.0 * active_t) as u8,
                                                    ),
                                                ),
                                            );
                                        }

                                        ui.add_space(6.0);
                                        ui.label(
                                            FontRole::Caption.text(BANDS[i].0, colors.text_primary),
                                        );
                                        ui.label(
                                            FontRole::Micro.text(BANDS[i].1, colors.text_muted),
                                        );
                                    });
                                }
                            });
                        });
                    if eq_changed {
                        backend.set_eq_gains(state.eq_gains);
                    }

                    ui.add_space(12.0);

                    // Bottom Inset DSP & Cache Card
                    egui::Frame::NONE
                        .fill(colors.bg_base)
                        .stroke(Stroke::new(1.0_f32, colors.border))
                        .corner_radius(RadiusToken::Md.corner())
                        .inner_margin(egui::Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            // Crossfade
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
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                                for (lbl, ms) in [
                                    ("Выкл", 0u32),
                                    ("0.5 с", 500),
                                    ("1.2 с", 1200),
                                    ("2.5 с", 2500),
                                ] {
                                    if white_pill(ui, lbl, state.crossfade_ms == ms, colors) {
                                        state.crossfade_ms = ms;
                                        backend.set_crossfade_ms(ms);
                                    }
                                }
                            });

                            ui.add_space(10.0);

                            // Loudness Normalization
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
                                        }
                                    },
                                );
                            });

                            ui.add_space(10.0);

                            // Cache section: label + clear button on top row, limit presets on row below
                            ui.horizontal(|ui| {
                                let (ic_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                draw_icon(ui.painter(), ic_r, Icon::HardDrive, colors.accent);
                                ui.label(FontRole::Caption.text(
                                    format!(
                                        "Кэш: {:.1} / {} МБ",
                                        state.cache_size_mb, state.cache_limit_mb
                                    ),
                                    colors.text_primary,
                                ));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_button(
                                            ui,
                                            Icon::Trash,
                                            26.0,
                                            colors.text_secondary,
                                            with_alpha(colors.danger, 60),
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
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::splat(6.0);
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

                    measured_body_h = (ui.min_rect().bottom() - body_top).max(0.0);
                });

            let total_inner_h = header_h + measured_body_h;
            if total_inner_h > 100.0 && (total_inner_h - measured_inner_h).abs() > 1.0 {
                ctx.data_mut(|d| d.insert_temp(content_h_id, total_inner_h));
                ctx.request_repaint();
            }
        });
}
