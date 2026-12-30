use std::collections::HashSet;

use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab, SettingsTab, ToastKind};
use crate::ui::design_system::{
    BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind,
};
use crate::ui::icons::{
    draw_brand_icon_tinted, draw_icon, draw_track_source_badge, BrandIcon, Icon,
};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_wave_hero_shader, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::{
    action_pill_button, format_ru_tracks_count, non_empty_id, primary_artist,
};
use crate::ui::widgets::{
    accent_button, draw_cover_art, draw_track_cover_art, track_row, track_table_header_ext,
    TrackRowAction,
};

/// Exact 1:1 Home View ported from `src/views/home_view.tsx`
pub fn show_home_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let artist_wave_name = if state.is_wave_active {
        state.active_artist_wave.as_ref().map(|(_, name)| name.clone())
    } else {
        None
    };

    // Collect active wave filter tags (`.wave-tags-row`)
    let mut active_tags: Vec<String> = Vec::new();
    if artist_wave_name.is_none() {
        if let Some(ref m) = state.wave_settings.mood {
            active_tags.push(m.clone());
        }
        if let Some(ref a) = state.wave_settings.activity {
            active_tags.push(a.clone());
        }
        if let Some(ref c) = state.wave_settings.character {
            active_tags.push(c.clone());
        }
        if let Some(ref g) = state.wave_settings.genre {
            active_tags.push(g.clone());
        }
        if let Some(ref l) = state.wave_settings.language {
            if l != "Любой" {
                active_tags.push(l.clone());
            }
        }
    }

    let time = ui.ctx().input(|i| i.time) as f32;

    // ── 1. `.wave-hero` card with responsive layout & dynamic height ─────────
    let hero_w = ui.available_width().max(240.0);
    let is_compact_hero = hero_w < 680.0;
    let is_ultra_narrow = hero_w < 480.0;
    let min_hero_h = if is_ultra_narrow {
        268.0
    } else if is_compact_hero {
        234.0
    } else if active_tags.is_empty() {
        196.0
    } else {
        218.0
    };
    let hero_h_key = Id::new("wave_hero_dyn_h").with((
        (hero_w / 8.0).round() as i32,
        active_tags.len(),
        artist_wave_name.as_deref(),
    ));
    let hero_h_px = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(hero_h_key))
        .unwrap_or(min_hero_h)
        .max(min_hero_h);

    let (hero_r, hero_resp) = ui.allocate_exact_size(Vec2::new(hero_w, hero_h_px), Sense::hover());
    let hero_h = MotionSpec::animate_bool(
        ui,
        Id::new("wave_hero_hover"),
        hero_resp.hovered() || ui.rect_contains_pointer(hero_r),
        MotionPreset::InteractivePress,
    );

    let wave_audio = if state.is_wave_active && state.playback.is_playing {
        state.playback.audio_level
    } else {
        0.0
    };
    paint_wave_hero_shader(
        ui.painter(),
        hero_r,
        shaders,
        time,
        RadiusToken::Lg.px(),
        wave_audio,
        colors.bg_surface,
        colors.accent,
        colors.accent2,
        BorderKind::Glow.color(colors, hero_h),
        colors.is_light,
    );

    // 2 subtle decorative Bezier curves in background (`home_view.tsx:136-152`)
    {
        let hero_clipped = ui.painter().with_clip_rect(hero_r);
        let sx = |nx: f32| hero_r.left() + (nx / 340.0) * hero_r.width();
        let sy = |ny: f32| hero_r.top() + (ny / 240.0) * hero_r.height();
        hero_clipped.add(egui::epaint::CubicBezierShape::from_points_stroke(
            [
                Pos2::new(sx(-20.0), sy(190.0)),
                Pos2::new(sx(80.0), sy(110.0)),
                Pos2::new(sx(170.0), sy(250.0)),
                Pos2::new(sx(360.0), sy(120.0)),
            ],
            false,
            Color32::TRANSPARENT,
            Stroke::new(1.5_f32, with_alpha(colors.accent, 22)),
        ));
        hero_clipped.add(egui::epaint::CubicBezierShape::from_points_stroke(
            [
                Pos2::new(sx(-20.0), sy(140.0)),
                Pos2::new(sx(110.0), sy(60.0)),
                Pos2::new(sx(210.0), sy(210.0)),
                Pos2::new(sx(360.0), sy(70.0)),
            ],
            false,
            Color32::TRANSPARENT,
            Stroke::new(1.5_f32, with_alpha(colors.accent, 22)),
        ));
    }

    let sources: [(&str, &str, Color32); 4] = [
        ("all", "Все", colors.accent),
        ("yandex", "Яндекс Музыка", Color32::from_rgb(0xea, 0xb3, 0x08)),
        ("spotify", "Spotify", Color32::from_rgb(0x1e, 0xd7, 0x60)),
        ("soundcloud", "SoundCloud", Color32::from_rgb(0xff, 0x55, 0x00)),
    ];
    let font_src = FontId::new(14.5, egui::FontFamily::Name("semibold".into()));
    let mut clicked_source: Option<String> = None;
    let mut play_clicked = false;
    let mut cfg_clicked = false;

    let hero_title = if let Some(ref artist_name) = artist_wave_name {
        format!("Волна: {}", artist_name)
    } else {
        "Моя волна".to_string()
    };
    let subtitle: String = if let Some(ref artist_name) = artist_wave_name {
        format!(
            "Бесконечный поток по исполнителю «{}» и похожим артистам",
            artist_name
        )
    } else {
        match state.wave_settings.source.as_str() {
            "spotify" => {
                "Бесконечный поток из каталога Spotify — похожие артисты, мировые релизы и хиты"
            }
            "soundcloud" => {
                "Бесконечный поток SoundCloud — андеграунд, ремиксы и треки, которых нет в ЯМ"
            }
            "yandex" => {
                if state.yandex_authorized {
                    "Бесконечный поток Яндекс Музыки — подбирает треки по одному без повторов"
                } else {
                    "Подключи Яндекс ID, чтобы запустить поток Яндекс Музыки, или выбери Spotify / SoundCloud"
                }
            }
            _ => {
                if state.yandex_authorized {
                    "Умный поток по всем площадкам — Яндекс Музыка + рекомендации из Spotify и SoundCloud"
                } else {
                    "Поток Spotify и SoundCloud доступен сразу — или подключи Яндекс ID для полной волны"
                }
            }
        }
        .to_string()
    };
    let is_wave_playing = state.is_wave_active && state.playback.is_playing;
    let wave_loading = state.wave_loading;
    let shimmer_pulse = ((time * 1.4).sin() * 0.5 + 0.5) * 0.16;
    let title_col = blend(colors.text_primary, colors.accent, shimmer_pulse);

    let paint_source_pill = |ui: &mut Ui,
                             pill_r: Rect,
                             id: &str,
                             label: &str,
                             underline_col: Color32,
                             icon_slot_w: f32,
                             active: bool|
     -> bool {
        let resp = ui.interact(pill_r, Id::new("wave_src").with(id), Sense::click());
        let ht = MotionSpec::animate_bool(
            ui,
            Id::new("wave_src_h").with(id),
            resp.hovered(),
            MotionPreset::InteractivePress,
        );
        let active_t = MotionSpec::animate_bool(
            ui,
            Id::new("wave_src_act").with(id),
            active,
            MotionPreset::FadeUp,
        );
        let opacity = if active { 1.0 } else { 0.60 + 0.35 * ht };
        let alpha_u8 = (255.0 * opacity).round() as u8;
        let brand_tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha_u8);
        let text_col = if active {
            colors.text_primary
        } else {
            with_alpha(
                blend(colors.text_secondary, colors.text_primary, ht),
                alpha_u8,
            )
        };
        let ic_center = Pos2::new(pill_r.left() + icon_slot_w * 0.5, pill_r.center().y - 1.0);
        match id {
            "all" => draw_icon(
                ui.painter(),
                Rect::from_center_size(ic_center, Vec2::splat(20.0)),
                Icon::Globe,
                text_col,
            ),
            "yandex" => draw_brand_icon_tinted(
                ui.painter(),
                Rect::from_center_size(ic_center, Vec2::splat(22.0)),
                BrandIcon::YandexMusic,
                brand_tint,
            ),
            "spotify" => draw_brand_icon_tinted(
                ui.painter(),
                Rect::from_center_size(ic_center, Vec2::splat(21.0)),
                BrandIcon::Spotify,
                brand_tint,
            ),
            "soundcloud" => draw_brand_icon_tinted(
                ui.painter(),
                Rect::from_center_size(ic_center, Vec2::new(28.0, 16.0)),
                BrandIcon::SoundCloud,
                brand_tint,
            ),
            _ => {}
        }
        ui.painter().text(
            Pos2::new(pill_r.left() + icon_slot_w + 10.0, pill_r.center().y - 1.0),
            Align2::LEFT_CENTER,
            label,
            font_src.clone(),
            text_col,
        );
        if active_t > 0.01 {
            let scale_x = 0.3 + 0.7 * active_t;
            let ul_w = pill_r.width() * scale_x;
            let ul_r = Rect::from_min_size(
                Pos2::new(pill_r.left(), pill_r.bottom() - 2.0),
                Vec2::new(ul_w, 2.0),
            );
            ui.painter().rect_filled(
                ul_r,
                CornerRadius::same(2),
                with_alpha(underline_col, (255.0 * active_t) as u8),
            );
        }
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            && !active
    };

    let paint_play_circle = |ui: &mut Ui, play_r: Rect| -> bool {
        let play_center = play_r.center();
        let play_resp = ui.interact(play_r, Id::new("wave_hero_play"), Sense::click());
        let pht = MotionSpec::animate_bool(
            ui,
            Id::new("wave_hero_play_h"),
            play_resp.hovered(),
            MotionPreset::InteractivePress,
        );
        let play_pressed = play_resp.is_pointer_button_down_on();
        let play_scale = if play_pressed { 0.96 } else { 1.0 };
        ui.painter().circle_filled(
            play_center,
            26.0 * play_scale,
            blend(colors.contrast_btn_bg, Color32::WHITE, pht * 0.5),
        );
        draw_icon(
            ui.painter(),
            play_r.shrink(15.0),
            if is_wave_playing {
                Icon::Pause
            } else {
                Icon::Play
            },
            colors.contrast_btn_fg,
        );
        if wave_loading {
            let orbit_r = 28.5;
            ui.painter().circle_stroke(
                play_center,
                orbit_r,
                Stroke::new(1.5_f32, with_alpha(colors.accent, 65)),
            );
            let angle = time * 4.8;
            let dot_pos = Pos2::new(
                play_center.x + angle.cos() * orbit_r,
                play_center.y + angle.sin() * orbit_r,
            );
            let trail_pos = Pos2::new(
                play_center.x + (angle - 0.35).cos() * orbit_r,
                play_center.y + (angle - 0.35).sin() * orbit_r,
            );
            ui.painter()
                .circle_filled(trail_pos, 2.5, with_alpha(colors.accent, 130));
            ui.painter().circle_filled(dot_pos, 4.0, colors.accent);
            ui.ctx().request_repaint();
        }
        play_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
            && !wave_loading
    };

    let paint_cfg_button = |ui: &mut Ui, cfg_r: Rect| -> bool {
        let cfg_resp = ui.interact(cfg_r, Id::new("wave_hero_cfg"), Sense::click());
        let cht = MotionSpec::animate_bool(
            ui,
            Id::new("wave_hero_cfg_h"),
            cfg_resp.hovered(),
            MotionPreset::InteractivePress,
        );
        ui.painter().rect_filled(
            cfg_r,
            RadiusToken::Sm.corner(),
            blend(colors.bg_elevated, Color32::WHITE, cht * 0.05),
        );
        ui.painter().rect_stroke(
            cfg_r,
            RadiusToken::Sm.corner(),
            BorderKind::Glow.stroke(colors, cht),
            egui::StrokeKind::Inside,
        );
        draw_icon(
            ui.painter(),
            Rect::from_center_size(
                Pos2::new(cfg_r.left() + 22.0, cfg_r.center().y),
                Vec2::splat(15.0),
            ),
            Icon::Sliders,
            colors.text_primary,
        );
        ui.painter().text(
            Pos2::new(cfg_r.left() + 38.0, cfg_r.center().y),
            Align2::LEFT_CENTER,
            "Настроить волну",
            FontId::proportional(13.5),
            colors.text_primary,
        );
        cfg_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    };

    let settings_w = 166.0;
    let measured_hero_h: f32;

    if is_ultra_narrow {
        let inner_w = (hero_r.width() - 36.0).max(160.0);
        let inner_max = Rect::from_min_size(hero_r.min + Vec2::new(18.0, 18.0), Vec2::new(inner_w, 2000.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner_max));
        {
            let ui = &mut child;
            ui.set_width(inner_w);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(14.0, 6.0);
                for (id, label, underline_col) in sources {
                    let active = state.wave_settings.source == id;
                    let galley = ui.painter().layout_no_wrap(
                        label.to_string(),
                        font_src.clone(),
                        colors.text_primary,
                    );
                    let icon_slot_w = if id == "soundcloud" { 30.0 } else { 24.0 };
                    let pill_w = icon_slot_w + 10.0 + galley.size().x + 4.0;
                    let (pill_r, _) = ui.allocate_exact_size(Vec2::new(pill_w, 32.0), Sense::hover());
                    if paint_source_pill(ui, pill_r, id, label, underline_col, icon_slot_w, active) {
                        clicked_source = Some(id.to_string());
                    }
                }
            });
            ui.add_space(10.0);
            let div_y = ui.cursor().top();
            ui.painter().line_segment(
                [Pos2::new(inner_max.left(), div_y), Pos2::new(inner_max.right(), div_y)],
                Stroke::new(1.0_f32, colors.border),
            );
            ui.add_space(12.0);
            ui.add(egui::Label::new(FontRole::Hero.text(&hero_title, title_col)).wrap());
            ui.add_space(6.0);
            ui.add(egui::Label::new(FontRole::Body.text(&subtitle, colors.text_secondary)).wrap());
            if !active_tags.is_empty() {
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                    for tag in &active_tags {
                        egui::Frame::NONE
                            .fill(with_alpha(colors.accent, 26))
                            .stroke(Stroke::new(1.0_f32, with_alpha(colors.accent, 85)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.label(FontRole::Caption.text(tag, colors.text_primary));
                            });
                    }
                });
            }
            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 10.0);
                let (play_r, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                if paint_play_circle(ui, play_r) {
                    play_clicked = true;
                }
                let (cfg_box, _) = ui.allocate_exact_size(Vec2::new(settings_w, 52.0), Sense::hover());
                let cfg_r = Rect::from_center_size(cfg_box.center(), Vec2::new(settings_w, 40.0));
                if paint_cfg_button(ui, cfg_r) {
                    cfg_clicked = true;
                }
            });
        }
        measured_hero_h = (child.min_rect().height() + 36.0).max(min_hero_h);
    } else if is_compact_hero {
        let left_col_w = 188.0;
        let div_x = hero_r.left() + left_col_w;
        ui.painter().line_segment(
            [
                Pos2::new(div_x, hero_r.top() + 20.0),
                Pos2::new(div_x, hero_r.bottom() - 20.0),
            ],
            Stroke::new(1.0_f32, colors.border),
        );
        for (i, (id, label, underline_col)) in sources.iter().enumerate() {
            let active = state.wave_settings.source == *id;
            let galley = ui
                .painter()
                .layout_no_wrap(label.to_string(), font_src.clone(), colors.text_primary);
            let icon_slot_w = if *id == "soundcloud" { 30.0 } else { 24.0 };
            let pill_w = icon_slot_w + 10.0 + galley.size().x + 4.0;
            let row_y = hero_r.top() + 22.0 + i as f32 * 36.0;
            let pill_r = Rect::from_min_size(
                Pos2::new(hero_r.left() + 20.0, row_y),
                Vec2::new(pill_w, 32.0),
            );
            if paint_source_pill(ui, pill_r, id, label, *underline_col, icon_slot_w, active) {
                clicked_source = Some(id.to_string());
            }
        }
        let content_x = div_x + 22.0;
        let content_w = (hero_r.right() - content_x - 20.0).max(160.0);
        let content_max = Rect::from_min_size(
            Pos2::new(content_x, hero_r.top() + 22.0),
            Vec2::new(content_w, 2000.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content_max));
        {
            let ui = &mut child;
            ui.set_width(content_w);
            ui.add(egui::Label::new(FontRole::Hero.text(&hero_title, title_col)).wrap());
            ui.add_space(6.0);
            ui.add(egui::Label::new(FontRole::Body.text(&subtitle, colors.text_secondary)).wrap());
            if !active_tags.is_empty() {
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                    for tag in &active_tags {
                        egui::Frame::NONE
                            .fill(with_alpha(colors.accent, 26))
                            .stroke(Stroke::new(1.0_f32, with_alpha(colors.accent, 85)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.label(FontRole::Caption.text(tag, colors.text_primary));
                            });
                    }
                });
            }
            ui.add_space(14.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(12.0, 10.0);
                let (play_r, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                if paint_play_circle(ui, play_r) {
                    play_clicked = true;
                }
                let (cfg_box, _) = ui.allocate_exact_size(Vec2::new(settings_w, 52.0), Sense::hover());
                let cfg_r = Rect::from_center_size(cfg_box.center(), Vec2::new(settings_w, 40.0));
                if paint_cfg_button(ui, cfg_r) {
                    cfg_clicked = true;
                }
            });
        }
        let left_col_h = 22.0 + 4.0 * 36.0 + 22.0;
        measured_hero_h = (child.min_rect().height() + 44.0)
            .max(left_col_h)
            .max(min_hero_h);
    } else {
        // Wide desktop 3-column Wave Hero
        let left_col_w = 202.0;
        let div_x = hero_r.left() + left_col_w;
        ui.painter().line_segment(
            [
                Pos2::new(div_x, hero_r.top() + 24.0),
                Pos2::new(div_x, hero_r.bottom() - 24.0),
            ],
            Stroke::new(1.0_f32, colors.border),
        );

        for (i, (id, label, underline_col)) in sources.iter().enumerate() {
            let active = state.wave_settings.source == *id;
            let galley = ui
                .painter()
                .layout_no_wrap(label.to_string(), font_src.clone(), colors.text_primary);
            let icon_slot_w = if *id == "soundcloud" { 30.0 } else { 24.0 };
            let pill_w = icon_slot_w + 10.0 + galley.size().x + 4.0;
            let row_y = hero_r.top() + 22.0 + i as f32 * 36.0;
            let pill_r = Rect::from_min_size(
                Pos2::new(hero_r.left() + 26.0, row_y),
                Vec2::new(pill_w, 32.0),
            );
            if paint_source_pill(ui, pill_r, id, label, *underline_col, icon_slot_w, active) {
                clicked_source = Some(id.to_string());
            }
        }

        let controls_total_w = 52.0 + 12.0 + settings_w;
        let right_x = hero_r.right() - controls_total_w - 28.0;
        let center_w = (right_x - 20.0 - (div_x + 28.0)).max(160.0);
        let center_max = Rect::from_min_size(
            Pos2::new(div_x + 28.0, hero_r.top() + 30.0),
            Vec2::new(center_w, 2000.0),
        );
        let mut center_ui = ui.new_child(egui::UiBuilder::new().max_rect(center_max));
        {
            let ui = &mut center_ui;
            ui.set_width(center_w);
            ui.add(egui::Label::new(FontRole::Hero.text(&hero_title, title_col)).wrap());
            ui.add_space(6.0);
            ui.add(egui::Label::new(FontRole::Body.text(&subtitle, colors.text_secondary)).wrap());
            if !active_tags.is_empty() {
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                    for tag in &active_tags {
                        egui::Frame::NONE
                            .fill(with_alpha(colors.accent, 26))
                            .stroke(Stroke::new(1.0_f32, with_alpha(colors.accent, 85)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::symmetric(10, 4))
                            .show(ui, |ui| {
                                ui.label(FontRole::Caption.text(tag, colors.text_primary));
                            });
                    }
                });
            }
        }

        let play_r = Rect::from_center_size(
            Pos2::new(right_x + 26.0, hero_r.center().y),
            Vec2::splat(52.0),
        );
        if paint_play_circle(ui, play_r) {
            play_clicked = true;
        }
        let cfg_r = Rect::from_min_size(
            Pos2::new(play_r.right() + 12.0, hero_r.center().y - 20.0),
            Vec2::new(settings_w, 40.0),
        );
        if paint_cfg_button(ui, cfg_r) {
            cfg_clicked = true;
        }

        let left_col_h = 22.0 + 4.0 * 36.0 + 22.0;
        measured_hero_h = (center_ui.min_rect().height() + 56.0)
            .max(left_col_h)
            .max(min_hero_h);
    }

    if (measured_hero_h - hero_h_px).abs() > 1.0 {
        ui.ctx().data_mut(|d| d.insert_temp(hero_h_key, measured_hero_h));
        ui.ctx().request_repaint();
    }
    if measured_hero_h > hero_r.height() {
        ui.add_space(measured_hero_h - hero_r.height());
    }

    if let Some(new_src) = clicked_source {
        if new_src == "yandex" && !state.yandex_authorized {
            state.settings_tab = SettingsTab::Account;
            state.open_overlay(ActiveOverlay::Settings);
            state.push_toast(
                ToastKind::Info,
                "Войдите через Яндекс ID, чтобы запустить волну Яндекс Музыки",
            );
        } else {
            state.wave_settings.source = new_src;
            state.persist_wave_settings(backend);
            backend.cloud_push_prefs_async(state.frontend_sync_prefs());
            if state.is_wave_active {
                state.start_wave(false, backend);
            }
        }
    }
    if play_clicked {
        if state.is_wave_active && state.current_track.is_some() {
            state.toggle_play_pause(backend);
        } else {
            state.start_wave(false, backend);
        }
    }
    if cfg_clicked {
        state.open_overlay(ActiveOverlay::WaveModal);
    }

    // ── 2. Wave Loading Box OR «Сейчас в потоке волны» (`home_view.tsx:215-318`) ──
    if state.wave_loading && state.current_track.is_none() {
        ui.add_space(24.0);
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Md.corner())
            .inner_margin(egui::Margin::symmetric(20, 22))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let msg = if let Some((_, ref artist_name)) = state.active_artist_wave {
                        format!("Запускаем волну по «{}»...", artist_name)
                    } else {
                        match state.wave_settings.source.as_str() {
                            "spotify" => "Запускаем «Мою волну» Spotify...".to_string(),
                            "soundcloud" => "Запускаем «Мою волну» SoundCloud...".to_string(),
                            "yandex" => "Запускаем «Мою волну» Яндекс Музыки...".to_string(),
                            _ => "Запускаем «Мою волну»...".to_string(),
                        }
                    };
                    ui.label(FontRole::Card.text(msg, colors.text_primary));
                });
            });
    } else if state.is_wave_active {
        if let Some(cur) = state.current_track.clone() {
            ui.add_space(24.0);
            ui.label(FontRole::Section.text(
                "Сейчас в потоке волны",
                colors.text_primary,
            ));
            ui.add_space(10.0);

            let next_wave = state.next_wave_track().cloned();
            let cols = if next_wave.is_some() && ui.available_width() > 620.0 {
                2
            } else {
                1
            };
            let gap = 12.0;
            let cw = (ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32;

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);

                // Card 1: ИГРАЕТ СЕЙЧАС + ThumbsDown
                let (r1, _) = ui.allocate_exact_size(Vec2::new(cw, 74.0), Sense::hover());
                ui.painter()
                    .rect_filled(r1, RadiusToken::Md.corner(), colors.bg_surface);
                ui.painter().rect_stroke(
                    r1,
                    RadiusToken::Md.corner(),
                    Stroke::new(1.2_f32, colors.accent),
                    egui::StrokeKind::Inside,
                );
                let cov1 = Rect::from_min_size(r1.min + Vec2::new(10.0, 11.0), Vec2::splat(52.0));
                draw_track_cover_art(
                    ui,
                    cov1,
                    10,
                    &cur,
                    images,
                    state.playback.is_playing,
                    state.playback.is_playing,
                    state.playback.audio_level,
                    colors,
                );
                let clip1 = Rect::from_min_max(
                    Pos2::new(cov1.right() + 12.0, r1.top() + 6.0),
                    Pos2::new(r1.right() - 44.0, r1.bottom() - 6.0),
                );
                let p1 = ui.painter().with_clip_rect(clip1);
                p1.text(
                    Pos2::new(clip1.left(), r1.top() + 16.0),
                    Align2::LEFT_CENTER,
                    "ИГРАЕТ СЕЙЧАС",
                    FontId::proportional(10.5),
                    colors.text_muted,
                );
                p1.text(
                    Pos2::new(clip1.left(), r1.top() + 36.0),
                    Align2::LEFT_CENTER,
                    &cur.title,
                    FontRole::Card.font_id(),
                    colors.text_primary,
                );
                let bw1 = draw_track_source_badge(
                    &p1,
                    Pos2::new(clip1.left() + 7.0, r1.top() + 55.0),
                    13.0,
                    &cur,
                    colors.text_muted,
                );
                let art_x1 = clip1.left() + bw1 + 6.0;
                let art_resp1 = ui.interact(
                    Rect::from_min_max(
                        Pos2::new(art_x1, r1.top() + 46.0),
                        Pos2::new(clip1.right(), r1.bottom() - 4.0),
                    ),
                    Id::new("wave_now_artist"),
                    Sense::click(),
                );
                p1.text(
                    Pos2::new(art_x1, r1.top() + 55.0),
                    Align2::LEFT_CENTER,
                    &cur.artist,
                    FontRole::Caption.font_id(),
                    if art_resp1.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_secondary
                    },
                );
                if art_resp1
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.navigate(
                        NavTab::Artist {
                            name: primary_artist(&cur.artist),
                            id: non_empty_id(cur.artist_id.as_deref()),
                        },
                        backend,
                    );
                }

                let dis_r = Rect::from_center_size(
                    Pos2::new(r1.right() - 24.0, r1.center().y),
                    Vec2::splat(30.0),
                );
                let dis_resp = ui.interact(dis_r, Id::new("wave_now_dislike"), Sense::click());
                draw_icon(
                    ui.painter(),
                    dis_r.shrink(7.5),
                    Icon::ThumbsDown,
                    if dis_resp.hovered() {
                        colors.danger
                    } else {
                        colors.text_muted
                    },
                );
                if dis_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Не нравится — убрать из Моей волны")
                    .clicked()
                {
                    state.dislike_track(cur.clone(), backend);
                }

                // Card 2: ДАЛЕЕ В ВОЛНЕ (clickable to skip to next!)
                if let Some(nxt) = next_wave {
                    let (r2, resp2) = ui.allocate_exact_size(Vec2::new(cw, 74.0), Sense::click());
                    let ht2 = MotionSpec::animate_bool(
                        ui,
                        Id::new("wave_next_card"),
                        resp2.hovered(),
                        MotionPreset::InteractivePress,
                    );
                    ui.painter().rect_filled(
                        r2,
                        RadiusToken::Md.corner(),
                        blend(colors.bg_surface, colors.bg_elevated, ht2),
                    );
                    ui.painter().rect_stroke(
                        r2,
                        RadiusToken::Md.corner(),
                        BorderKind::Glow.stroke(colors, ht2),
                        egui::StrokeKind::Inside,
                    );
                    let cov2 =
                        Rect::from_min_size(r2.min + Vec2::new(10.0, 11.0), Vec2::splat(52.0));
                    draw_track_cover_art(
                        ui,
                        cov2,
                        10,
                        &nxt,
                        images,
                        false,
                        false,
                        0.0,
                        colors,
                    );
                    let clip2 = Rect::from_min_max(
                        Pos2::new(cov2.right() + 12.0, r2.top() + 6.0),
                        Pos2::new(r2.right() - 40.0, r2.bottom() - 6.0),
                    );
                    let p2 = ui.painter().with_clip_rect(clip2);
                    p2.text(
                        Pos2::new(clip2.left(), r2.top() + 16.0),
                        Align2::LEFT_CENTER,
                        "ДАЛЕЕ В ВОЛНЕ",
                        FontId::proportional(10.5),
                        colors.text_muted,
                    );
                    p2.text(
                        Pos2::new(clip2.left(), r2.top() + 36.0),
                        Align2::LEFT_CENTER,
                        &nxt.title,
                        FontRole::Card.font_id(),
                        colors.text_primary,
                    );
                    let bw2 = draw_track_source_badge(
                        &p2,
                        Pos2::new(clip2.left() + 7.0, r2.top() + 55.0),
                        13.0,
                        &nxt,
                        colors.text_muted,
                    );
                    p2.text(
                        Pos2::new(clip2.left() + bw2 + 6.0, r2.top() + 55.0),
                        Align2::LEFT_CENTER,
                        &nxt.artist,
                        FontRole::Caption.font_id(),
                        colors.text_secondary,
                    );
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(
                            Pos2::new(r2.right() - 24.0, r2.center().y),
                            Vec2::splat(16.0),
                        ),
                        Icon::Next,
                        if resp2.hovered() {
                            colors.text_primary
                        } else {
                            colors.text_muted
                        },
                    );
                    if resp2
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Переключить на следующий трек волны")
                        .clicked()
                    {
                        state.play_next(false, backend);
                    }
                }
            });
        }
    }

    // ── 2b. Empty Library Welcome Card (`home_view.tsx:319-339`) ─────────────
    let is_empty_onboarding = !state.wave_loading
        && state.tracks.is_empty()
        && state.favorite_ids.is_empty()
        && state.recent_tracks.is_empty()
        && !state.is_wave_active
        && !state.yandex_authorized;
    if is_empty_onboarding {
        ui.add_space(24.0);
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 26))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                    draw_icon(ui.painter(), ic_r, Icon::Folder, colors.accent);
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new("Медиатека пока пуста")
                            .font(FontId::new(16.5, egui::FontFamily::Name("semibold".into())))
                            .color(colors.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(FontRole::Caption.text(
                        "Запусти «Мою волну» сверху или выбери папку с локальными треками на компьютере.",
                        colors.text_secondary,
                    ));
                    ui.add_space(14.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(12.0, 10.0);
                        if accent_button(ui, "Войти через Яндекс ID", Some(Icon::LogIn), colors)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            state.settings_tab = SettingsTab::Account;
                            state.open_overlay(ActiveOverlay::Settings);
                        }
                        if action_pill_button(
                            ui,
                            "empty_pick_folder",
                            "Выбрать папку с музыкой",
                            Some(Icon::Folder),
                            false,
                            colors,
                        )
                        .clicked()
                        {
                            let backend_bg = backend.clone();
                            std::thread::spawn(move || {
                                if let Some(folder) = rfd::FileDialog::new()
                                    .set_title("Выберите папку с музыкой")
                                    .pick_folder()
                                {
                                    backend_bg
                                        .scan_folder_async(folder.to_string_lossy().to_string());
                                }
                            });
                        }
                    });
                });
            });
    }

    // ── 3. «Недавно слушали» (up to 8 compact horizontal cards, zero clone) ─
    if !state.recent_tracks.is_empty() {
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(19.0), Sense::hover());
            draw_icon(ui.painter(), ic_r, Icon::Clock, colors.accent);
            ui.label(FontRole::Section.text(
                "Недавно слушали",
                colors.text_primary,
            ));
        });
        ui.add_space(10.0);

        let avail_w = ui.available_width();
        let cols = if avail_w > 980.0 {
            4
        } else if avail_w > 700.0 {
            3
        } else {
            2
        };
        let gap = 12.0;
        let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(175.0);

        let cur_id = state.current_track.as_ref().map(|t| t.id.as_str());
        let is_playing = state.playback.is_playing;
        let audio_level = state.playback.audio_level;
        let mut clicked_recent_idx: Option<usize> = None;

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for (idx, track) in state.recent_tracks.iter().take(8).enumerate() {
                let is_cur = cur_id == Some(track.id.as_str());
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(card_w, 66.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("recent_card").with(&track.id),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                let bg = blend(colors.bg_surface, colors.bg_elevated, ht);
                ui.painter().rect_filled(rect, RadiusToken::Md.corner(), bg);
                ui.painter().rect_stroke(
                    rect,
                    RadiusToken::Md.corner(),
                    if is_cur {
                        Stroke::new(1.2_f32, colors.accent)
                    } else {
                        BorderKind::Glow.stroke(colors, ht)
                    },
                    egui::StrokeKind::Inside,
                );

                let cov_r = Rect::from_min_size(rect.min + Vec2::new(7.0, 7.0), Vec2::splat(52.0));
                draw_track_cover_art(
                    ui,
                    cov_r,
                    10,
                    track,
                    images,
                    is_cur && is_playing,
                    is_playing,
                    audio_level,
                    colors,
                );

                let clip = Rect::from_min_max(
                    Pos2::new(cov_r.right() + 12.0, rect.top() + 8.0),
                    Pos2::new(rect.right() - 12.0, rect.bottom() - 8.0),
                );
                let p = ui.painter().with_clip_rect(clip);
                p.text(
                    Pos2::new(clip.left(), rect.top() + 23.0),
                    Align2::LEFT_CENTER,
                    &track.title,
                    FontRole::Card.font_id(),
                    if is_cur {
                        colors.accent
                    } else {
                        colors.text_primary
                    },
                );
                p.text(
                    Pos2::new(clip.left(), rect.top() + 43.0),
                    Align2::LEFT_CENTER,
                    &track.artist,
                    FontRole::Caption.font_id(),
                    colors.text_secondary,
                );

                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    clicked_recent_idx = Some(idx);
                }
            }
        });

        if let Some(idx) = clicked_recent_idx {
            if let Some(track) = state.recent_tracks.get(idx).cloned() {
                let is_cur = state.current_track.as_ref().map(|t| t.id.as_str())
                    == Some(track.id.as_str());
                if is_cur && !state.is_wave_active {
                    state.toggle_play_pause(backend);
                } else {
                    let recent_queue: Vec<TrackItem> =
                        state.recent_tracks.iter().take(8).cloned().collect();
                    state.is_wave_active = false;
                    state.play_track_in_queue(track, Some(recent_queue), false, backend);
                }
            }
        }
    }

    // ── 4. «Плейлисты для тебя» (borrowed daily_mix + curated_playlists, zero clone) ──
    ui.add_space(26.0);
    ui.horizontal(|ui| {
        let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(19.0), Sense::hover());
        draw_icon(ui.painter(), ic_r, Icon::Sparkles, colors.accent);
        ui.label(FontRole::Section.text(
            "Плейлисты для тебя",
            colors.text_primary,
        ));
    });
    ui.add_space(10.0);

    let total_cards = (1 + state.curated_playlists.len()).max(1);
    let avail_w = ui.available_width();
    let cols = if avail_w > 1040.0 {
        total_cards.clamp(4, 5)
    } else if avail_w > 760.0 {
        4
    } else {
        2
    };
    let gap = 12.0;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(150.0, 196.0);
    let card_h = card_w + 52.0;

    enum CuratedCardAction {
        PlayDaily,
        OpenDaily,
        PlayCurated(usize),
        OpenCurated(String),
    }
    let mut curated_action: Option<CuratedCardAction> = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(gap);
        for (slot_idx, pl) in std::iter::once(&state.daily_mix)
            .chain(state.curated_playlists.iter())
            .enumerate()
        {
            let display_title =
                if slot_idx == 0 && (pl.title == "Микс дня" || pl.title.trim().is_empty()) {
                    "Плейлист дня"
                } else {
                    pl.title.as_str()
                };

            let (base_rect, resp) =
                ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
            let card_hovered = resp.hovered() || ui.rect_contains_pointer(base_rect);
            let ht = MotionSpec::animate_bool(
                ui,
                Id::new("curated_card").with(&pl.id),
                card_hovered,
                MotionPreset::InteractivePress,
            );
            let rect = base_rect.translate(Vec2::new(0.0, -3.0 * ht));

            let bg = blend(colors.bg_elevated, colors.bg_surface, 0.25);
            ui.painter()
                .rect_filled(rect, RadiusToken::Md.corner(), bg);
            ui.painter().rect_stroke(
                rect,
                RadiusToken::Md.corner(),
                BorderKind::Glow.stroke(colors, ht),
                egui::StrokeKind::Inside,
            );

            let cov_r =
                Rect::from_min_size(rect.min + Vec2::new(9.0, 9.0), Vec2::splat(card_w - 18.0));
            draw_cover_art(
                ui,
                cov_r,
                10,
                pl.cover_url.as_deref(),
                Some(&pl.cover_key),
                display_title,
                images,
                false,
                false,
                0.0,
                colors,
            );

            // Badge pill top-left
            let badge_txt = if pl.is_daily {
                "ДЛЯ ТЕБЯ"
            } else {
                pl.badge.as_str()
            };
            let badge_font = FontId::new(10.5, egui::FontFamily::Name("semibold".into()));
            let bg_galley =
                ui.painter()
                    .layout_no_wrap(badge_txt.to_string(), badge_font.clone(), Color32::WHITE);
            let badge_r = Rect::from_min_size(
                cov_r.min + Vec2::new(8.0, 8.0),
                Vec2::new(bg_galley.size().x + 16.0, 22.0),
            );
            ui.painter().rect_filled(
                badge_r,
                CornerRadius::same(11),
                Color32::from_rgba_unmultiplied(12, 12, 16, 200),
            );
            ui.painter().rect_stroke(
                badge_r,
                CornerRadius::same(11),
                Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 26)),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                badge_r.center(),
                Align2::CENTER_CENTER,
                badge_txt,
                badge_font,
                Color32::WHITE,
            );

            // Floating accent Play circle bottom-right
            let pb = Rect::from_center_size(
                Pos2::new(cov_r.right() - 23.0, cov_r.bottom() - 23.0),
                Vec2::splat(36.0),
            );
            let pb_resp = ui.interact(pb, Id::new("cur_play").with(&pl.id), Sense::click());
            let pb_h = MotionSpec::animate_bool(
                ui,
                Id::new("cur_play_h").with(&pl.id),
                pb_resp.hovered(),
                MotionPreset::InteractivePress,
            );
            ui.painter()
                .circle_filled(pb.center(), 18.0 * (1.0 + pb_h * 0.08), colors.accent);
            draw_icon(ui.painter(), pb.shrink(10.5), Icon::Play, colors.accent_on);

            let clip = Rect::from_min_max(
                Pos2::new(rect.left() + 10.0, cov_r.bottom() + 7.0),
                Pos2::new(rect.right() - 10.0, rect.bottom() - 6.0),
            );
            let p = ui.painter().with_clip_rect(clip);
            p.text(
                Pos2::new(clip.left(), clip.top() + 10.0),
                Align2::LEFT_CENTER,
                display_title,
                FontRole::Card.font_id(),
                colors.text_primary,
            );
            p.text(
                Pos2::new(clip.left(), clip.top() + 28.0),
                Align2::LEFT_CENTER,
                &pl.subtitle,
                FontRole::Caption.font_id(),
                colors.text_muted,
            );

            if pb_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                curated_action = Some(if slot_idx == 0 {
                    CuratedCardAction::PlayDaily
                } else {
                    CuratedCardAction::PlayCurated(slot_idx - 1)
                });
            } else if resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                curated_action = Some(if slot_idx == 0 {
                    CuratedCardAction::OpenDaily
                } else {
                    CuratedCardAction::OpenCurated(pl.id.clone())
                });
            }
        }
    });

    if let Some(act) = curated_action {
        match act {
            CuratedCardAction::PlayDaily => {
                if let Some(first) = state.daily_mix.tracks.first().cloned() {
                    let queue = state.daily_mix.tracks.clone();
                    state.is_wave_active = false;
                    state.play_track_in_queue(first, Some(queue), false, backend);
                }
            }
            CuratedCardAction::OpenDaily => {
                let id = state.daily_mix.id.clone();
                state.navigate(NavTab::Curated(id), backend);
            }
            CuratedCardAction::PlayCurated(idx) => {
                if let Some(pl) = state.curated_playlists.get(idx) {
                    if let Some(first) = pl.tracks.first().cloned() {
                        let queue = pl.tracks.clone();
                        state.is_wave_active = false;
                        state.play_track_in_queue(first, Some(queue), false, backend);
                    }
                }
            }
            CuratedCardAction::OpenCurated(id) => {
                state.navigate(NavTab::Curated(id), backend);
            }
        }
    }

    // ── 5. «Исполнители» & «Альбомы» (cached in AppState, zero per-frame BTreeMap!) ──
    let mut nav_artist: Option<(String, Option<String>)> = None;
    let mut nav_album: Option<(String, String)> = None;
    {
        let (home_artists, home_albums) = state.cached_home_artists_albums();

        if !home_artists.is_empty() {
            ui.add_space(26.0);
            ui.label(FontRole::Section.text("Исполнители", colors.text_primary));
            ui.add_space(10.0);
            ScrollKind::Horizontal
                .area("home_artists_row")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for (name, aid, cov, count) in home_artists.iter().take(12) {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::new(138.0, 178.0), Sense::click());
                            let ht = MotionSpec::animate_bool(
                                ui,
                                Id::new("h_art").with(name),
                                resp.hovered(),
                                MotionPreset::InteractivePress,
                            );
                            ui.painter().rect_filled(
                                r,
                                RadiusToken::Md.corner(),
                                blend(colors.bg_surface, colors.bg_elevated, ht),
                            );
                            ui.painter().rect_stroke(
                                r,
                                RadiusToken::Md.corner(),
                                BorderKind::Glow.stroke(colors, ht),
                                egui::StrokeKind::Inside,
                            );
                            let cov_r = Rect::from_min_size(
                                r.min + Vec2::new(17.0, 14.0),
                                Vec2::splat(104.0),
                            );
                            draw_cover_art(
                                ui,
                                cov_r,
                                52,
                                cov.as_deref(),
                                None,
                                name,
                                images,
                                false,
                                false,
                                0.0,
                                colors,
                            );
                            let clip = Rect::from_min_max(
                                Pos2::new(r.left() + 10.0, cov_r.bottom() + 8.0),
                                Pos2::new(r.right() - 10.0, r.bottom() - 8.0),
                            );
                            let p = ui.painter().with_clip_rect(clip);
                            p.text(
                                Pos2::new(clip.center().x, clip.top() + 10.0),
                                Align2::CENTER_CENTER,
                                name,
                                FontRole::Card.font_id(),
                                colors.text_primary,
                            );
                            p.text(
                                Pos2::new(clip.center().x, clip.top() + 29.0),
                                Align2::CENTER_CENTER,
                                format_ru_tracks_count(*count),
                                FontRole::Micro.font_id(),
                                colors.text_muted,
                            );
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                nav_artist =
                                    Some((name.clone(), non_empty_id(aid.as_deref())));
                            }
                        }
                    });
                });
        }

        if !home_albums.is_empty() {
            ui.add_space(26.0);
            ui.label(FontRole::Section.text("Альбомы", colors.text_primary));
            ui.add_space(10.0);
            ScrollKind::Horizontal
                .area("home_albums_row")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for (alb_name, art_name, cov, _count) in home_albums.iter().take(12) {
                            let (r, resp) =
                                ui.allocate_exact_size(Vec2::new(146.0, 190.0), Sense::click());
                            let ht = MotionSpec::animate_bool(
                                ui,
                                Id::new("h_alb").with(alb_name),
                                resp.hovered(),
                                MotionPreset::InteractivePress,
                            );
                            ui.painter().rect_filled(
                                r,
                                RadiusToken::Md.corner(),
                                blend(colors.bg_surface, colors.bg_elevated, ht),
                            );
                            ui.painter().rect_stroke(
                                r,
                                RadiusToken::Md.corner(),
                                BorderKind::Glow.stroke(colors, ht),
                                egui::StrokeKind::Inside,
                            );
                            let cov_r = Rect::from_min_size(
                                r.min + Vec2::new(12.0, 12.0),
                                Vec2::splat(122.0),
                            );
                            draw_cover_art(
                                ui,
                                cov_r,
                                10,
                                cov.as_deref(),
                                None,
                                alb_name,
                                images,
                                false,
                                false,
                                0.0,
                                colors,
                            );
                            let clip = Rect::from_min_max(
                                Pos2::new(r.left() + 12.0, cov_r.bottom() + 8.0),
                                Pos2::new(r.right() - 12.0, r.bottom() - 8.0),
                            );
                            let p = ui.painter().with_clip_rect(clip);
                            p.text(
                                Pos2::new(clip.left(), clip.top() + 10.0),
                                Align2::LEFT_CENTER,
                                alb_name,
                                FontRole::Card.font_id(),
                                colors.text_primary,
                            );
                            p.text(
                                Pos2::new(clip.left(), clip.top() + 29.0),
                                Align2::LEFT_CENTER,
                                art_name,
                                FontRole::Micro.font_id(),
                                colors.text_muted,
                            );
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                nav_album = Some((alb_name.clone(), art_name.clone()));
                            }
                        }
                    });
                });
        }
    }

    if let Some((name, id)) = nav_artist {
        state.navigate(NavTab::Artist { name, id }, backend);
        return;
    }
    if let Some((alb_name, art_name)) = nav_album {
        state.navigate(
            NavTab::Album {
                name: alb_name,
                artist: Some(art_name),
                id: None,
            },
            backend,
        );
        return;
    }

    // ── 6. «Локальная коллекция (N)» (virtual-scrolled full list, zero clone) ──
    if !state.tracks.is_empty() {
        ui.add_space(28.0);
        ui.label(FontRole::Section.text(
            format!("Локальная коллекция ({})", state.tracks.len()),
            colors.text_primary,
        ));
        ui.add_space(10.0);
        let cur_id = state.current_track.as_ref().map(|t| t.id.as_str());
        let action = render_track_list_actions(
            ui,
            &state.tracks,
            None,
            false,
            cur_id,
            state.playback.is_playing,
            state.playback.audio_level,
            &state.favorite_ids,
            images,
            colors,
        );
        if let Some((idx, act)) = action {
            if let Some(track) = state.tracks.get(idx).cloned() {
                handle_track_row_action(act, track, |s| s.tracks.clone(), None, state, backend);
            }
        }
    }
}

