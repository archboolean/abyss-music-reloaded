use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, SettingsTab, ToastKind, WaveSettings};
use crate::ui::design_system::{
    font_semibold, BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind,
};
use crate::ui::icons::{draw_brand_icon, draw_icon, BrandIcon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, AbyssColors};
use crate::ui::widgets::icon_button;

const MOODS: &[&str] = &["Спокойное", "Бодрое", "Грустное", "Весёлое", "Мрачное", "Романтичное"];
const ACTIVITIES: &[&str] = &["Для фокуса", "В дорогу", "Тренировка", "Вечерний чилл", "Ночью", "Для кода"];
const CHARACTERS: &[&str] = &["Любимое", "Незнакомое", "Популярное", "Новинки"];
const GENRES: &[&str] = &[
    "Рок",
    "Инди",
    "Электроника",
    "Хип-хоп",
    "Поп",
    "R'n'B",
    "Джаз",
    "Фонк",
    "Лоу-фай",
    "Акустика",
];
const LANGUAGES: &[&str] = &["Русский", "Английский", "Без слов", "Любой"];

fn filter_pill(ui: &mut egui::Ui, label: &str, active: bool, colors: &AbyssColors) -> bool {
    let font = FontId::new(12.5, font_semibold());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, Color32::WHITE);
    let (r, resp) = ui.allocate_exact_size(Vec2::new(galley.size().x + 24.0, 32.0), Sense::click());
    let ht = MotionSpec::animate_bool(
        ui,
        Id::new("wf_pill").with(label),
        resp.hovered(),
        MotionPreset::InteractivePress,
    );
    let bg = if active {
        colors.contrast_btn_bg
    } else {
        blend(colors.bg_elevated, colors.bg_hover, ht)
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
            BorderKind::Glow.stroke(colors, ht),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter()
        .galley_with_override_text_color(r.center() - galley.size() * 0.5, galley, fg);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Exact 1:1 Frameless GPU Glass Wave Modal matching `step_21_shot_1.png`
pub fn show_wave_modal(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let is_open = state.active_overlay.is_wave();
    let draft_id = Id::new("wave_modal_draft");
    let was_open_id = Id::new("wave_modal_was_open");
    let was_open = ctx
        .data(|d| d.get_temp::<bool>(was_open_id))
        .unwrap_or(false);
    if is_open && !was_open {
        ctx.data_mut(|d| d.insert_temp(draft_id, state.wave_settings.clone()));
    }
    ctx.data_mut(|d| d.insert_temp(was_open_id, is_open));

    let raw = ctx.animate_bool_with_time(
        Id::new("wave_modal_anim"),
        is_open,
        MotionSpec::BASE_SEC,
    );
    if raw > 0.001 && raw < 0.999 {
        ctx.request_repaint();
    }
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let mut draft = ctx
        .data(|d| d.get_temp::<WaveSettings>(draft_id))
        .unwrap_or_else(|| state.wave_settings.clone());

    let screen = ctx.screen_rect();
    let top_y = screen.top() + 34.0;
    let backdrop_size = Vec2::new(screen.width(), (screen.height() - 34.0).max(100.0));
    let card_size = Vec2::new(
        560.0_f32.min(screen.width() - 40.0),
        610.0_f32.min((screen.height() - 56.0).max(260.0)),
    );
    let card_pos = Pos2::new(
        screen.center().x - card_size.x * 0.5,
        top_y + ((backdrop_size.y - card_size.y) * 0.5).max(8.0) + (1.0 - anim) * 16.0,
    );
    let card_r = Rect::from_min_size(card_pos, card_size);
    let mut launch = false;

    egui::Area::new(Id::new("abyss_wave_modal_overlay"))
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

            // Header
            inner.horizontal(|ui| {
                ui.label(FontRole::Title.text("Настройка Моей волны", colors.text_primary));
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

            inner.add_space(14.0);

            ScrollKind::Modal
                .area("wave_modal_scroll")
                .max_height((card_size.y - 148.0).max(160.0))
                .show(&mut inner, |ui| {
                    // Источник музыки (wrapped tabs with Brand SVG + underline so SoundCloud never clips!)
                    ui.label(FontRole::Micro.text("Источник музыки", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(14.0, 6.0);
                        for (id, lbl) in [
                            ("all", "Все площадки"),
                            ("yandex", "Яндекс Музыка"),
                            ("spotify", "Spotify"),
                            ("soundcloud", "SoundCloud"),
                        ] {
                            let active = draft.source == id;
                            let font = FontId::new(12.5, font_semibold());
                            let g = ui
                                .painter()
                                .layout_no_wrap(lbl.to_string(), font, Color32::WHITE);
                            let (r, resp) = ui.allocate_exact_size(
                                Vec2::new(g.size().x + 26.0, 30.0),
                                Sense::click(),
                            );
                            let fg = if active || resp.hovered() {
                                colors.text_primary
                            } else {
                                colors.text_muted
                            };
                            let ic = Pos2::new(r.left() + 9.0, r.center().y);
                            match id {
                                "all" => draw_icon(
                                    ui.painter(),
                                    Rect::from_center_size(ic, Vec2::splat(15.0)),
                                    Icon::Globe,
                                    fg,
                                ),
                                "yandex" => draw_brand_icon(
                                    ui.painter(),
                                    Rect::from_center_size(ic, Vec2::splat(15.0)),
                                    BrandIcon::YandexMusic,
                                ),
                                "spotify" => draw_brand_icon(
                                    ui.painter(),
                                    Rect::from_center_size(ic, Vec2::splat(15.0)),
                                    BrandIcon::Spotify,
                                ),
                                "soundcloud" => draw_brand_icon(
                                    ui.painter(),
                                    Rect::from_center_size(ic, Vec2::new(20.0, 12.0)),
                                    BrandIcon::SoundCloud,
                                ),
                                _ => {}
                            }
                            ui.painter().galley_with_override_text_color(
                                Pos2::new(r.left() + 24.0, r.center().y - g.size().y * 0.5),
                                g,
                                fg,
                            );
                            if active {
                                let bar_col = match id {
                                    "yandex" => Color32::from_rgb(234, 179, 8),
                                    "spotify" => Color32::from_rgb(30, 215, 96),
                                    "soundcloud" => Color32::from_rgb(255, 85, 0),
                                    _ => colors.accent,
                                };
                                ui.painter().rect_filled(
                                    Rect::from_min_max(
                                        Pos2::new(r.left(), r.bottom() - 2.0),
                                        r.right_bottom(),
                                    ),
                                    CornerRadius::same(1),
                                    bar_col,
                                );
                            }
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                draft.source = id.to_string();
                            }
                        }
                    });

                    ui.add_space(14.0);
                    ui.label(FontRole::Micro.text("Под настроение", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &m in MOODS {
                            let active = draft.mood.as_deref() == Some(m);
                            if filter_pill(ui, m, active, colors) {
                                draft.mood = if active { None } else { Some(m.to_string()) };
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.label(FontRole::Micro.text("Под занятие", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &a in ACTIVITIES {
                            let active = draft.activity.as_deref() == Some(a);
                            if filter_pill(ui, a, active, colors) {
                                draft.activity = if active { None } else { Some(a.to_string()) };
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.label(FontRole::Micro.text("По характеру", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &c in CHARACTERS {
                            let active = draft.character.as_deref() == Some(c);
                            if filter_pill(ui, c, active, colors) {
                                draft.character = if active { None } else { Some(c.to_string()) };
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.label(FontRole::Micro.text("По жанру", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &g in GENRES {
                            let active = draft.genre.as_deref() == Some(g);
                            if filter_pill(ui, g, active, colors) {
                                draft.genre = if active { None } else { Some(g.to_string()) };
                            }
                        }
                        if let Some(custom_g) = draft
                            .genre
                            .as_deref()
                            .filter(|g| !GENRES.contains(g))
                            .map(str::to_string)
                        {
                            if filter_pill(ui, &custom_g, true, colors) {
                                draft.genre = None;
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.label(FontRole::Micro.text("По языку", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &l in LANGUAGES {
                            let active = draft.language.as_deref() == Some(l)
                                || (l == "Любой" && draft.language.is_none());
                            if filter_pill(ui, l, active, colors) {
                                draft.language = if l == "Любой" || active {
                                    None
                                } else {
                                    Some(l.to_string())
                                };
                            }
                        }
                    });

                    ui.add_space(14.0);

                    // Inset Card: Скрывать ИИ-треки
                    let (ai_r, ai_resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 52.0),
                        Sense::click(),
                    );
                    ui.painter()
                        .rect_filled(ai_r, RadiusToken::Md.corner(), colors.bg_elevated);
                    ui.painter().rect_stroke(
                        ai_r,
                        RadiusToken::Md.corner(),
                        Stroke::new(1.0_f32, colors.border),
                        egui::StrokeKind::Inside,
                    );
                    let text_clip = Rect::from_min_max(
                        Pos2::new(ai_r.left() + 16.0, ai_r.top()),
                        Pos2::new(ai_r.right() - 64.0, ai_r.bottom()),
                    );
                    let tp = ui.painter().with_clip_rect(text_clip);
                    tp.text(
                        Pos2::new(text_clip.left(), ai_r.top() + 18.0),
                        Align2::LEFT_CENTER,
                        "Скрывать ИИ-треки",
                        FontRole::Card.font_id(),
                        colors.text_primary,
                    );
                    tp.text(
                        Pos2::new(text_clip.left(), ai_r.top() + 36.0),
                        Align2::LEFT_CENTER,
                        "Отсеивать Suno, Udio, ИИ-каверы и сгенерированный нейросетями слоп",
                        FontRole::Micro.font_id(),
                        colors.text_muted,
                    );
                    let sw_r = Rect::from_center_size(
                        Pos2::new(ai_r.right() - 34.0, ai_r.center().y),
                        Vec2::new(40.0, 22.0),
                    );
                    let sw_t = MotionSpec::animate_bool(
                        ui,
                        Id::new("wave_ai_sw"),
                        state.hide_ai_tracks,
                        MotionPreset::InteractivePress,
                    );
                    let sw_off = if colors.is_light {
                        Color32::from_rgb(203, 213, 225)
                    } else {
                        colors.bg_base
                    };
                    ui.painter().rect_filled(
                        sw_r,
                        CornerRadius::same(11),
                        blend(sw_off, colors.accent, sw_t),
                    );
                    ui.painter().circle_filled(
                        Pos2::new(sw_r.left() + 11.0 + sw_t * 18.0, sw_r.center().y),
                        8.0,
                        Color32::WHITE,
                    );
                    if ai_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        state.hide_ai_tracks = !state.hide_ai_tracks;
                        backend.set_hide_ai_tracks(state.hide_ai_tracks);
                        backend.cloud_push_prefs_async(state.frontend_sync_prefs());
                    }
                });

            inner.add_space(14.0);

            // Footer: muted "Сбросить всё" + white "Применить" pill
            inner.horizontal(|ui| {
                let (_, reset_resp) =
                    ui.allocate_exact_size(Vec2::new(110.0, 36.0), Sense::click());
                ui.painter().text(
                    Pos2::new(reset_resp.rect.left(), reset_resp.rect.center().y),
                    Align2::LEFT_CENTER,
                    "Сбросить всё",
                    FontRole::Caption.font_id(),
                    if reset_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_muted
                    },
                );
                if reset_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    draft.mood = None;
                    draft.activity = None;
                    draft.character = None;
                    draft.genre = None;
                    draft.language = None;
                    draft.source = "all".to_string();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (ok_r, ok_resp) =
                        ui.allocate_exact_size(Vec2::new(116.0, 36.0), Sense::click());
                    let ok_bg = if ok_resp.hovered() {
                        blend(colors.contrast_btn_bg, Color32::WHITE, 0.12)
                    } else {
                        colors.contrast_btn_bg
                    };
                    ui.painter()
                        .rect_filled(ok_r, CornerRadius::same(10), ok_bg);
                    ui.painter().text(
                        ok_r.center(),
                        Align2::CENTER_CENTER,
                        "Применить",
                        FontRole::Card.font_id(),
                        colors.contrast_btn_fg,
                    );
                    if ok_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        launch = true;
                    }
                });
            });

            if bg_resp.clicked() {
                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                    if !card_r.contains(pos) {
                        state.close_all_overlays();
                    }
                }
            }
        });

    ctx.data_mut(|d| d.insert_temp(draft_id, draft.clone()));

    if launch {
        if draft.source == "yandex" && !state.yandex_authorized {
            state.settings_tab = SettingsTab::Account;
            state.open_overlay(ActiveOverlay::Settings);
            state.push_toast(
                ToastKind::Info,
                "Войдите через Яндекс ID, чтобы запустить волну Яндекс Музыки",
            );
        } else {
            state.wave_settings = draft;
            state.active_artist_wave = None;
            state.persist_wave_settings(backend);
            backend.cloud_push_prefs_async(state.frontend_sync_prefs());
            state.close_all_overlays();
            state.start_wave(false, backend);
        }
    }
}
