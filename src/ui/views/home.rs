use std::collections::HashMap;

use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::{
    draw_brand_icon_tinted, draw_icon, draw_track_source_badge, BrandIcon, Icon,
};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_wave_hero_shader, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::widgets::{
    draw_cover_art, track_row, track_table_header, TrackRowAction,
};

fn format_ru_tracks_count(n: usize) -> String {
    let m10 = n % 10;
    let m100 = n % 100;
    let word = if (11..=14).contains(&m100) {
        "треков"
    } else if m10 == 1 {
        "трек"
    } else if (2..=4).contains(&m10) {
        "трека"
    } else {
        "треков"
    };
    format!("{} {}", n, word)
}

/// Exact 1:1 Home View ported line-for-line from `src/views/home_view.tsx` + `src/styles/global.css`
pub fn show_home_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    // Collect active wave filter tags (`.wave-tags-row`)
    let mut active_tags: Vec<String> = Vec::new();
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

    // ── 1. `.wave-hero` (flat `var(--bg-surface)`, 1px border, top specular) ─
    let hero_w = ui.available_width();
    let hero_h_px = if active_tags.is_empty() { 184.0 } else { 208.0 };
    let (hero_r, hero_resp) = ui.allocate_exact_size(Vec2::new(hero_w, hero_h_px), Sense::hover());
    let hero_h = MotionSpec::animate_bool(
        ui,
        Id::new("wave_hero_hover"),
        hero_resp.hovered(),
        MotionPreset::InteractivePress,
    );

    paint_wave_hero_shader(
        ui.painter(),
        hero_r,
        shaders,
        0.0,
        RadiusToken::Lg.px(),
        0.0,
        colors.bg_surface,
        colors.accent,
        colors.accent2,
        BorderKind::Glow.color(colors, hero_h),
        colors.is_light,
    );

    // `.source-filter-bar.is-wave` (`padding-right: 26px; border-right: 1px solid var(--border-subtle)`)
    let left_col_w = 202.0;
    let div_x = hero_r.left() + left_col_w;
    ui.painter().line_segment(
        [Pos2::new(div_x, hero_r.top() + 24.0), Pos2::new(div_x, hero_r.bottom() - 24.0)],
        Stroke::new(1.0_f32, colors.border),
    );

    let sources: [(&str, &str, Color32); 4] = [
        ("all", "Все", colors.accent),
        ("yandex", "Яндекс Музыка", Color32::from_rgb(0xea, 0xb3, 0x08)),
        ("spotify", "Spotify", Color32::from_rgb(0x1e, 0xd7, 0x60)),
        ("soundcloud", "SoundCloud", Color32::from_rgb(0xff, 0x55, 0x00)),
    ];

    let font_src = FontId::new(14.5, egui::FontFamily::Name("semibold".into()));
    let mut clicked_source: Option<String> = None;

    for (i, (id, label, underline_col)) in sources.iter().enumerate() {
        let active = state.wave_settings.source == *id;
        let galley = ui
            .painter()
            .layout_no_wrap(label.to_string(), font_src.clone(), colors.text_primary);
        let icon_slot_w = if *id == "soundcloud" { 30.0 } else { 24.0 };
        let pill_w = icon_slot_w + 10.0 + galley.size().x + 4.0;
        let row_y = hero_r.top() + 22.0 + i as f32 * 36.0;
        let pill_r = Rect::from_min_size(Pos2::new(hero_r.left() + 26.0, row_y), Vec2::new(pill_w, 32.0));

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

        // Exact CSS `.source-filter-pill`: `opacity: 0.6` -> `0.95` hover -> `1.0` active!
        let opacity = if active {
            1.0
        } else {
            0.60 + 0.35 * ht
        };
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
        match *id {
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
            *label,
            font_src.clone(),
            text_col,
        );

        // Exact `.source-filter-pill::after`: full button width `left: 0; right: 0`, `scaleX(0.3 -> 1.0)` from left, exact platform color!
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
                with_alpha(*underline_col, (255.0 * active_t) as u8),
            );
        }

        if resp.clicked() && !active {
            clicked_source = Some(id.to_string());
        }
    }

    if let Some(new_src) = clicked_source {
        state.wave_settings.source = new_src;
        state.save_wave_settings(backend);
        // Exact match to App.tsx:3906 — if wave is active, restart immediately with new source!
        if state.is_wave_active {
            state.start_wave(false, backend);
        }
    }

    // `.wave-controls` on right: `52x52` `.wave-play-btn` + `40px` `.wave-settings-btn` (`radius: 10px`)
    let settings_w = 166.0;
    let controls_total_w = 52.0 + 12.0 + settings_w;
    let right_x = (hero_r.right() - controls_total_w - 28.0).max(div_x + 220.0);

    // `.wave-hero-content` in center
    let center_rect = Rect::from_min_max(
        Pos2::new(div_x + 28.0, hero_r.top() + 34.0),
        Pos2::new((right_x - 20.0).max(div_x + 180.0), hero_r.bottom() - 20.0),
    );
    let mut center_ui = ui.new_child(egui::UiBuilder::new().max_rect(center_rect));
    center_ui.label(FontRole::Hero.text("Моя волна", colors.text_primary));
    center_ui.add_space(6.0);
    let subtitle = match state.wave_settings.source.as_str() {
        "spotify" => "Бесконечный поток из каталога Spotify — похожие артисты, мировые релизы и хиты",
        "soundcloud" => "Бесконечный поток SoundCloud — андеграунд, ремиксы и треки, которых нет в ЯМ",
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
    };
    center_ui.add(egui::Label::new(FontRole::Body.text(subtitle, colors.text_secondary)).wrap());

    if !active_tags.is_empty() {
        center_ui.add_space(10.0);
        center_ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
            for tag in &active_tags {
                egui::Frame::NONE
                    .fill(colors.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, colors.border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.label(FontRole::Caption.text(tag, colors.text_secondary));
                    });
            }
        });
    }

    // `.wave-play-btn` (`52x52px`)
    let play_center = Pos2::new(right_x + 26.0, hero_r.center().y);
    let play_r = Rect::from_center_size(play_center, Vec2::splat(52.0));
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
    let is_wave_playing = state.is_wave_active && state.playback.is_playing;
    draw_icon(
        ui.painter(),
        play_r.shrink(15.0),
        if is_wave_playing { Icon::Pause } else { Icon::Play },
        colors.contrast_btn_fg,
    );
    if play_resp.clicked() {
        if state.is_wave_active && state.current_track.is_some() {
            state.toggle_play_pause(backend);
        } else if !state.wave_loading {
            state.start_wave(false, backend);
        }
    }

    // `.wave-settings-btn` (`height: 40px; border-radius: 10px`)
    let cfg_r = Rect::from_min_size(
        Pos2::new(play_r.right() + 12.0, hero_r.center().y - 20.0),
        Vec2::new(settings_w, 40.0),
    );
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
        Rect::from_center_size(Pos2::new(cfg_r.left() + 22.0, cfg_r.center().y), Vec2::splat(15.0)),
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
    if cfg_resp.clicked() {
        state.open_overlay(ActiveOverlay::WaveModal);
    }

    // ── 2. Wave Loading Box OR «Сейчас в потоке волны» (`home_view.tsx:215-318`) ──
    if state.wave_loading {
        ui.add_space(24.0);
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Md.corner())
            .inner_margin(egui::Margin::symmetric(20, 22))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let msg = match state.wave_settings.source.as_str() {
                        "spotify" => "Запускаем «Мою волну» Spotify...",
                        "soundcloud" => "Запускаем «Мою волну» SoundCloud...",
                        "yandex" => "Запускаем «Мою волну» Яндекс Музыки...",
                        _ => "Запускаем «Мою волну»...",
                    };
                    ui.label(FontRole::Card.text(msg, colors.text_primary));
                });
            });
    } else if state.is_wave_active {
        if let Some(cur) = state.current_track.clone() {
            ui.add_space(24.0);
            ui.label(FontRole::Section.text("Сейчас в потоке волны", colors.text_primary));
            ui.add_space(10.0);

            let next_wave = state.queue.get(state.queue_index + 1).cloned();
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
                draw_cover_art(
                    ui,
                    cov1,
                    10,
                    cur.cover_url.as_deref(),
                    None,
                    &cur.title,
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
                p1.text(
                    Pos2::new(clip1.left() + bw1 + 6.0, r1.top() + 55.0),
                    Align2::LEFT_CENTER,
                    &cur.artist,
                    FontRole::Caption.font_id(),
                    colors.text_secondary,
                );

                let dis_r =
                    Rect::from_center_size(Pos2::new(r1.right() - 24.0, r1.center().y), Vec2::splat(30.0));
                let dis_resp = ui.interact(dis_r, Id::new("wave_now_dislike"), Sense::click());
                draw_icon(
                    ui.painter(),
                    dis_r.shrink(7.5),
                    Icon::ThumbsDown,
                    if dis_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_muted
                    },
                );
                if dis_resp
                    .on_hover_text("Не нравится — убрать из Моей волны")
                    .clicked()
                {
                    state.dislike_track(cur.clone(), backend);
                }

                // Card 2: ДАЛЕЕ В ВОЛНЕ + SkipForward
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
                    let cov2 = Rect::from_min_size(r2.min + Vec2::new(10.0, 11.0), Vec2::splat(52.0));
                    draw_cover_art(
                        ui,
                        cov2,
                        10,
                        nxt.cover_url.as_deref(),
                        None,
                        &nxt.title,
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
                        Rect::from_center_size(Pos2::new(r2.right() - 24.0, r2.center().y), Vec2::splat(16.0)),
                        Icon::Next,
                        colors.text_muted,
                    );
                    if resp2.on_hover_text("Переключить на следующий трек волны").clicked() {
                        state.play_next(false, backend);
                    }
                }
            });
        }
    }

    // ── 3. «Недавно слушали» (`home_view.tsx:341-380`) ──────────────────────
    if !state.recent_tracks.is_empty() {
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(19.0), Sense::hover());
            draw_icon(ui.painter(), ic_r, Icon::Clock, colors.accent);
            ui.label(FontRole::Section.text("Недавно слушали", colors.text_primary));
        });
        ui.add_space(10.0);

        let recent: Vec<_> = state.recent_tracks.iter().take(12).cloned().collect();
        let avail_w = ui.available_width();
        let cols = if avail_w > 1120.0 {
            6
        } else if avail_w > 860.0 {
            4
        } else if avail_w > 600.0 {
            3
        } else {
            2
        };
        let gap = 10.0;
        let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(165.0);

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for track in &recent {
                let is_cur = state.current_track.as_ref().map(|t| t.id.as_str())
                    == Some(track.id.as_str());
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
                draw_cover_art(
                    ui,
                    cov_r,
                    10,
                    track.cover_url.as_deref(),
                    None,
                    &track.title,
                    images,
                    is_cur && state.playback.is_playing,
                    state.playback.is_playing,
                    state.playback.audio_level,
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
                    colors.text_primary,
                );
                p.text(
                    Pos2::new(clip.left(), rect.top() + 43.0),
                    Align2::LEFT_CENTER,
                    &track.artist,
                    FontRole::Caption.font_id(),
                    colors.text_secondary,
                );

                if resp.clicked() {
                    if is_cur {
                        state.toggle_play_pause(backend);
                    } else {
                        state.is_wave_active = false;
                        state.play_track_in_queue(track.clone(), Some(recent.clone()), false, backend);
                    }
                }
            }
        });
    }

    // ── 4. «Плейлисты для тебя» (`home_view.tsx:382-436`) ───────────────────
    ui.add_space(26.0);
    ui.horizontal(|ui| {
        let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(19.0), Sense::hover());
        draw_icon(ui.painter(), ic_r, Icon::Sparkles, colors.accent);
        ui.label(FontRole::Section.text("Плейлисты для тебя", colors.text_primary));
    });
    ui.add_space(10.0);

    let mut cards = vec![state.daily_mix.clone()];
    cards.extend(state.curated_playlists.clone());

    let avail_w = ui.available_width();
    let cols = if avail_w > 860.0 { 4 } else { 2 };
    let gap = 14.0;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(170.0, 260.0);
    let card_h = card_w + 56.0;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(gap);
        for pl in cards.iter().take(4) {
            let (base_rect, resp) =
                ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
            let ht = MotionSpec::animate_bool(
                ui,
                Id::new("curated_card").with(&pl.id),
                resp.hovered(),
                MotionPreset::InteractivePress,
            );
            let rect = base_rect.translate(Vec2::new(0.0, -3.0 * ht));

            let bg = blend(colors.bg_elevated, colors.bg_surface, 0.25);
            ui.painter().rect_filled(rect, RadiusToken::Lg.corner(), bg);
            ui.painter().rect_stroke(
                rect,
                RadiusToken::Lg.corner(),
                BorderKind::Glow.stroke(colors, ht),
                egui::StrokeKind::Inside,
            );

            let cov_r = Rect::from_min_size(rect.min + Vec2::new(11.0, 11.0), Vec2::splat(card_w - 22.0));
            draw_cover_art(
                ui,
                cov_r,
                12,
                pl.cover_url.as_deref(),
                Some(&pl.cover_key),
                &pl.title,
                images,
                false,
                false,
                0.0,
                colors,
            );

            let badge_txt = match pl.cover_key.as_str() {
                "daily" => "Для тебя",
                "winter" => "Сезонный",
                "viral" | "tiktok" => "Вирусное",
                "night" => "Атмосфера",
                _ => &pl.badge,
            };
            let bg_galley = ui.painter().layout_no_wrap(
                badge_txt.to_string(),
                FontId::new(11.0, egui::FontFamily::Name("semibold".into())),
                Color32::WHITE,
            );
            let badge_r = Rect::from_min_size(
                cov_r.min + Vec2::new(10.0, 10.0),
                Vec2::new(bg_galley.size().x + 18.0, 24.0),
            );
            ui.painter().rect_filled(
                badge_r,
                CornerRadius::same(12),
                Color32::from_rgba_unmultiplied(12, 12, 16, 195),
            );
            ui.painter().text(
                badge_r.center(),
                Align2::CENTER_CENTER,
                badge_txt,
                FontId::new(11.0, egui::FontFamily::Name("semibold".into())),
                Color32::WHITE,
            );

            // Purple circular Play button — clicking plays curated tracks immediately!
            let pb = Rect::from_center_size(
                Pos2::new(cov_r.right() - 26.0, cov_r.bottom() - 26.0),
                Vec2::splat(38.0),
            );
            let pb_resp = ui.interact(pb, Id::new("cur_play").with(&pl.id), Sense::click());
            let pb_h = MotionSpec::animate_bool(
                ui,
                Id::new("cur_play_h").with(&pl.id),
                pb_resp.hovered(),
                MotionPreset::InteractivePress,
            );
            ui.painter()
                .circle_filled(pb.center(), 19.0 * (1.0 + pb_h * 0.06), colors.accent);
            draw_icon(ui.painter(), pb.shrink(11.0), Icon::Play, colors.accent_on);

            let clip = Rect::from_min_max(
                Pos2::new(rect.left() + 12.0, cov_r.bottom() + 8.0),
                Pos2::new(rect.right() - 12.0, rect.bottom() - 8.0),
            );
            let p = ui.painter().with_clip_rect(clip);
            p.text(
                Pos2::new(clip.left(), clip.top() + 10.0),
                Align2::LEFT_CENTER,
                &pl.title,
                FontRole::Card.font_id(),
                colors.text_primary,
            );
            p.text(
                Pos2::new(clip.left(), clip.top() + 30.0),
                Align2::LEFT_CENTER,
                &pl.subtitle,
                FontRole::Caption.font_id(),
                colors.text_muted,
            );

            if pb_resp.clicked() {
                if let Some(first) = pl.tracks.first().cloned() {
                    state.is_wave_active = false;
                    state.play_track_in_queue(first, Some(pl.tracks.clone()), false, backend);
                }
            } else if resp.clicked() {
                state.navigate(NavTab::Curated(pl.id.clone()), backend);
            }
        }
    });

    // ── 5. «Исполнители» & «Альбомы» (детерминированная сортировка + сетка как в старой версии!) ──
    let mut artist_map: std::collections::BTreeMap<String, (String, Option<String>, Option<String>, usize)> =
        std::collections::BTreeMap::new();
    let mut album_map: std::collections::BTreeMap<String, (String, String, Option<String>, usize)> =
        std::collections::BTreeMap::new();
    for tr in state.tracks.iter().chain(state.favorite_online.iter()) {
        let primary = tr
            .artist
            .split(',')
            .next()
            .unwrap_or(&tr.artist)
            .trim()
            .to_string();
        if !primary.is_empty()
            && primary != "Неизвестный исполнитель"
            && primary != "Локальный исполнитель"
        {
            let key = primary.to_lowercase();
            let entry = artist_map.entry(key).or_insert_with(|| {
                (
                    primary.clone(),
                    tr.artist_id.clone(),
                    tr.cover_url.clone(),
                    0,
                )
            });
            entry.3 += 1;
            if entry.2.is_none() && tr.cover_url.is_some() {
                entry.2 = tr.cover_url.clone();
            }
        }

        let alb = tr.album.trim();
        if !alb.is_empty()
            && alb != "Яндекс Музыка"
            && alb != "Локальная медиатека"
            && alb != "SoundCloud"
            && alb != "Spotify"
        {
            let akey = format!("{}::{}", alb.to_lowercase(), primary.to_lowercase());
            let entry = album_map
                .entry(akey)
                .or_insert_with(|| (alb.to_string(), primary.clone(), tr.cover_url.clone(), 0));
            entry.3 += 1;
            if entry.2.is_none() && tr.cover_url.is_some() {
                entry.2 = tr.cover_url.clone();
            }
        }
    }

    let mut home_artists: Vec<_> = artist_map.into_values().collect();
    // Детерминированная сортировка: сначала по числу треков DESC, затем по имени ASC (НИКОГДА не прыгает!)
    home_artists.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    if !home_artists.is_empty() {
        ui.add_space(26.0);
        ui.label(FontRole::Section.text("Исполнители", colors.text_primary));
        ui.add_space(10.0);
        let avail_w = ui.available_width();
        let gap = 12.0;
        let cols = ((avail_w + gap) / (138.0 + gap)).floor().max(2.0) as usize;
        let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(124.0, 168.0);
        let cov_sz = (card_w - 30.0).clamp(88.0, 114.0);
        let card_h = cov_sz + 72.0;

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for (name, aid, cov, count) in home_artists.into_iter().take(18) {
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("h_art").with(&name),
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
                    Pos2::new(r.center().x - cov_sz * 0.5, r.top() + 14.0),
                    Vec2::splat(cov_sz),
                );
                draw_cover_art(
                    ui,
                    cov_r,
                    (cov_sz * 0.5) as u8,
                    cov.as_deref(),
                    None,
                    &name,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );
                let clip = Rect::from_min_max(
                    Pos2::new(r.left() + 8.0, cov_r.bottom() + 8.0),
                    Pos2::new(r.right() - 8.0, r.bottom() - 8.0),
                );
                let p = ui.painter().with_clip_rect(clip);
                p.text(
                    Pos2::new(clip.center().x, clip.top() + 10.0),
                    Align2::CENTER_CENTER,
                    &name,
                    FontRole::Card.font_id(),
                    colors.text_primary,
                );
                p.text(
                    Pos2::new(clip.center().x, clip.top() + 29.0),
                    Align2::CENTER_CENTER,
                    format_ru_tracks_count(count),
                    FontRole::Micro.font_id(),
                    colors.text_muted,
                );
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.navigate(NavTab::Artist { name, id: aid }, backend);
                }
            }
        });
    }

    let mut home_albums: Vec<_> = album_map.into_values().collect();
    // Детерминированная сортировка: сначала по числу треков DESC, затем по названию ASC (НИКОГДА не прыгает!)
    home_albums.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    if !home_albums.is_empty() {
        ui.add_space(26.0);
        ui.label(FontRole::Section.text("Альбомы", colors.text_primary));
        ui.add_space(10.0);
        let avail_w = ui.available_width();
        let gap = 12.0;
        let cols = ((avail_w + gap) / (148.0 + gap)).floor().max(2.0) as usize;
        let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).clamp(132.0, 176.0);
        let cov_sz = (card_w - 22.0).clamp(108.0, 154.0);
        let card_h = cov_sz + 66.0;

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for (alb_name, art_name, cov, _cnt) in home_albums.into_iter().take(18) {
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("h_alb").with(&alb_name).with(&art_name),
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
                    Pos2::new(r.center().x - cov_sz * 0.5, r.top() + 11.0),
                    Vec2::splat(cov_sz),
                );
                draw_cover_art(
                    ui,
                    cov_r,
                    10,
                    cov.as_deref(),
                    None,
                    &alb_name,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );
                let clip = Rect::from_min_max(
                    Pos2::new(r.left() + 11.0, cov_r.bottom() + 8.0),
                    Pos2::new(r.right() - 11.0, r.bottom() - 8.0),
                );
                let p = ui.painter().with_clip_rect(clip);
                p.text(
                    Pos2::new(clip.left(), clip.top() + 10.0),
                    Align2::LEFT_CENTER,
                    &alb_name,
                    FontRole::Card.font_id(),
                    colors.text_primary,
                );
                p.text(
                    Pos2::new(clip.left(), clip.top() + 29.0),
                    Align2::LEFT_CENTER,
                    &art_name,
                    FontRole::Micro.font_id(),
                    colors.text_muted,
                );
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.navigate(
                        NavTab::Album {
                            name: alb_name,
                            artist: Some(art_name),
                            id: None,
                        },
                        backend,
                    );
                }
            }
        });
    }

    // ── 6. «Локальная коллекция (N)» (`home_view.tsx:498-525`) ──────────────
    if !state.tracks.is_empty() {
        ui.add_space(28.0);
        ui.label(FontRole::Section.text(
            format!("Локальная коллекция ({})", state.tracks.len()),
            colors.text_primary,
        ));
        ui.add_space(10.0);
        let limit = state.home_render_limit.min(state.tracks.len());
        let visible: Vec<_> = state.tracks[..limit].to_vec();
        render_track_list(ui, &visible, false, None, state, backend, images, colors);
        if state.tracks.len() > limit {
            ui.add_space(14.0);
            ui.vertical_centered(|ui| {
                if ui
                    .add(
                        egui::Button::new(FontRole::Caption.text(
                            format!("Показать ещё ({})", state.tracks.len() - limit),
                            colors.text_primary,
                        ))
                        .fill(colors.bg_elevated)
                        .corner_radius(CornerRadius::same(10))
                        .min_size(Vec2::new(170.0, 36.0)),
                    )
                    .clicked()
                {
                    state.home_render_limit += 40;
                }
            });
        }
    }
}

