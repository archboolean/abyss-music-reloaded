use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::{Backend, ResetAccountOptions, APP_VERSION};
use crate::state::{ActiveOverlay, AppState, SettingsTab};
use crate::ui::design_system::{
    BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind,
};
use crate::ui::icons::{draw_brand_icon, draw_icon, BrandIcon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors, THEME_PRESETS};
use crate::ui::widgets::icon_button;

#[derive(Clone, Copy)]
struct ResetUiState {
    confirm_open: bool,
    library: bool,
    prefs: bool,
    audio_cache: bool,
    logout: bool,
    oauth_input_open: bool,
}

impl Default for ResetUiState {
    fn default() -> Self {
        Self {
            confirm_open: false,
            library: true,
            prefs: true,
            audio_cache: false,
            logout: false,
            oauth_input_open: false,
        }
    }
}

fn draw_ui_switch(ui: &mut Ui, id: Id, rect: Rect, on: bool, colors: &AbyssColors) {
    let t = MotionSpec::animate_bool(ui, id, on, MotionPreset::InteractivePress);
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(12),
        blend(Color32::from_rgb(52, 52, 60), colors.accent, t),
    );
    let knob_x = rect.left() + 12.0 + t * (rect.width() - 24.0);
    ui.painter()
        .circle_filled(Pos2::new(knob_x, rect.center().y), 9.0, Color32::WHITE);
}

fn settings_pill_btn(
    ui: &mut Ui,
    id: Id,
    label: &str,
    icon: Option<Icon>,
    primary_white: bool,
    danger: bool,
    disabled: bool,
    colors: &AbyssColors,
) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        FontId::new(12.5, egui::FontFamily::Name("semibold".into())),
        Color32::WHITE,
    );
    let icon_w = if icon.is_some() { 21.0 } else { 0.0 };
    let w = (galley.size().x + icon_w + 30.0).max(88.0);
    let (r, resp) = ui.allocate_exact_size(
        Vec2::new(w, 34.0),
        if disabled { Sense::hover() } else { Sense::click() },
    );
    let ht = MotionSpec::animate_bool(ui, id, resp.hovered() && !disabled, MotionPreset::InteractivePress);

    let (bg, border, fg) = if primary_white {
        let base = if disabled {
            with_alpha(Color32::WHITE, 120)
        } else {
            blend(Color32::from_rgb(238, 238, 243), Color32::WHITE, ht)
        };
        (base, Color32::TRANSPARENT, Color32::from_rgb(18, 18, 23))
    } else if danger {
        (
            Color32::from_rgba_unmultiplied(239, 68, 68, (22.0 + 18.0 * ht) as u8),
            Color32::from_rgba_unmultiplied(239, 68, 68, (75.0 + 35.0 * ht) as u8),
            Color32::from_rgb(248, 113, 113),
        )
    } else {
        (
            blend(colors.bg_base, colors.bg_hover, ht),
            colors.border_hover,
            colors.text_primary,
        )
    };

    ui.painter().rect_filled(r, CornerRadius::same(17), bg);
    if border != Color32::TRANSPARENT {
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(17),
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
    }

    let mut cur_x = r.left() + 15.0;
    if let Some(ic) = icon {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(Pos2::new(cur_x + 7.5, r.center().y), Vec2::splat(15.0)),
            ic,
            fg,
        );
        cur_x += 21.0;
    }
    ui.painter().text(
        Pos2::new(cur_x, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.5, egui::FontFamily::Name("semibold".into())),
        fg,
    );
    resp
}