/// Low-level viewport-culled Track Table renderer returning a deferred `(index, TrackRowAction)`
/// so callers borrowing slices from `state` incur ZERO per-frame cloning.
pub fn render_track_list_actions(
    ui: &mut Ui,
    full_tracks: &[TrackItem],
    max_display: Option<usize>,
    can_remove: bool,
    cur_id: Option<&str>,
    is_playing: bool,
    audio_level: f32,
    favorite_ids: &HashSet<String>,
    images: &mut ImageCache,
    colors: &AbyssColors,
) -> Option<(usize, TrackRowAction)> {
    let display_count = max_display
        .map(|m| m.min(full_tracks.len()))
        .unwrap_or(full_tracks.len());
    if display_count == 0 {
        return None;
    }
    track_table_header_ext(ui, can_remove, colors);

    let item_gap = ui.spacing().item_spacing.y;
    let row_h = 54.0;
    let row_stride = row_h + item_gap;
    let list_top = ui.cursor().top();
    let clip = ui.clip_rect();
    let rel_top = (clip.min.y - list_top).max(0.0);
    let rel_bot = (clip.max.y - list_top).max(0.0);
    let raw_start = (rel_top / row_stride).floor() as usize;
    let raw_end = (rel_bot / row_stride).ceil() as usize;
    let vis_start = raw_start.saturating_sub(2).min(display_count);
    let vis_end = (raw_end + 2).min(display_count);

    if vis_start >= vis_end {
        let total_h = (display_count as f32 * row_stride - item_gap).max(0.0);
        if total_h > 0.0 {
            ui.allocate_space(Vec2::new(1.0, total_h));
        }
        return None;
    }

    if vis_start > 0 {
        let top_h = (vis_start as f32 * row_stride - item_gap).max(0.0);
        if top_h > 0.0 {
            ui.allocate_space(Vec2::new(1.0, top_h));
        }
    }

    let mut triggered: Option<(usize, TrackRowAction)> = None;
    for idx in vis_start..vis_end {
        let track = &full_tracks[idx];
        let is_current = cur_id == Some(track.id.as_str());
        let is_fav = favorite_ids.contains(&track.id);
        let act = track_row(
            ui,
            idx,
            track,
            is_current,
            is_playing,
            is_fav,
            audio_level,
            can_remove,
            images,
            colors,
        );
        if act != TrackRowAction::None && triggered.is_none() {
            triggered = Some((idx, act));
        }
    }

    let remaining = display_count.saturating_sub(vis_end);
    if remaining > 0 {
        let bot_h = (remaining as f32 * row_stride - item_gap).max(0.0);
        if bot_h > 0.0 {
            ui.allocate_space(Vec2::new(1.0, bot_h));
        }
    }

    triggered
}