/// Shared 5-column Track Table renderer used across all views
pub fn render_track_list(
    ui: &mut Ui,
    list: &[TrackItem],
    can_remove: bool,
    playlist_id: Option<&str>,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    if list.is_empty() {
        return;
    }
    track_table_header(ui, colors);

    let cur_id = state.current_track.as_ref().map(|t| t.id.clone());
    let is_playing = state.playback.is_playing;
    let audio_level = state.playback.audio_level;

    for (idx, track) in list.iter().enumerate() {
        let is_current = cur_id.as_deref() == Some(track.id.as_str());
        let is_fav = state.is_favorite(&track.id);
        match track_row(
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
        ) {
            TrackRowAction::Play => {
                if is_current {
                    state.toggle_play_pause(backend);
                } else {
                    state.is_wave_active = false;
                    state.play_track_in_queue(track.clone(), Some(list.to_vec()), false, backend);
                }
            }
            TrackRowAction::ToggleFavorite => {
                state.toggle_favorite(track, backend);
            }
            TrackRowAction::OpenArtist => {
                state.navigate(
                    NavTab::Artist {
                        name: track.artist.clone(),
                        id: track.artist_id.clone(),
                    },
                    backend,
                );
            }
            TrackRowAction::OpenAlbum => {
                state.navigate(
                    NavTab::Album {
                        name: track.album.clone(),
                        artist: Some(track.artist.clone()),
                        id: None,
                    },
                    backend,
                );
            }
            TrackRowAction::AddToPlaylist => {
                state.open_overlay(ActiveOverlay::PlaylistPicker(track.clone()));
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
}
