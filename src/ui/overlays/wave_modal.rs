use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::{draw_brand_icon, draw_icon, BrandIcon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, AbyssColors};
use crate::ui::widgets::icon_button;

const MOODS: &[&str] = &["Спокойное", "Бодрое", "Грустное", "Весёлое", "Мрачное", "Романтичное"];
const ACTIVITIES: &[&str] = &["Для фокуса", "В дорогу", "Тренировка", "Вечерний чилл", "Ночью", "Для кода"];
const CHARACTERS: &[&str] = &["Любимое", "Незнакомое", "Популярное", "Новинки"];
const GENRES: &[&str] = &["Рок", "Инди", "Электроника", "Хип-хоп", "Лоу-фай", "Акустика"];
const LANGUAGES: &[&str] = &["Русский", "Английский", "Без слов", "Любой"];

fn filter_pill(ui: &mut egui::Ui, label: &str, active: bool, colors: &AbyssColors) -> bool {
    let font = FontId::new(12.5, egui::FontFamily::Name("semibold".into()));
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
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
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font, fg);
    resp.clicked()
}

/// Exact 1:1 Frameless GPU Glass Wave Modal matching `step_21_shot_1.png`
pub fn show_wave_modal(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let raw = ctx.animate_bool_with_time(
        Id::new("wave_modal_anim"),
        state.active_overlay.is_wave(),
        MotionSpec::BASE_SEC,
    );
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let mut launch = false;
    let mut settings_dirty = false;
    let mut close_clicked = false;

    let screen = ctx.screen_rect();
    egui::Area::new(Id::new("wave_modal_backdrop"))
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
                close_clicked = true;
            }
        });

    let card_size = Vec2::new(560.0_f32.min(screen.width() - 40.0), 610.0_f32.min(screen.height() - 48.0));
    let card_pos = screen.center() - card_size * 0.5 + Vec2::new(0.0, (1.0 - anim) * 16.0);

    let prev_wave_settings = state.wave_settings.clone();
    let prev_hide_ai = state.hide_ai_tracks;

    egui::Area::new(Id::new("abyss_wave_modal_card"))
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

            // Header
            inner.horizontal(|ui| {
                ui.label(FontRole::Title.text("Настройка Моей волны", colors.text_primary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Close, 28.0, colors.text_secondary, colors.bg_hover, "Закрыть")
                        .clicked()
                    {
                        close_clicked = true;
                    }
                });
            });

            inner.add_space(14.0);

            ScrollKind::Modal
                .area("wave_modal_scroll")
                .max_height((card_size.y - 148.0).max(200.0))
                .show(&mut inner, |ui| {
                    // Источник музыки (horizontal tabs with Brand SVG + purple underline)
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
                            let active = state.wave_settings.source == id;
                            let font = FontId::new(12.5, egui::FontFamily::Name("semibold".into()));
                            let g = ui.painter().layout_no_wrap(lbl.to_string(), font.clone(), Color32::WHITE);
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(g.size().x + 26.0, 30.0), Sense::click());
                            let ic = Pos2::new(r.left() + 9.0, r.center().y);
                            match id {
                                "all" => draw_icon(ui.painter(), Rect::from_center_size(ic, Vec2::splat(15.0)), Icon::Globe, if active { colors.text_primary } else { colors.text_muted }),
                                "yandex" => draw_brand_icon(ui.painter(), Rect::from_center_size(ic, Vec2::splat(15.0)), BrandIcon::YandexMusic),
                                "spotify" => draw_brand_icon(ui.painter(), Rect::from_center_size(ic, Vec2::splat(15.0)), BrandIcon::Spotify),
                                "soundcloud" => draw_brand_icon(ui.painter(), Rect::from_center_size(ic, Vec2::new(20.0, 12.0)), BrandIcon::SoundCloud),
                                _ => {}
                            }
                            ui.painter().text(
                                Pos2::new(r.left() + 24.0, r.center().y),
                                Align2::LEFT_CENTER,
                                lbl,
                                font,
                                if active { colors.text_primary } else { colors.text_muted },
                            );
                            if active {
                                let bar_col = match id {
                                    "yandex" => Color32::from_rgb(234, 179, 8),
                                    "spotify" => Color32::from_rgb(30, 215, 96),
                                    "soundcloud" => Color32::from_rgb(255, 85, 0),
                                    _ => colors.accent,
                                };
                                ui.painter().rect_filled(
                                    Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 2.0), r.right_bottom()),
                                    CornerRadius::same(1),
                                    bar_col,
                                );
                            }
                            if resp.clicked() {
                                state.wave_settings.source = id.to_string();
                            }
                        }
                    });

                    ui.add_space(14.0);
                    ui.label(FontRole::Micro.text("Под настроение", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &m in MOODS {
                            let active = state.wave_settings.mood.as_deref() == Some(m);
                            if filter_pill(ui, m, active, colors) {
                                state.wave_settings.mood = if active { None } else { Some(m.to_string()) };
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.label(FontRole::Micro.text("Под занятие", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &a in ACTIVITIES {
                            let active = state.wave_settings.activity.as_deref() == Some(a);
                            if filter_pill(ui, a, active, colors) {
                                state.wave_settings.activity = if active { None } else { Some(a.to_string()) };
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.label(FontRole::Micro.text("По характеру", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &c in CHARACTERS {
                            let active = state.wave_settings.character.as_deref() == Some(c);
                            if filter_pill(ui, c, active, colors) {
                                state.wave_settings.character = if active { None } else { Some(c.to_string()) };
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.label(FontRole::Micro.text("По жанру", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &g in GENRES {
                            let active = state.wave_settings.genre.as_deref() == Some(g);
                            if filter_pill(ui, g, active, colors) {
                                state.wave_settings.genre = if active { None } else { Some(g.to_string()) };
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.label(FontRole::Micro.text("По языку", colors.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for &l in LANGUAGES {
                            let active = state.wave_settings.language.as_deref() == Some(l)
                                || (l == "Любой" && state.wave_settings.language.is_none());
                            if filter_pill(ui, l, active, colors) {
                                state.wave_settings.language = if l == "Любой" { None } else { Some(l.to_string()) };
                            }
                        }
                    });

                    ui.add_space(14.0);

                    // Inset Card: Скрывать ИИ-треки
                    let (ai_r, ai_resp) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 52.0), Sense::click());
                    ui.painter()
                        .rect_filled(ai_r, RadiusToken::Md.corner(), colors.bg_elevated);
                    ui.painter().rect_stroke(
                        ai_r,
                        RadiusToken::Md.corner(),
                        Stroke::new(1.0_f32, colors.border),
                        egui::StrokeKind::Inside,
                    );
                    let sw_r = Rect::from_center_size(
                        Pos2::new(ai_r.right() - 34.0, ai_r.center().y),
                        Vec2::new(40.0, 22.0),
                    );
                    let ai_text_clip = Rect::from_min_max(
                        Pos2::new(ai_r.left() + 16.0, ai_r.top() + 4.0),
                        Pos2::new((sw_r.left() - 12.0).max(ai_r.left() + 80.0), ai_r.bottom() - 4.0),
                    );
                    let tp = ui.painter().with_clip_rect(ai_text_clip);
                    tp.text(
                        Pos2::new(ai_text_clip.left(), ai_r.top() + 18.0),
                        Align2::LEFT_CENTER,
                        "Скрывать ИИ-треки",
                        FontRole::Card.font_id(),
                        colors.text_primary,
                    );
                    tp.text(
                        Pos2::new(ai_text_clip.left(), ai_r.top() + 36.0),
                        Align2::LEFT_CENTER,
                        "Отсеивать Suno, Udio, ИИ-каверы и сгенерированный слоп",
                        FontRole::Micro.font_id(),
                        colors.text_muted,
                    );
                    let sw_t = MotionSpec::animate_bool(
                        ui,
                        Id::new("wave_ai_sw"),
                        state.hide_ai_tracks,
                        MotionPreset::InteractivePress,
                    );
                    ui.painter().rect_filled(
                        sw_r,
                        CornerRadius::same(11),
                        blend(colors.bg_base, colors.accent, sw_t),
                    );
                    ui.painter().circle_filled(
                        Pos2::new(sw_r.left() + 11.0 + sw_t * 18.0, sw_r.center().y),
                        8.0,
                        Color32::WHITE,
                    );
                    if ai_resp.clicked() {
                        state.hide_ai_tracks = !state.hide_ai_tracks;
                        backend.set_hide_ai_tracks(state.hide_ai_tracks);
                    }
                });

            inner.add_space(14.0);

            // Footer: muted "Сбросить всё" + white "Применить" pill
            inner.horizontal(|ui| {
                let (_, reset_resp) = ui.allocate_exact_size(Vec2::new(110.0, 36.0), Sense::click());
                ui.painter().text(
                    Pos2::new(reset_resp.rect.left(), reset_resp.rect.center().y),
                    Align2::LEFT_CENTER,
                    "Сбросить всё",
                    FontRole::Caption.font_id(),
                    if reset_resp.hovered() { colors.text_primary } else { colors.text_muted },
                );
                if reset_resp.clicked() {
                    state.wave_settings.mood = None;
                    state.wave_settings.activity = None;
                    state.wave_settings.character = None;
                    state.wave_settings.genre = None;
                    state.wave_settings.language = None;
                    state.wave_settings.source = "all".to_string();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (ok_r, ok_resp) = ui.allocate_exact_size(Vec2::new(116.0, 36.0), Sense::click());
                    ui.painter().rect_filled(
                        ok_r,
                        CornerRadius::same(10),
                        colors.contrast_btn_bg,
                    );
                    ui.painter().text(
                        ok_r.center(),
                        Align2::CENTER_CENTER,
                        "Применить",
                        FontRole::Card.font_id(),
                        colors.contrast_btn_fg,
                    );
                    if ok_resp.clicked() {
                        launch = true;
                    }
                });
            });
        });

    if state.wave_settings.mood != prev_wave_settings.mood
        || state.wave_settings.activity != prev_wave_settings.activity
        || state.wave_settings.character != prev_wave_settings.character
        || state.wave_settings.genre != prev_wave_settings.genre
        || state.wave_settings.language != prev_wave_settings.language
        || state.wave_settings.source != prev_wave_settings.source
        || state.hide_ai_tracks != prev_hide_ai
    {
        settings_dirty = true;
        state.save_wave_settings(backend);
        ctx.data_mut(|d| d.insert_temp(Id::new("wave_modal_dirty"), true));
    }

    let was_dirty: bool = ctx
        .data(|d| d.get_temp(Id::new("wave_modal_dirty")))
        .unwrap_or(false);

    if launch || (close_clicked && (was_dirty || settings_dirty)) {
        ctx.data_mut(|d| d.insert_temp(Id::new("wave_modal_dirty"), false));
        state.save_wave_settings(backend);
        state.close_all_overlays();
        state.start_wave(false, backend);
    } else if close_clicked {
        state.close_all_overlays();
    }
}
