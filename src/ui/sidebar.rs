use egui::{
    text::LayoutJob, Align, Align2, Color32, CornerRadius, FontId, Id, Key, Layout, Painter, Pos2,
    Rect, Sense, Stroke, TextFormat, Ui, Vec2,
};

use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{ActiveOverlay, AppState, NavTab, SettingsTab};
use crate::ui::design_system::{
    font_extrabold, font_semibold, BorderKind, MotionPreset, MotionSpec, RadiusToken, ScrollKind,
};
use crate::ui::icons::{draw_brand_icon, draw_icon, BrandIcon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, cover_gradient_colors, with_alpha, AbyssColors};

fn format_account_short(name: Option<&str>) -> String {
    let Some(raw) = name.map(str::trim).filter(|s| !s.is_empty()) else {
        return "Яндекс Плюс".to_string();
    };
    let mut parts = raw.split_whitespace();
    if let (Some(first), Some(second)) = (parts.next(), parts.next()) {
        if let Some(ch) = second.chars().next() {
            return format!("{} {}.", first, ch.to_uppercase());
        }
    }
    raw.to_string()
}

/// Crisp vector Lucide Pencil glyph for playlist hover rename action
fn draw_pencil_glyph(painter: &Painter, rect: Rect, color: Color32) {
    let s = Stroke::new(1.5_f32, color);
    let l = rect.left();
    let t = rect.top();
    let w = rect.width();
    let h = rect.height();
    let pt = |nx: f32, ny: f32| Pos2::new(l + nx * w, t + ny * h);

    // Tilted pen barrel + tip triangle
    let p_tip = pt(0.14, 0.86);
    let p_bl = pt(0.19, 0.66);
    let p_tl = pt(0.68, 0.17);
    let p_tr = pt(0.83, 0.32);
    let p_br = pt(0.34, 0.81);

    painter.line_segment([p_tip, p_bl], s);
    painter.line_segment([p_bl, p_tl], s);
    painter.line_segment([p_tl, p_tr], s);
    painter.line_segment([p_tr, p_br], s);
    painter.line_segment([p_br, p_tip], s);
    // Collar line near eraser
    painter.line_segment([pt(0.58, 0.27), pt(0.73, 0.42)], s);
}

/// Traveling shimmer LayoutJob for `ABYSS` brand title (strictly static when `hover_amount == 0.0`, glows ONLY on hover!)
pub fn build_abyss_shimmer_job(
    font_id: FontId,
    time: f32,
    hover_amount: f32,
    colors: &AbyssColors,
) -> LayoutJob {
    const LETTERS: [&str; 5] = ["A", "B", "Y", "S", "S"];
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    let base = if colors.is_light {
        colors.text_primary
    } else {
        blend(colors.accent, colors.text_primary, 0.35)
    };
    let highlight = if colors.is_light {
        colors.accent
    } else {
        Color32::WHITE
    };

    let h = hover_amount.clamp(0.0, 1.0);
    let wave_pos = (time * 1.65).rem_euclid(4.2) - 0.8;
    for (i, letter) in LETTERS.iter().enumerate() {
        let col = if h > 0.005 {
            let dist = (i as f32 * 0.55 - wave_pos).abs();
            let glow = (1.0 - (dist / 0.95).clamp(0.0, 1.0)).powi(2) * h;
            blend(base, highlight, glow * 0.72)
        } else {
            base
        };
        job.append(
            letter,
            0.0,
            TextFormat {
                font_id: font_id.clone(),
                color: col,
                ..Default::default()
            },
        );
    }
    job
}