/// Apply a single deferred `TrackRowAction` against `AppState` & `Backend`.
pub fn handle_track_row_action(
    act: TrackRowAction,
    track: TrackItem,
    queue_builder: impl FnOnce(&AppState) -> Vec<TrackItem>,
    playlist_id: Option<&str>,
    state: &mut AppState,
    backend: &Backend,
) {
    let is_current = state
        .current_track
        .as_ref()
        .map(|c| c.id.as_str())
        == Some(track.id.as_str());
    match act {
        TrackRowAction::Play => {
            if is_current && !state.is_wave_active {
                state.toggle_play_pause(backend);
            } else {
                state.is_wave_active = false;
                let queue = queue_builder(state);
                state.play_track_in_queue(track, Some(queue), false, backend);
            }
        }
        TrackRowAction::ToggleFavorite => {
            state.toggle_favorite(&track, backend);
        }
        TrackRowAction::OpenArtist => {
            state.navigate(
                NavTab::Artist {
                    name: primary_artist(&track.artist),
                    id: non_empty_id(track.artist_id.as_deref()),
                },
                backend,
            );
        }
        TrackRowAction::OpenAlbum => {
            state.navigate(
                NavTab::Album {
                    name: track.album.clone(),
                    artist: Some(primary_artist(&track.artist)),
                    id: None,
                },
                backend,
            );
        }
        TrackRowAction::AddToPlaylist => {
            state.open_overlay(ActiveOverlay::PlaylistPicker(track));
        }
        TrackRowAction::Remove => {
            if let Some(pid) = playlist_id {
                if backend.remove_track_from_playlist(pid, &track.id).is_ok() {
                    if let Some(cached) = state.playlist_tracks_cache.get_mut(pid) {
                        cached.retain(|t| t.id != track.id);
                    }
                    if let Some(pl) = state.playlists.iter_mut().find(|p| p.id == pid) {
                        pl.track_ids.retain(|id| id != &track.id);
                    }
                }
            }
        }
        TrackRowAction::None => {}
    }
}