fn card_frame(colors: &AbyssColors) -> egui::Frame {
    egui::Frame::NONE
        .fill(colors.bg_elevated)
        .stroke(Stroke::new(1.0_f32, colors.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(egui::Margin::symmetric(16, 14))
}

/// Exact 1:1 Frameless GPU Glass Settings Modal matching `step_25_shot_1.png` & `step_27_shot_1.png`
pub fn show_settings_modal(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let raw = ctx.animate_bool_with_time(
        Id::new("settings_modal_anim"),
        state.active_overlay.is_settings(),
        MotionSpec::BASE_SEC,
    );
    let anim = MotionSpec::ease_standard(raw);
    if anim <= 0.01 {
        return;
    }

    let rst_id = Id::new("settings_reset_ui_state");
    let mut rst = ctx
        .data_mut(|d| d.get_temp::<ResetUiState>(rst_id))
        .unwrap_or_default();

    let screen = ctx.screen_rect();
    // Dimmed backdrop
    egui::Area::new(Id::new("settings_backdrop"))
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
                rst.confirm_open = false;
                state.close_all_overlays();
            }
        });

    let card_size = Vec2::new(
        680.0_f32.min(screen.width() - 40.0),
        680.0_f32.min(screen.height() - 44.0),
    );
    let card_pos = screen.center() - card_size * 0.5 + Vec2::new(0.0, (1.0 - anim) * 14.0);

    egui::Area::new(Id::new("abyss_settings_modal_card"))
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

            let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(card_r.shrink(24.0)));

            // Header
            inner.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(FontRole::Title.text("Настройки", colors.text_primary));
                    ui.label(FontRole::Caption.text(
                        "Профиль Яндекс Музыки и внешний вид",
                        colors.text_muted,
                    ));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(
                        ui,
                        Icon::Close,
                        30.0,
                        colors.text_secondary,
                        colors.bg_hover,
                        "Закрыть",
                    )
                    .clicked()
                    {
                        rst.confirm_open = false;
                        state.close_all_overlays();
                    }
                });
            });

            inner.add_space(14.0);

            // Segmented Pill Tab Switcher (`[User/UserCheck] Аккаунт` | `[Palette] Темы и вид`)
            let seg_w = inner.available_width();
            let (seg_r, _) = inner.allocate_exact_size(Vec2::new(seg_w, 40.0), Sense::hover());
            inner.painter()
                .rect_filled(seg_r, RadiusToken::Pill.corner(), colors.bg_base);
            inner.painter().rect_stroke(
                seg_r,
                RadiusToken::Pill.corner(),
                Stroke::new(1.0_f32, colors.border),
                egui::StrokeKind::Inside,
            );

            let half = (seg_w - 8.0) * 0.5;
            let account_icon = if state.yandex_authorized {
                Icon::UserCheck
            } else {
                Icon::User
            };
            for (idx, (tab, tab_icon, label)) in [
                (SettingsTab::Account, account_icon, "Аккаунт"),
                (SettingsTab::Appearance, Icon::Palette, "Темы и вид"),
            ]
            .iter()
            .enumerate()
            {
                let active = state.settings_tab == *tab;
                let r = Rect::from_min_size(
                    Pos2::new(seg_r.left() + 4.0 + idx as f32 * half, seg_r.top() + 4.0),
                    Vec2::new(half, 32.0),
                );
                let resp = inner.interact(r, Id::new("settings_seg").with(idx), Sense::click());
                if active {
                    inner.painter().rect_filled(
                        r,
                        RadiusToken::Pill.corner(),
                        blend(colors.bg_elevated, Color32::WHITE, 0.08),
                    );
                    inner.painter().rect_stroke(
                        r,
                        RadiusToken::Pill.corner(),
                        Stroke::new(1.0_f32, colors.border_hover),
                        egui::StrokeKind::Inside,
                    );
                }
                let fg = if active {
                    colors.text_primary
                } else {
                    colors.text_muted
                };
                let g = inner.painter().layout_no_wrap(
                    label.to_string(),
                    FontRole::Card.font_id(),
                    fg,
                );
                let tot_w = 16.0 + 7.0 + g.size().x;
                let sx = r.center().x - tot_w * 0.5;
                draw_icon(
                    inner.painter(),
                    Rect::from_center_size(Pos2::new(sx + 8.0, r.center().y), Vec2::splat(15.0)),
                    *tab_icon,
                    fg,
                );
                inner.painter().text(
                    Pos2::new(sx + 23.0, r.center().y),
                    Align2::LEFT_CENTER,
                    *label,
                    FontRole::Card.font_id(),
                    fg,
                );
                if resp.clicked() {
                    state.settings_tab = *tab;
                }
            }

            inner.add_space(14.0);

            ScrollKind::Modal
                .area("settings_body_scroll")
                .max_height((card_size.y - 165.0).max(220.0))
                .show(&mut inner, |ui| match state.settings_tab {
                    SettingsTab::Appearance => {
                        // «Светлая тема» Toggle Card (WCAG light-safe accents)
                        let (light_r, light_resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 56.0),
                            Sense::click(),
                        );
                        ui.painter().rect_filled(
                            light_r,
                            RadiusToken::Md.corner(),
                            colors.bg_elevated,
                        );
                        ui.painter().rect_stroke(
                            light_r,
                            RadiusToken::Md.corner(),
                            Stroke::new(1.0_f32, colors.border),
                            egui::StrokeKind::Inside,
                        );
                        draw_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                Pos2::new(light_r.left() + 24.0, light_r.center().y),
                                Vec2::splat(16.0),
                            ),
                            Icon::Sun,
                            if state.is_light_theme {
                                colors.accent
                            } else {
                                colors.text_secondary
                            },
                        );
                        ui.painter().text(
                            Pos2::new(light_r.left() + 44.0, light_r.top() + 20.0),
                            Align2::LEFT_CENTER,
                            "Светлая тема",
                            FontRole::Card.font_id(),
                            colors.text_primary,
                        );
                        ui.painter().text(
                            Pos2::new(light_r.left() + 44.0, light_r.top() + 38.0),
                            Align2::LEFT_CENTER,
                            "Автоматическая адаптация контраста акцентов по стандарту WCAG",
                            FontRole::Micro.font_id(),
                            colors.text_muted,
                        );
                        let lsw_r = Rect::from_center_size(
                            Pos2::new(light_r.right() - 36.0, light_r.center().y),
                            Vec2::new(42.0, 24.0),
                        );
                        draw_ui_switch(ui, Id::new("light_sw"), lsw_r, state.is_light_theme, colors);
                        if light_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            state.is_light_theme = !state.is_light_theme;
                            backend.set_setting(
                                "ui_light_theme",
                                if state.is_light_theme { "1" } else { "0" },
                            );
                        }

                        ui.add_space(10.0);

                        // «Тёплый экран» Toggle Card with Moon icon (`step_27_shot_1.png`)
                        let (night_r, night_resp) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 56.0),
                            Sense::click(),
                        );
                        ui.painter()
                            .rect_filled(night_r, RadiusToken::Md.corner(), colors.bg_elevated);
                        ui.painter().rect_stroke(
                            night_r,
                            RadiusToken::Md.corner(),
                            Stroke::new(1.0_f32, colors.border),
                            egui::StrokeKind::Inside,
                        );
                        draw_icon(
                            ui.painter(),
                            Rect::from_center_size(
                                Pos2::new(night_r.left() + 24.0, night_r.center().y),
                                Vec2::splat(16.0),
                            ),
                            Icon::Moon,
                            if state.is_night_mode {
                                colors.accent
                            } else {
                                colors.text_secondary
                            },
                        );
                        ui.painter().text(
                            Pos2::new(night_r.left() + 44.0, night_r.top() + 20.0),
                            Align2::LEFT_CENTER,
                            "Тёплый экран",
                            FontRole::Card.font_id(),
                            colors.text_primary,
                        );
                        ui.painter().text(
                            Pos2::new(night_r.left() + 44.0, night_r.top() + 38.0),
                            Align2::LEFT_CENTER,
                            "Тёплые оттенки экрана для комфорта глаз вечером",
                            FontRole::Micro.font_id(),
                            colors.text_muted,
                        );
                        let sw_r = Rect::from_center_size(
                            Pos2::new(night_r.right() - 36.0, night_r.center().y),
                            Vec2::new(42.0, 24.0),
                        );
                        draw_ui_switch(ui, Id::new("night_sw"), sw_r, state.is_night_mode, colors);
                        if night_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            state.is_night_mode = !state.is_night_mode;
                            backend.set_setting(
                                "ui_night_mode",
                                if state.is_night_mode { "1" } else { "0" },
                            );
                            backend.cloud_push_prefs_async(state.frontend_sync_prefs());
                        }

                        ui.add_space(12.0);

                        // App Icon Preset Selector (`silver` / `violet` / `obsidian`)
                        card_frame(colors).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                egui::RichText::new("Иконка приложения")
                                    .font(FontId::new(13.5, egui::FontFamily::Name("bold".into())))
                                    .color(colors.text_primary),
                            );
                            ui.add_space(8.0);
                            let icon_gap = 10.0;
                            let icon_w = ((ui.available_width() - icon_gap * 2.0) / 3.0).max(110.0);
                            let mut picked_icon: Option<&str> = None;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = icon_gap;
                                for (id, name, subtitle) in [
                                    ("silver", "Silver", "Холодное серебро"),
                                    ("violet", "Violet", "Фиолетовый неон"),
                                    ("obsidian", "Obsidian", "Глубокий графит"),
                                ] {
                                    let active = state.app_icon_id == id;
                                    let (ir, iresp) = ui.allocate_exact_size(
                                        Vec2::new(icon_w, 52.0),
                                        Sense::click(),
                                    );
                                    let ht = MotionSpec::animate_bool(
                                        ui,
                                        Id::new("app_icon_preset").with(id),
                                        iresp.hovered(),
                                        MotionPreset::InteractivePress,
                                    );
                                    ui.painter().rect_filled(
                                        ir,
                                        RadiusToken::Md.corner(),
                                        if active {
                                            blend(colors.bg_base, colors.accent, 0.16)
                                        } else {
                                            blend(colors.bg_base, colors.bg_hover, ht)
                                        },
                                    );
                                    ui.painter().rect_stroke(
                                        ir,
                                        RadiusToken::Md.corner(),
                                        Stroke::new(
                                            if active { 1.5_f32 } else { 1.0_f32 },
                                            if active {
                                                colors.accent
                                            } else {
                                                BorderKind::Glow.color(colors, ht)
                                            },
                                        ),
                                        egui::StrokeKind::Inside,
                                    );
                                    let thumb = Rect::from_min_size(
                                        ir.min + Vec2::new(10.0, 9.0),
                                        Vec2::splat(34.0),
                                    );
                                    if let Some(tex) = images.get_app_icon_variant(ui.ctx(), id) {
                                        ui.painter().image(
                                            tex.id(),
                                            thumb,
                                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    }
                                    ui.painter().text(
                                        Pos2::new(thumb.right() + 10.0, ir.top() + 19.0),
                                        Align2::LEFT_CENTER,
                                        name,
                                        FontRole::Card.font_id(),
                                        colors.text_primary,
                                    );
                                    ui.painter().text(
                                        Pos2::new(thumb.right() + 10.0, ir.top() + 36.0),
                                        Align2::LEFT_CENTER,
                                        subtitle,
                                        FontRole::Micro.font_id(),
                                        colors.text_muted,
                                    );
                                    if iresp
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        picked_icon = Some(id);
                                    }
                                }
                            });
                            if let Some(id) = picked_icon {
                                state.set_app_icon(id, ui.ctx(), backend);
                            }
                        });

                        ui.add_space(14.0);

                        // 4-column grid of 24 theme cards (`step_27_shot_1.png`)
                        let gap = 10.0;
                        let pill_w = ((ui.available_width() - gap * 3.0) / 4.0).max(120.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(gap);
                            for preset in THEME_PRESETS {
                                let selected = state.theme_id == preset.id;
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::new(pill_w, 42.0), Sense::click());
                                let ht = MotionSpec::animate_bool(
                                    ui,
                                    Id::new("th_pill").with(preset.id),
                                    resp.hovered(),
                                    MotionPreset::InteractivePress,
                                );
                                ui.painter().rect_filled(
                                    r,
                                    RadiusToken::Md.corner(),
                                    if selected {
                                        blend(colors.bg_elevated, preset.accent, 0.14)
                                    } else {
                                        blend(colors.bg_elevated, colors.bg_hover, ht)
                                    },
                                );
                                ui.painter().rect_stroke(
                                    r,
                                    RadiusToken::Md.corner(),
                                    Stroke::new(
                                        if selected { 1.5_f32 } else { 1.0_f32 },
                                        if selected {
                                            preset.accent
                                        } else {
                                            BorderKind::Glow.color(colors, ht)
                                        },
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                let orb_c = Pos2::new(r.left() + 20.0, r.center().y);
                                ui.painter().circle_filled(orb_c, 10.0, preset.accent);
                                if selected {
                                    draw_icon(
                                        ui.painter(),
                                        Rect::from_center_size(orb_c, Vec2::splat(13.0)),
                                        Icon::Check,
                                        Color32::WHITE,
                                    );
                                }
                                ui.painter().text(
                                    Pos2::new(r.left() + 38.0, r.center().y),
                                    Align2::LEFT_CENTER,
                                    preset.name,
                                    FontRole::Caption.font_id(),
                                    colors.text_primary,
                                );
                                if resp.clicked() {
                                    state.theme_id = preset.id.to_string();
                                    backend.set_setting("ui_theme_id", preset.id);
                                    backend.cloud_push_prefs_async(state.frontend_sync_prefs());
                                }
                            }
                        });
                    }

                    SettingsTab::Account => {
                        // 1. Yandex Account Card (`step_25_shot_1.png`)
                        card_frame(colors).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (av_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                                ui.painter().circle_filled(
                                    av_r.center(),
                                    22.0,
                                    if state.yandex_authorized {
                                        with_alpha(colors.accent, 34)
                                    } else {
                                        Color32::from_rgba_unmultiplied(252, 63, 29, 28)
                                    },
                                );
                                ui.painter().circle_stroke(
                                    av_r.center(),
                                    22.0,
                                    Stroke::new(
                                        1.0_f32,
                                        if state.yandex_authorized {
                                            with_alpha(colors.accent, 85)
                                        } else {
                                            Color32::from_rgba_unmultiplied(252, 63, 29, 75)
                                        },
                                    ),
                                );
                                draw_icon(
                                    ui.painter(),
                                    av_r.shrink(11.0),
                                    if state.yandex_authorized {
                                        Icon::User
                                    } else {
                                        Icon::LogIn
                                    },
                                    if state.yandex_authorized {
                                        colors.accent
                                    } else {
                                        Color32::from_rgb(252, 63, 29)
                                    },
                                );

                                ui.add_space(6.0);
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        let acc_title = if state.yandex_authorized {
                                            state
                                                .yandex_account_name
                                                .as_deref()
                                                .unwrap_or("Яндекс Плюс")
                                        } else {
                                            "Яндекс ID не подключён"
                                        };
                                        ui.label(
                                            egui::RichText::new(acc_title)
                                                .font(FontId::new(
                                                    15.5,
                                                    egui::FontFamily::Name("bold".into()),
                                                ))
                                                .color(colors.text_primary),
                                        );
                                        if state.yandex_authorized {
                                            let (pill_r, _) = ui.allocate_exact_size(
                                                Vec2::new(78.0, 20.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                pill_r,
                                                CornerRadius::same(10),
                                                with_alpha(colors.accent, 38),
                                            );
                                            ui.painter().text(
                                                pill_r.center(),
                                                Align2::CENTER_CENTER,
                                                "Подключён",
                                                FontId::new(
                                                    10.5,
                                                    egui::FontFamily::Name("semibold".into()),
                                                ),
                                                colors.accent,
                                            );
                                        }
                                    });
                                    let sub = if state.yandex_authorized {
                                        "Доступны поиск, Моя волна, перенос медиатеки и облачная синхронизация"
                                    } else {
                                        "Войдите, чтобы слушать Мою волну, искать треки и перенести плейлисты"
                                    };
                                    ui.label(
                                        egui::RichText::new(sub)
                                            .size(12.0)
                                            .color(colors.text_secondary),
                                    );
                                });
                            });

                            ui.add_space(12.0);
                            ui.horizontal_wrapped(|ui| {
                                if state.yandex_authorized {
                                    let mig_label = if state.yandex_migrating {
                                        "Переносим медиатеку..."
                                    } else if state.yandex_migrated {
                                        "Медиатека уже перенесена"
                                    } else {
                                        "Перенести «Мне нравится» и плейлисты"
                                    };
                                    let mig_icon = if state.yandex_migrated {
                                        Icon::Check
                                    } else {
                                        Icon::Download
                                    };
                                    if settings_pill_btn(
                                        ui,
                                        Id::new("btn_mig_ya"),
                                        mig_label,
                                        Some(mig_icon),
                                        true,
                                        false,
                                        state.yandex_migrating || state.yandex_migrated,
                                        colors,
                                    )
                                    .clicked()
                                        && !state.yandex_migrating
                                        && !state.yandex_migrated
                                    {
                                        state.yandex_migrating = true;
                                        backend.migrate_yandex_library_async();
                                    }

                                    ui.add_space(6.0);
                                    if settings_pill_btn(
                                        ui,
                                        Id::new("btn_logout_ya"),
                                        "Выйти",
                                        Some(Icon::LogOut),
                                        false,
                                        true,
                                        false,
                                        colors,
                                    )
                                    .clicked()
                                    {
                                        backend.logout_yandex();
                                    }
                                } else {
                                    if settings_pill_btn(
                                        ui,
                                        Id::new("btn_login_ya"),
                                        "Войти через Яндекс ID",
                                        Some(Icon::LogIn),
                                        true,
                                        false,
                                        false,
                                        colors,
                                    )
                                    .clicked()
                                    {
                                        let _ = open::that("https://oauth.yandex.ru/authorize?response_type=token&client_id=23cabbbdc6cd418abb4b39c32c41195d");
                                        rst.oauth_input_open = true;
                                    }
                                }
                            });

                            if !state.yandex_authorized && rst.oauth_input_open {
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut state.yandex_token_input)
                                            .password(true)
                                            .hint_text("Вставьте OAuth-токен Яндекс ID...")
                                            .desired_width(320.0),
                                    );
                                    if settings_pill_btn(
                                        ui,
                                        Id::new("btn_save_tok"),
                                        "Подключить",
                                        Some(Icon::Check),
                                        true,
                                        false,
                                        state.yandex_token_input.trim().is_empty(),
                                        colors,
                                    )
                                    .clicked()
                                    {
                                        let tok = state.yandex_token_input.trim().to_string();
                                        state.yandex_token_input.clear();
                                        rst.oauth_input_open = false;
                                        backend.save_yandex_token_async(tok);
                                    }
                                });
                            }
                        });

                        ui.add_space(10.0);

                        // 2. Spotify & SoundCloud Import Card
                        card_frame(colors).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 165.0).max(200.0));
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (sp_r, _) =
                                            ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                                        draw_brand_icon(ui.painter(), sp_r, BrandIcon::Spotify);
                                        let (sc_r, _) = ui.allocate_exact_size(
                                            Vec2::new(22.0, 14.0),
                                            Sense::hover(),
                                        );
                                        draw_brand_icon(ui.painter(), sc_r, BrandIcon::SoundCloud);
                                        ui.label(
                                            egui::RichText::new("Перенос из Spotify и SoundCloud")
                                                .font(FontId::new(
                                                    13.8,
                                                    egui::FontFamily::Name("bold".into()),
                                                ))
                                                .color(colors.text_primary),
                                        );
                                    });
                                    ui.label(
                                        egui::RichText::new(
                                            "Импорт публичных плейлистов, альбомов и отдельных треков с сохранением значка сервиса",
                                        )
                                        .size(12.0)
                                        .color(colors.text_secondary),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if settings_pill_btn(
                                            ui,
                                            Id::new("btn_open_imp"),
                                            "Импортировать",
                                            Some(Icon::Download),
                                            true,
                                            false,
                                            false,
                                            colors,
                                        )
                                        .clicked()
                                        {
                                            state.active_overlay = ActiveOverlay::ImportModal;
                                        }
                                    },
                                );
                            });
                        });

                        ui.add_space(10.0);

                        // 3. Hide AI Tracks Card
                        card_frame(colors).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 60.0).max(200.0));
                                    ui.label(
                                        egui::RichText::new("Скрывать ИИ-треки")
                                            .font(FontId::new(
                                                13.8,
                                                egui::FontFamily::Name("bold".into()),
                                            ))
                                            .color(colors.text_primary),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            "Фильтрует музыку, сгенерированную нейросетями (Suno, Udio, ИИ-каверы и ИИ-слоп) в Моей волне и поиске",
                                        )
                                        .size(12.0)
                                        .color(colors.text_secondary),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (sw_r, sw_resp) = ui.allocate_exact_size(
                                            Vec2::new(42.0, 24.0),
                                            Sense::click(),
                                        );
                                        draw_ui_switch(
                                            ui,
                                            Id::new("hide_ai_sw"),
                                            sw_r,
                                            state.hide_ai_tracks,
                                            colors,
                                        );
                                        if sw_resp.clicked() {
                                            state.hide_ai_tracks = !state.hide_ai_tracks;
                                            backend.set_hide_ai_tracks(state.hide_ai_tracks);
                                            backend.cloud_push_prefs_async(state.frontend_sync_prefs());
                                        }
                                    },
                                );
                            });
                        });

                        ui.add_space(10.0);

                        // 4. Discord Rich Presence Card
                        card_frame(colors).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 60.0).max(200.0));
                                    ui.label(
                                        egui::RichText::new("Discord Rich Presence")
                                            .font(FontId::new(
                                                13.8,
                                                egui::FontFamily::Name("bold".into()),
                                            ))
                                            .color(colors.text_primary),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            "Показывать текущий трек, обложку и прогресс в профиле Discord",
                                        )
                                        .size(12.0)
                                        .color(colors.text_secondary),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let (sw_r, sw_resp) = ui.allocate_exact_size(
                                            Vec2::new(42.0, 24.0),
                                            Sense::click(),
                                        );
                                        draw_ui_switch(
                                            ui,
                                            Id::new("discord_rpc_sw"),
                                            sw_r,
                                            state.discord_rpc_enabled,
                                            colors,
                                        );
                                        if sw_resp.clicked() {
                                            state.discord_rpc_enabled = !state.discord_rpc_enabled;
                                            backend.set_setting(
                                                "discord_rpc_enabled",
                                                if state.discord_rpc_enabled { "1" } else { "0" },
                                            );
                                        }
                                    },
                                );
                            });
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.label(
                                    egui::RichText::new("Статус:")
                                        .size(11.5)
                                        .color(colors.text_secondary),
                                );
                                ui.label(
                                    egui::RichText::new(&state.discord_rpc_status)
                                        .font(FontId::new(
                                            11.5,
                                            egui::FontFamily::Name("bold".into()),
                                        ))
                                        .color(colors.text_primary),
                                );
                            });
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(
                                    "Discord скрывает кнопку «Слушать» от самого владельца аккаунта — её видят и могут нажимать друзья и другие пользователи.",
                                )
                                .size(11.0)
                                .color(colors.text_muted),
                            );
                        });

                        ui.add_space(10.0);

                        // 4b. LAN Sync Card (Wi-Fi / Local Network Transfer)
                        card_frame(colors).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 230.0).max(180.0));
                                    ui.label(
                                        egui::RichText::new("Синхронизация по локальной сети")
                                            .font(FontId::new(
                                                13.8,
                                                egui::FontFamily::Name("bold".into()),
                                            ))
                                            .color(colors.text_primary),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            "Перенос медиатеки, лайков, плейлистов и дизлайков напрямую по Wi-Fi по PIN-коду",
                                        )
                                        .size(12.0)
                                        .color(colors.text_secondary),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if state.lan_host_info.is_some() {
                                            if settings_pill_btn(
                                                ui,
                                                Id::new("btn_lan_stop"),
                                                "Остановить",
                                                Some(Icon::Close),
                                                false,
                                                true,
                                                false,
                                                colors,
                                            )
                                            .clicked()
                                            {
                                                backend.stop_lan_host();
                                                state.lan_host_info = None;
                                            }
                                        } else {
                                            if settings_pill_btn(
                                                ui,
                                                Id::new("btn_lan_host"),
                                                "Раздать",
                                                Some(Icon::Share),
                                                true,
                                                false,
                                                false,
                                                colors,
                                            )
                                            .clicked()
                                            {
                                                let prefs = state.frontend_sync_prefs();
                                                backend.start_lan_host_async(prefs);
                                            }
                                            ui.add_space(6.0);
                                            let scan_lbl = if state.lan_discovering {
                                                "Поиск..."
                                            } else {
                                                "Найти ПК"
                                            };
                                            if settings_pill_btn(
                                                ui,
                                                Id::new("btn_lan_scan"),
                                                scan_lbl,
                                                Some(Icon::RefreshCw),
                                                false,
                                                false,
                                                state.lan_discovering,
                                                colors,
                                            )
                                            .clicked()
                                                && !state.lan_discovering
                                            {
                                                state.lan_discovering = true;
                                                backend.discover_lan_hosts_async();
                                            }
                                        }
                                    },
                                );
                            });

                            if let Some(ref host) = state.lan_host_info {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Хост активен: {}:{}  •  PIN-код: {}",
                                        host.ip, host.port, host.pin
                                    ))
                                    .font(FontId::new(12.5, egui::FontFamily::Name("bold".into())))
                                    .color(colors.accent),
                                );
                            }

                            if !state.lan_devices.is_empty() {
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("PIN:")
                                            .size(12.0)
                                            .color(colors.text_secondary),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut state.lan_pin_input)
                                            .hint_text("0000")
                                            .desired_width(86.0),
                                    );
                                });
                                ui.add_space(6.0);
                                let devs = state.lan_devices.clone();
                                for dev in devs {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} ({}:{})",
                                                dev.name, dev.ip, dev.port
                                            ))
                                            .size(12.0)
                                            .color(colors.text_primary),
                                        );
                                        if settings_pill_btn(
                                            ui,
                                            Id::new("btn_lan_pull").with(&dev.ip),
                                            "Синхронизировать",
                                            Some(Icon::Download),
                                            true,
                                            false,
                                            state.lan_pin_input.trim().len() < 4,
                                            colors,
                                        )
                                        .clicked()
                                            && state.lan_pin_input.trim().len() >= 4
                                        {
                                            backend.pull_lan_sync_async(
                                                dev.ip,
                                                dev.port,
                                                state.lan_pin_input.trim().to_string(),
                                            );
                                        }
                                    });
                                }
                            }
                        });

                        ui.add_space(10.0);

                        // 5. Account Data Reset Card
                        card_frame(colors).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.set_max_width((ui.available_width() - 140.0).max(200.0));
                                    ui.label(
                                        egui::RichText::new("Сброс данных аккаунта")
                                            .font(FontId::new(
                                                13.8,
                                                egui::FontFamily::Name("bold".into()),
                                            ))
                                            .color(colors.text_primary),
                                    );
                                    ui.label(
                                        egui::RichText::new(
                                            "Полная очистка истории, лайков, плейлистов, статистики и облачной синхронизации",
                                        )
                                        .size(12.0)
                                        .color(colors.text_secondary),
                                    );
                                });
                                if !rst.confirm_open {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if settings_pill_btn(
                                                ui,
                                                Id::new("btn_reset_open"),
                                                "Сбросить...",
                                                Some(Icon::RotateCcw),
                                                false,
                                                true,
                                                false,
                                                colors,
                                            )
                                            .clicked()
                                            {
                                                rst.confirm_open = true;
                                            }
                                        },
                                    );
                                }
                            });

                            if rst.confirm_open {
                                ui.add_space(10.0);
                                ui.checkbox(
                                    &mut rst.library,
                                    "История прослушиваний, лайки, плейлисты, статистика и очередь",
                                );
                                ui.checkbox(
                                    &mut rst.prefs,
                                    "Настройки темы, Моей волны, эквалайзера и кроссфейда",
                                );
                                ui.checkbox(
                                    &mut rst.audio_cache,
                                    "Кэш сохранённых аудиофайлов на диске",
                                );
                                if state.yandex_authorized {
                                    ui.checkbox(
                                        &mut rst.logout,
                                        "Также выйти из аккаунта Яндекс ID",
                                    );
                                }
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    if settings_pill_btn(
                                        ui,
                                        Id::new("btn_rst_cancel"),
                                        "Отмена",
                                        None,
                                        false,
                                        false,
                                        false,
                                        colors,
                                    )
                                    .clicked()
                                    {
                                        rst.confirm_open = false;
                                    }
                                    let any = rst.library
                                        || rst.prefs
                                        || rst.audio_cache
                                        || (state.yandex_authorized && rst.logout);
                                    if settings_pill_btn(
                                        ui,
                                        Id::new("btn_rst_confirm"),
                                        "Подтвердить полный сброс",
                                        Some(Icon::RotateCcw),
                                        false,
                                        true,
                                        !any,
                                        colors,
                                    )
                                    .clicked()
                                        && any
                                    {
                                        backend.reset_account_async(ResetAccountOptions {
                                            clear_library_and_history: rst.library,
                                            reset_preferences: rst.prefs,
                                            clear_audio_cache: rst.audio_cache,
                                            logout_yandex: state.yandex_authorized && rst.logout,
                                        });
                                        rst.confirm_open = false;
                                    }
                                });
                            }
                        });

                        ui.add_space(10.0);

                        // 6. Updates Card
                        card_frame(colors).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        egui::RichText::new("Обновления Abyss Music")
                                            .font(FontId::new(
                                                13.8,
                                                egui::FontFamily::Name("bold".into()),
                                            ))
                                            .color(colors.text_primary),
                                    );
                                    let sub = if let Some(ref info) = state.update_info {
                                        if info.has_update {
                                            format!("Доступно обновление: v{}", info.latest_version)
                                        } else {
                                            format!("Установлена последняя версия: v{}", APP_VERSION)
                                        }
                                    } else {
                                        format!("Текущая версия: v{}", APP_VERSION)
                                    };
                                    ui.label(
                                        egui::RichText::new(sub)
                                            .size(12.0)
                                            .color(colors.text_secondary),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if let Some(info) = state
                                            .update_info
                                            .clone()
                                            .filter(|i| i.has_update && i.download_url.is_some())
                                        {
                                            if settings_pill_btn(
                                                ui,
                                                Id::new("btn_inst_upd"),
                                                "Установить",
                                                Some(Icon::Download),
                                                true,
                                                false,
                                                false,
                                                colors,
                                            )
                                            .clicked()
                                            {
                                                if let Some(url) = info.download_url {
                                                    backend.install_update_async(
                                                        url,
                                                        info.latest_version,
                                                    );
                                                }
                                            }
                                            ui.add_space(6.0);
                                        }
                                        let lbl = if state.update_checking {
                                            "Проверяем..."
                                        } else {
                                            "Проверить"
                                        };
                                        if settings_pill_btn(
                                            ui,
                                            Id::new("btn_chk_upd"),
                                            lbl,
                                            Some(Icon::RefreshCw),
                                            false,
                                            false,
                                            state.update_checking,
                                            colors,
                                        )
                                        .clicked()
                                            && !state.update_checking
                                        {
                                            state.update_checking = true;
                                            backend.check_updates_async();
                                        }
                                    },
                                );
                            });
                        });

                        ui.add_space(10.0);

                        // 7. Data Privacy Hint Card + Creators Row
                        card_frame(colors).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (sh_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                draw_icon(ui.painter(), sh_r, Icon::ShieldCheck, colors.accent);
                                ui.label(
                                    egui::RichText::new(
                                        "Политика данных: OAuth-токен Яндекс ID хранится только локально и проверяется сервером для изоляции вашего облачного профиля. Прямой доступ к БД закрыт (RLS). Вы можете удалить все локальные и облачные данные в один клик выше.",
                                    )
                                    .size(11.5)
                                    .color(colors.text_secondary),
                                );
                            });
                        });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let (tg_r, _) =
                                ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                            draw_brand_icon(ui.painter(), tg_r, BrandIcon::Telegram);
                            ui.label(
                                egui::RichText::new("Создатели:")
                                    .size(12.0)
                                    .color(colors.text_secondary),
                            );
                            if ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new("@DX9D3D")
                                            .size(12.0)
                                            .color(colors.accent),
                                    )
                                    .sense(Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                let _ = open::that("https://t.me/DX9D3D");
                            }
                            ui.label(
                                egui::RichText::new("и")
                                    .size(12.0)
                                    .color(colors.text_muted),
                            );
                            if ui
                                .add(
                                    egui::Label::new(
                                        egui::RichText::new("@ArtemkaLipetsk")
                                            .size(12.0)
                                            .color(colors.accent),
                                    )
                                    .sense(Sense::click()),
                                )
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                let _ = open::that("https://t.me/ArtemkaLipetsk");
                            }
                        });
                    }
                });
        });

    ctx.data_mut(|d| d.insert_temp(rst_id, rst));
}