fn nav_pill(
    ui: &mut Ui,
    id_salt: &str,
    icon: Icon,
    label: &str,
    active: bool,
    badge: Option<&str>,
    colors: &AbyssColors,
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 38.0), Sense::click());
    let hover_t = MotionSpec::animate_bool(
        ui,
        Id::new("nav_pill").with(id_salt),
        resp.hovered(),
        MotionPreset::InteractivePress,
    );

    if active {
        let bg = if colors.is_light {
            Color32::from_rgba_unmultiplied(255, 255, 255, 225)
        } else {
            colors.bg_elevated
        };
        ui.painter().rect_filled(rect, RadiusToken::Sm.corner(), bg);
        ui.painter().rect_stroke(
            rect,
            RadiusToken::Sm.corner(),
            Stroke::new(1.0_f32, colors.border),
            egui::StrokeKind::Inside,
        );
    } else if hover_t > 0.01 {
        let bg = with_alpha(
            colors.bg_hover,
            (colors.bg_hover.a() as f32 * hover_t * 1.3).min(255.0) as u8,
        );
        ui.painter().rect_filled(rect, RadiusToken::Sm.corner(), bg);
    }

    let fg = if active {
        colors.text_primary
    } else {
        blend(colors.text_secondary, colors.text_primary, hover_t)
    };
    let ic_col = if active { colors.accent } else { fg };

    let ir = Rect::from_center_size(
        Pos2::new(rect.left() + 20.0, rect.center().y),
        Vec2::splat(16.0),
    );
    draw_icon(ui.painter(), ir, icon, ic_col);

    ui.painter().text(
        Pos2::new(rect.left() + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(
            13.5,
            if active {
                egui::FontFamily::Name("semibold".into())
            } else {
                egui::FontFamily::Proportional
            },
        ),
        fg,
    );

    if let Some(b) = badge {
        let pill_r = Rect::from_center_size(
            Pos2::new(rect.right() - 18.0, rect.center().y),
            Vec2::new(24.0, 18.0),
        );
        ui.painter()
            .rect_filled(pill_r, CornerRadius::same(9), with_alpha(colors.accent, 38));
        ui.painter().text(
            pill_r.center(),
            Align2::CENTER_CENTER,
            b,
            FontId::new(11.0, egui::FontFamily::Name("semibold".into())),
            colors.accent,
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Exact 1:1 port of `MobileTopBar` from `src/components/sidebar.tsx`
pub fn show_mobile_top_bar(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let time = ui.ctx().input(|i| i.time) as f32;
    ui.horizontal_centered(|ui| {
        ui.add_space(4.0);

        // ABYSS brand button (static by default; shimmers only on hover)
        let mob_hover_id = Id::new("mob_brand_hover_state");
        let prev_mob_hovered = ui
            .ctx()
            .data(|d| d.get_temp::<bool>(mob_hover_id))
            .unwrap_or(false);
        let mob_h = MotionSpec::animate_bool(
            ui,
            Id::new("mob_brand_hover_anim"),
            prev_mob_hovered,
            MotionPreset::InteractivePress,
        );
        let job = build_abyss_shimmer_job(FontId::new(19.0, font_extrabold()), time, mob_h, colors);
        let galley = ui.fonts(|f| f.layout_job(job));
        let (br_r, br_resp) =
            ui.allocate_exact_size(Vec2::new(galley.size().x + 8.0, 32.0), Sense::click());
        let is_mob_hov = br_resp.hovered();
        if is_mob_hov != prev_mob_hovered {
            ui.ctx().data_mut(|d| d.insert_temp(mob_hover_id, is_mob_hov));
        }
        if is_mob_hov || mob_h > 0.01 {
            ui.ctx().request_repaint();
        }
        ui.painter().galley(
            Pos2::new(br_r.left() + 4.0, br_r.center().y - galley.size().y * 0.5),
            galley,
            Color32::WHITE,
        );
        if br_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("На главную")
            .clicked()
        {
            state.navigate(NavTab::Home, backend);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;

            let mobile_icon_btn = |ui: &mut Ui,
                                   id_salt: &str,
                                   icon: Icon,
                                   active: bool,
                                   badge: Option<usize>,
                                   tip: &str|
             -> bool {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("mob_top_btn").with(id_salt),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                paint_glass_surface(
                    ui.painter(),
                    r,
                    shaders,
                    17.0,
                    if active {
                        blend(colors.bg_surface, colors.accent, 0.20)
                    } else {
                        colors.bg_elevated
                    },
                    if active {
                        BorderKind::Active.color(colors, ht)
                    } else {
                        BorderKind::Glow.color(colors, ht)
                    },
                    colors.specular_top,
                    colors.accent,
                    ht,
                );
                draw_icon(
                    ui.painter(),
                    r.shrink(8.5),
                    icon,
                    if active {
                        colors.accent
                    } else {
                        colors.text_secondary
                    },
                );
                if let Some(cnt) = badge.filter(|&c| c > 0) {
                    let bc = Pos2::new(r.right() - 6.0, r.top() + 7.5);
                    ui.painter().circle_filled(bc, 7.5, colors.accent);
                    ui.painter().text(
                        bc,
                        Align2::CENTER_CENTER,
                        format!("{}", cnt),
                        FontId::new(9.0, egui::FontFamily::Name("bold".into())),
                        colors.accent_on,
                    );
                }
                resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tip)
                    .clicked()
            };

            if mobile_icon_btn(
                ui,
                "settings",
                Icon::Settings,
                state.active_overlay.is_settings(),
                None,
                "Настройки",
            ) {
                state.settings_tab = SettingsTab::Appearance;
                state.toggle_overlay(ActiveOverlay::Settings);
            }

            if mobile_icon_btn(
                ui,
                "eq",
                Icon::Sliders,
                state.active_overlay.is_equalizer(),
                None,
                "Эквалайзер",
            ) {
                state.toggle_overlay(ActiveOverlay::Equalizer);
            }

            if mobile_icon_btn(
                ui,
                "import",
                Icon::Download,
                state.active_overlay.is_import(),
                None,
                "Импорт плейлистов",
            ) {
                state.toggle_overlay(ActiveOverlay::ImportModal);
            }

            let room_count = state.room_snapshot.as_ref().map(|s| s.members.len());
            if mobile_icon_btn(
                ui,
                "room",
                Icon::Room,
                state.active_overlay.is_room() || state.room_snapshot.is_some(),
                room_count,
                "Совместная комната",
            ) {
                state.toggle_overlay(ActiveOverlay::RoomPanel);
            }

            // Account / Login pill chip
            let acc_label = if state.yandex_authorized {
                format_account_short(state.yandex_account_name.as_deref())
            } else {
                "Войти".to_string()
            };
            let acc_font = FontId::new(12.0, egui::FontFamily::Name("semibold".into()));
            let g = ui
                .painter()
                .layout_no_wrap(acc_label.clone(), acc_font.clone(), colors.text_primary);
            let chip_w = (g.size().x + 36.0).clamp(72.0, 156.0);
            let (chip_r, chip_resp) =
                ui.allocate_exact_size(Vec2::new(chip_w, 32.0), Sense::click());
            let chip_h = MotionSpec::animate_bool(
                ui,
                Id::new("mob_acc_chip"),
                chip_resp.hovered(),
                MotionPreset::InteractivePress,
            );
            let chip_bg = if state.yandex_authorized {
                blend(colors.bg_elevated, colors.accent, 0.10 + chip_h * 0.08)
            } else {
                blend(
                    colors.bg_elevated,
                    Color32::from_rgb(252, 63, 29),
                    0.12 + chip_h * 0.08,
                )
            };
            ui.painter()
                .rect_filled(chip_r, CornerRadius::same(16), chip_bg);
            ui.painter().rect_stroke(
                chip_r,
                CornerRadius::same(16),
                Stroke::new(1.0_f32, BorderKind::Glow.color(colors, chip_h)),
                egui::StrokeKind::Inside,
            );
            draw_icon(
                ui.painter(),
                Rect::from_center_size(
                    Pos2::new(chip_r.left() + 14.0, chip_r.center().y),
                    Vec2::splat(13.5),
                ),
                if state.yandex_authorized {
                    Icon::UserCheck
                } else {
                    Icon::LogIn
                },
                if state.yandex_authorized {
                    colors.accent
                } else {
                    Color32::from_rgb(252, 63, 29)
                },
            );
            let txt_clip = Rect::from_min_max(
                Pos2::new(chip_r.left() + 26.0, chip_r.top()),
                Pos2::new(chip_r.right() - 8.0, chip_r.bottom()),
            );
            ui.painter().with_clip_rect(txt_clip).text(
                Pos2::new(txt_clip.left(), chip_r.center().y),
                Align2::LEFT_CENTER,
                &acc_label,
                acc_font,
                colors.text_primary,
            );
            if chip_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Аккаунт Яндекс ID")
                .clicked()
            {
                state.settings_tab = SettingsTab::Account;
                state.open_overlay(ActiveOverlay::Settings);
            }
        });
    });
}

/// Exact 1:1 port of `src/components/sidebar.tsx`
pub fn show_sidebar(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    ui.add_space(6.0);

    // ── .brand-block (GPU glass_surface shader + animated wave shimmer on ABYSS) ──
    let bw = ui.available_width();
    let (brand_r, brand_resp) = ui.allocate_exact_size(Vec2::new(bw, 66.0), Sense::click());
    let brand_h = MotionSpec::animate_bool(
        ui,
        Id::new("sidebar_brand_hover"),
        brand_resp.hovered(),
        MotionPreset::InteractivePress,
    );
    paint_glass_surface(
        ui.painter(),
        brand_r,
        shaders,
        RadiusToken::Md.px(),
        colors.bg_surface,
        BorderKind::Glow.color(colors, brand_h),
        colors.specular_top,
        colors.accent,
        brand_h,
    );

    let time = ui.ctx().input(|i| i.time) as f32;
    if brand_resp.hovered() || brand_h > 0.01 {
        ui.ctx().request_repaint();
    }
    let shimmer_job =
        build_abyss_shimmer_job(FontId::new(26.0, font_extrabold()), time, brand_h, colors);
    let galley = ui.fonts(|f| f.layout_job(shimmer_job));
    ui.painter().galley(
        Pos2::new(
            brand_r.center().x - galley.size().x * 0.5,
            brand_r.top() + 24.0 - galley.size().y * 0.5,
        ),
        galley,
        Color32::WHITE,
    );
    ui.painter().text(
        Pos2::new(brand_r.center().x, brand_r.top() + 48.0),
        Align2::CENTER_CENTER,
        "M U S I C",
        FontId::new(10.0, egui::FontFamily::Name("semibold".into())),
        colors.text_muted,
    );
    if brand_resp
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("На главную")
        .clicked()
    {
        state.navigate(NavTab::Home, backend);
    }

    ui.add_space(14.0);

    // ── Primary Navigation (.nav-list) ──────────────────────────────────────
    if nav_pill(
        ui,
        "home",
        Icon::Home,
        "Главная",
        state.active_tab == NavTab::Home,
        None,
        colors,
    ) {
        state.navigate(NavTab::Home, backend);
    }
    if nav_pill(
        ui,
        "search",
        Icon::Search,
        "Поиск",
        state.active_tab == NavTab::Search,
        None,
        colors,
    ) {
        state.navigate(NavTab::Search, backend);
    }
    if nav_pill(
        ui,
        "favorites",
        Icon::Heart,
        "Мне нравится",
        state.active_tab == NavTab::Favorites,
        None,
        colors,
    ) {
        state.navigate(NavTab::Favorites, backend);
    }
    if nav_pill(
        ui,
        "stats",
        Icon::Stats,
        "Статистика",
        state.active_tab == NavTab::Stats,
        None,
        colors,
    ) {
        state.navigate(NavTab::Stats, backend);
    }

    let room_badge = state
        .room_snapshot
        .as_ref()
        .filter(|s| !s.members.is_empty())
        .map(|s| format!("{}", s.members.len()));
    if nav_pill(
        ui,
        "room",
        Icon::Room,
        "Комната",
        state.active_overlay.is_room() || state.room_snapshot.is_some(),
        room_badge.as_deref(),
        colors,
    ) {
        state.toggle_overlay(ActiveOverlay::RoomPanel);
    }

    if nav_pill(
        ui,
        "import",
        Icon::Download,
        "Импорт плейлистов",
        state.active_overlay.is_import(),
        None,
        colors,
    ) {
        state.toggle_overlay(ActiveOverlay::ImportModal);
    }

    ui.add_space(4.0);
    let (div_r, _) = ui.allocate_exact_size(Vec2::new(bw, 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(div_r.left() + 10.0, div_r.center().y),
            Pos2::new(div_r.right() - 10.0, div_r.center().y),
        ],
        Stroke::new(1.0_f32, colors.border),
    );
    ui.add_space(4.0);

    let settings_clicked = nav_pill(
        ui,
        "settings",
        Icon::Settings,
        "Настройки",
        state.active_overlay.is_settings(),
        None,
        colors,
    );
    if settings_clicked {
        state.settings_tab = SettingsTab::Account;
        state.toggle_overlay(ActiveOverlay::Settings);
    }

    ui.add_space(16.0);

    // ── .collection-section ─────────────────────────────────────────────────
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("Коллекция")
                .font(FontId::new(12.5, egui::FontFamily::Name("semibold".into())))
                .color(colors.text_muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Create playlist (+)
            let (r1, resp1) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            draw_icon(
                ui.painter(),
                r1.shrink(5.0),
                Icon::Plus,
                if resp1.hovered() {
                    colors.text_primary
                } else {
                    colors.text_muted
                },
            );
            if resp1.on_hover_text("Создать плейлист").clicked() {
                let id = format!("pl-{}", crate::backend::db::now_unix_ms());
                let name = format!("Плейлист #{}", state.playlists.len() + 1);
                if let Ok(pl) = backend.create_playlist(&id, &name) {
                    state.playlists.push(pl.clone());
                    state.library_version = state.library_version.wrapping_add(1);
                    state.navigate(NavTab::Playlist(pl.id), backend);
                    state.push_toast(ToastKind::Success, format!("Создан плейлист «{}»", name));
                }
            }

            // Scan local folder (run blocking file picker off the UI thread!)
            let (r2, resp2) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            draw_icon(
                ui.painter(),
                r2.shrink(5.0),
                Icon::Folder,
                if resp2.hovered() {
                    colors.text_primary
                } else {
                    colors.text_muted
                },
            );
            if resp2
                .on_hover_text("Добавить папку с музыкой")
                .clicked()
            {
                let backend_clone = backend.clone();
                std::thread::spawn(move || {
                    if let Some(folder) = rfd::FileDialog::new()
                        .set_title("Выберите папку с музыкой")
                        .pick_folder()
                    {
                        backend_clone.scan_folder_async(folder.to_string_lossy().to_string());
                    }
                });
            }

            // Import external playlists
            let (r3, resp3) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            draw_icon(
                ui.painter(),
                r3.shrink(5.0),
                Icon::Download,
                if resp3.hovered() {
                    colors.text_primary
                } else {
                    colors.text_muted
                },
            );
            if resp3.on_hover_text("Импорт плейлистов").clicked() {
                state.open_overlay(ActiveOverlay::ImportModal);
            }
        });
    });

    ui.add_space(6.0);

    // Local Library ("Моя музыка")
    if nav_pill(
        ui,
        "library",
        Icon::Library,
        "Моя музыка",
        state.active_tab == NavTab::Library,
        None,
        colors,
    ) {
        state.navigate(NavTab::Library, backend);
    }

    ui.add_space(4.0);

    // User Playlists (double-click inline rename + hover Share / Rename / Delete buttons!)
    enum SidebarPlaylistAction {
        Navigate(String),
        StartRename {
            id: String,
            name: String,
        },
        CommitRename {
            id: String,
            old_name: String,
            new_name: String,
        },
        CancelRename,
        Share {
            id: String,
            name: String,
        },
        Delete(String),
    }

    let avail_h = (ui.available_height() - 138.0).max(60.0);
    let focus_tag_id = Id::new("sidebar_rename_focused_pl");
    let focused_pl: Option<String> = ui.ctx().data_mut(|d| d.get_temp(focus_tag_id));
    let mut playlist_action: Option<SidebarPlaylistAction> = None;

    {
        let playlists = &state.playlists;
        let active_tab = &state.active_tab;
        let renaming_id = state.renaming_playlist_id.as_deref();
        let renaming_name = &mut state.renaming_playlist_name;

        ScrollKind::VerticalClean
            .area("sidebar_playlists")
            .max_height(avail_h)
            .show(ui, |ui| {
                for pl in playlists {
                    let is_active = matches!(active_tab, NavTab::Playlist(pid) if pid == &pl.id);
                    let is_editing = renaming_id == Some(pl.id.as_str());

                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 44.0),
                        if is_editing {
                            Sense::hover()
                        } else {
                            Sense::click()
                        },
                    );

                    let pointer_in_row = ui
                        .ctx()
                        .input(|i| i.pointer.hover_pos())
                        .map_or(false, |pos| rect.contains(pos));
                    let ht = MotionSpec::animate_bool(
                        ui,
                        Id::new("pl_row").with(&pl.id),
                        pointer_in_row || is_editing,
                        MotionPreset::InteractivePress,
                    );

                    if is_active || is_editing {
                        ui.painter().rect_filled(
                            rect,
                            RadiusToken::Sm.corner(),
                            colors.bg_elevated,
                        );
                        ui.painter().rect_stroke(
                            rect,
                            RadiusToken::Sm.corner(),
                            Stroke::new(
                                1.0_f32,
                                if is_editing {
                                    colors.accent
                                } else {
                                    colors.border_hover
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                    } else if ht > 0.01 {
                        ui.painter().rect_filled(
                            rect,
                            RadiusToken::Sm.corner(),
                            with_alpha(
                                colors.bg_hover,
                                (colors.bg_hover.a() as f32 * ht * 1.3).min(255.0) as u8,
                            ),
                        );
                    }

                    // 32x32 rounded-lg cover tile
                    let (c1, _) = cover_gradient_colors(&pl.name);
                    let cov_r = Rect::from_min_size(
                        Pos2::new(rect.left() + 6.0, rect.top() + 6.0),
                        Vec2::splat(32.0),
                    );
                    ui.painter()
                        .rect_filled(cov_r, CornerRadius::same(8), c1);
                    draw_icon(
                        ui.painter(),
                        cov_r.shrink(8.0),
                        Icon::Music,
                        with_alpha(Color32::WHITE, 190),
                    );

                    if is_editing {
                        let edit_rect = Rect::from_min_max(
                            Pos2::new(rect.left() + 44.0, rect.center().y - 13.0),
                            Pos2::new(rect.right() - 8.0, rect.center().y + 13.0),
                        );
                        let mut edit_ui = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect));
                        let edit_resp = edit_ui.add_sized(
                            edit_rect.size(),
                            egui::TextEdit::singleline(renaming_name)
                                .font(FontId::new(13.0, font_semibold())),
                        );

                        if focused_pl.as_deref() != Some(pl.id.as_str()) {
                            edit_resp.request_focus();
                            ui.ctx()
                                .data_mut(|d| d.insert_temp(focus_tag_id, pl.id.clone()));
                        }

                        let esc_pressed = ui.input(|i| i.key_pressed(Key::Escape));
                        let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter));

                        if esc_pressed {
                            playlist_action = Some(SidebarPlaylistAction::CancelRename);
                        } else if enter_pressed
                            || (edit_resp.lost_focus()
                                && focused_pl.as_deref() == Some(pl.id.as_str()))
                        {
                            playlist_action = Some(SidebarPlaylistAction::CommitRename {
                                id: pl.id.clone(),
                                old_name: pl.name.clone(),
                                new_name: renaming_name.clone(),
                            });
                        }
                        continue;
                    }

                    // Hover action buttons: Share | Rename | Delete
                    let mut action_consumed = false;
                    let right_reserve = if pointer_in_row { 74.0 } else { 8.0 };

                    if pointer_in_row {
                        let cy = rect.center().y;
                        let del_r = Rect::from_center_size(
                            Pos2::new(rect.right() - 14.0, cy),
                            Vec2::splat(22.0),
                        );
                        let ren_r = Rect::from_center_size(
                            Pos2::new(rect.right() - 37.0, cy),
                            Vec2::splat(22.0),
                        );
                        let shr_r = Rect::from_center_size(
                            Pos2::new(rect.right() - 60.0, cy),
                            Vec2::splat(22.0),
                        );

                        let shr_resp =
                            ui.interact(shr_r, Id::new("pl_shr").with(&pl.id), Sense::click());
                        if shr_resp.hovered() {
                            ui.painter()
                                .rect_filled(shr_r, CornerRadius::same(6), colors.bg_hover);
                        }
                        draw_icon(
                            ui.painter(),
                            shr_r.shrink(4.5),
                            Icon::Share,
                            if shr_resp.hovered() {
                                colors.accent
                            } else {
                                colors.text_secondary
                            },
                        );
                        if shr_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Поделиться ссылкой")
                            .clicked()
                        {
                            action_consumed = true;
                            playlist_action = Some(SidebarPlaylistAction::Share {
                                id: pl.id.clone(),
                                name: pl.name.clone(),
                            });
                        }

                        let ren_resp =
                            ui.interact(ren_r, Id::new("pl_ren").with(&pl.id), Sense::click());
                        if ren_resp.hovered() {
                            ui.painter()
                                .rect_filled(ren_r, CornerRadius::same(6), colors.bg_hover);
                        }
                        draw_pencil_glyph(
                            ui.painter(),
                            ren_r.shrink(4.5),
                            if ren_resp.hovered() {
                                colors.text_primary
                            } else {
                                colors.text_secondary
                            },
                        );
                        if ren_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Переименовать")
                            .clicked()
                        {
                            action_consumed = true;
                            playlist_action = Some(SidebarPlaylistAction::StartRename {
                                id: pl.id.clone(),
                                name: pl.name.clone(),
                            });
                        }

                        let del_resp =
                            ui.interact(del_r, Id::new("pl_del").with(&pl.id), Sense::click());
                        if del_resp.hovered() {
                            ui.painter().rect_filled(
                                del_r,
                                CornerRadius::same(6),
                                with_alpha(colors.danger, 34),
                            );
                        }
                        draw_icon(
                            ui.painter(),
                            del_r.shrink(4.5),
                            Icon::Trash,
                            if del_resp.hovered() {
                                colors.danger
                            } else {
                                colors.text_secondary
                            },
                        );
                        if del_resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Удалить плейлист")
                            .clicked()
                        {
                            action_consumed = true;
                            playlist_action = Some(SidebarPlaylistAction::Delete(pl.id.clone()));
                        }
                    }

                    // Strictly clip playlist title inside sidebar row
                    let clip_r = Rect::from_min_max(
                        Pos2::new(rect.left() + 48.0, rect.top()),
                        Pos2::new(
                            (rect.right() - right_reserve).max(rect.left() + 56.0),
                            rect.bottom(),
                        ),
                    );
                    ui.painter().with_clip_rect(clip_r).text(
                        Pos2::new(clip_r.left(), rect.center().y),
                        Align2::LEFT_CENTER,
                        &pl.name,
                        FontId::new(13.0, font_semibold()),
                        if is_active {
                            colors.text_primary
                        } else {
                            colors.text_secondary
                        },
                    );

                    if !action_consumed {
                        if resp.double_clicked() {
                            playlist_action = Some(SidebarPlaylistAction::StartRename {
                                id: pl.id.clone(),
                                name: pl.name.clone(),
                            });
                        } else if resp.clicked() {
                            playlist_action = Some(SidebarPlaylistAction::Navigate(pl.id.clone()));
                        }
                    }
                }
            });
    }

    if let Some(action) = playlist_action {
        match action {
            SidebarPlaylistAction::Navigate(id) => {
                state.navigate(NavTab::Playlist(id), backend);
            }
            SidebarPlaylistAction::StartRename { id, name } => {
                ui.ctx().data_mut(|d| d.remove::<String>(focus_tag_id));
                state.renaming_playlist_id = Some(id);
                state.renaming_playlist_name = name;
            }
            SidebarPlaylistAction::CommitRename {
                id,
                old_name,
                new_name,
            } => {
                let trimmed = new_name.trim().to_string();
                if !trimmed.is_empty() && trimmed != old_name {
                    if backend.rename_playlist(&id, &trimmed).is_ok() {
                        if let Some(target) = state.playlists.iter_mut().find(|p| p.id == id) {
                            target.name = trimmed;
                        }
                    }
                }
                state.renaming_playlist_id = None;
                state.renaming_playlist_name.clear();
                ui.ctx().data_mut(|d| d.remove::<String>(focus_tag_id));
            }
            SidebarPlaylistAction::CancelRename => {
                state.renaming_playlist_id = None;
                state.renaming_playlist_name.clear();
                ui.ctx().data_mut(|d| d.remove::<String>(focus_tag_id));
            }
            SidebarPlaylistAction::Share { id, name } => {
                let tracks = state
                    .playlist_tracks_cache
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| {
                        let conn = backend.db.lock().unwrap_or_else(|e| e.into_inner());
                        crate::backend::db::get_playlist_tracks(&conn, &id).unwrap_or_default()
                    });
                state.share_playlist_to_clipboard(name, tracks, backend);
            }
            SidebarPlaylistAction::Delete(id) => {
                state.delete_playlist_with_undo(&id, backend);
            }
        }
    }

    // Bottom Telegram credits pinned above floating dock (`@DX9D3D` and `@ArtemkaLipetsk` clickable links!)
    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        ui.add_space(92.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(6.0);
            let (tg_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
            draw_brand_icon(ui.painter(), tg_r, BrandIcon::Telegram);
            ui.add_space(2.0);

            let tg_link = |ui: &mut Ui, handle: &str, url: &str| {
                let font = FontId::proportional(11.0);
                let g = ui
                    .painter()
                    .layout_no_wrap(handle.to_string(), font.clone(), colors.text_muted);
                let (lr, lresp) =
                    ui.allocate_exact_size(Vec2::new(g.size().x, 18.0), Sense::click());
                ui.painter().text(
                    lr.center(),
                    Align2::CENTER_CENTER,
                    handle,
                    font,
                    if lresp.hovered() {
                        colors.accent
                    } else {
                        colors.text_muted
                    },
                );
                if lresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(url)
                    .clicked()
                {
                    let _ = open::that(url);
                }
            };

            tg_link(ui, "@DX9D3D", "https://t.me/DX9D3D");
            ui.label(
                egui::RichText::new("и")
                    .size(11.0)
                    .color(with_alpha(colors.text_muted, 175)),
            );
            tg_link(ui, "@ArtemkaLipetsk", "https://t.me/ArtemkaLipetsk");
        });
    });
}