/// Shared 5-column Track Table renderer with viewport culling and optional visual row limit
/// (clicking ANY visible row queues the ENTIRE `full_tracks` slice!).
pub fn render_track_list_limited(
    ui: &mut Ui,
    full_tracks: &[TrackItem],
    max_display: Option<usize>,
    can_remove: bool,
    playlist_id: Option<&str>,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    let cur_id = state.current_track.as_ref().map(|t| t.id.as_str());
    let action = render_track_list_actions(
        ui,
        full_tracks,
        max_display,
        can_remove,
        cur_id,
        state.playback.is_playing,
        state.playback.audio_level,
        &state.favorite_ids,
        images,
        colors,
    );
    if let Some((idx, act)) = action {
        if let Some(track) = full_tracks.get(idx).cloned() {
            handle_track_row_action(
                act,
                track,
                |_| full_tracks.to_vec(),
                playlist_id,
                state,
                backend,
            );
        }
    }
}

/// Shared 5-column Track Table renderer used across all views (full list with viewport culling).
pub fn render_track_list(
    ui: &mut Ui,
    full_tracks: &[TrackItem],
    can_remove: bool,
    playlist_id: Option<&str>,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    render_track_list_limited(
        ui,
        full_tracks,
        None,
        can_remove,
        playlist_id,
        state,
        backend,
        images,
        colors,
    );
}
