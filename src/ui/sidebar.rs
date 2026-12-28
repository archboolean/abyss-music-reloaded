use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{ActiveOverlay, AppState, NavTab, SettingsTab};
use crate::ui::design_system::{BorderKind, MotionPreset, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::{draw_brand_icon, draw_icon, BrandIcon, Icon};
use crate::ui::shaders::{paint_glass_surface, SharedShaders};
use crate::ui::theme::{blend, cover_gradient_colors, with_alpha, AbyssColors};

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
        ui.painter()
            .rect_filled(rect, RadiusToken::Sm.corner(), bg);
        ui.painter().rect_stroke(
            rect,
            RadiusToken::Sm.corner(),
            Stroke::new(1.0_f32, colors.border),
            egui::StrokeKind::Inside,
        );
    } else if hover_t > 0.01 {
        let bg = with_alpha(colors.bg_hover, (colors.bg_hover.a() as f32 * hover_t * 1.3) as u8);
        ui.painter()
            .rect_filled(rect, RadiusToken::Sm.corner(), bg);
    }

    let fg = if active {
        colors.text_primary
    } else {
        blend(colors.text_secondary, colors.text_primary, hover_t)
    };
    let ic_col = if active { colors.accent } else { fg };

    let ir = Rect::from_center_size(Pos2::new(rect.left() + 20.0, rect.center().y), Vec2::splat(16.0));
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
            .rect_filled(pill_r, CornerRadius::same(9), with_alpha(colors.accent, 36));
        ui.painter().text(
            pill_r.center(),
            Align2::CENTER_CENTER,
            b,
            FontId::proportional(11.0),
            colors.accent,
        );
    }

    resp.clicked()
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

    // ── .brand-block (GPU glass_surface shader + shimmering ABYSS / MUSIC) ──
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
        Color32::TRANSPARENT,
        colors.accent,
        brand_h,
    );

    let time = ui.ctx().input(|i| i.time) as f32;
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));

    // Smooth animated gradient shimmer flowing across "ABYSS" (accent -> accent2 -> highlight -> accent)
    let mut job = egui::text::LayoutJob::default();
    let title_font = FontId::new(26.0, egui::FontFamily::Name("extrabold".into()));
    let highlight = blend(colors.accent2, Color32::WHITE, 0.38);
    let phase = (time / 4.0).rem_euclid(1.0);
    let chars = ["A", "B", "Y", "S", "S"];
    let n = chars.len() as f32;
    for (idx, ch) in chars.iter().enumerate() {
        let u = ((idx as f32 / n) * 0.85 - phase).rem_euclid(1.0);
        let col = if u < 0.35 {
            blend(colors.accent, colors.accent2, u / 0.35)
        } else if u < 0.65 {
            blend(colors.accent2, highlight, (u - 0.35) / 0.30)
        } else {
            blend(highlight, colors.accent, (u - 0.65) / 0.35)
        };
        job.append(
            ch,
            if idx > 0 { 1.5 } else { 0.0 },
            egui::TextFormat {
                font_id: title_font.clone(),
                color: col,
                ..Default::default()
            },
        );
    }
    let title_galley = ui.painter().layout_job(job);
    let title_pos = Pos2::new(
        brand_r.center().x - title_galley.size().x * 0.5,
        brand_r.top() + 24.0 - title_galley.size().y * 0.5,
    );
    ui.painter().galley(title_pos, title_galley, colors.accent);
    ui.painter().text(
        Pos2::new(brand_r.center().x, brand_r.top() + 48.0),
        Align2::CENTER_CENTER,
        "M U S I C",
        FontId::new(10.0, egui::FontFamily::Name("semibold".into())),
        colors.text_muted,
    );
    if brand_resp.on_hover_text("На главную").clicked() {
        state.navigate(NavTab::Home, backend);
    }

    ui.add_space(14.0);

    // ── Primary Navigation (.nav-list) ──────────────────────────────────────
    if nav_pill(ui, "home", Icon::Home, "Главная", state.active_tab == NavTab::Home, None, colors) {
        state.navigate(NavTab::Home, backend);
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
    if nav_pill(ui, "stats", Icon::Stats, "Статистика", state.active_tab == NavTab::Stats, None, colors) {
        state.navigate(NavTab::Stats, backend);
    }

    let room_badge = state
        .room_snapshot
        .as_ref()
        .map(|s| format!("{}", s.members.len()));
    if nav_pill(
        ui,
        "room",
        Icon::Room,
        "Комната",
        state.active_overlay.is_room(),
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
        [Pos2::new(div_r.left() + 10.0, div_r.center().y), Pos2::new(div_r.right() - 10.0, div_r.center().y)],
        Stroke::new(1.0_f32, colors.border),
    );
    ui.add_space(4.0);

    if nav_pill(
        ui,
        "settings",
        Icon::Settings,
        "Настройки",
        state.active_overlay.is_settings(),
        None,
        colors,
    ) {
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
                if resp1.hovered() { colors.text_primary } else { colors.text_muted },
            );
            if resp1.on_hover_text("Создать плейлист").clicked() {
                let id = format!("pl-{}", crate::backend::db::now_unix_ms());
                let name = format!("Плейлист #{}", state.playlists.len() + 1);
                if let Ok(pl) = backend.create_playlist(&id, &name) {
                    state.playlists.push(pl.clone());
                    state.navigate(NavTab::Playlist(pl.id), backend);
                    state.push_toast(ToastKind::Success, format!("Создан плейлист «{}»", name));
                }
            }

            // Scan local folder
            let (r2, resp2) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            draw_icon(
                ui.painter(),
                r2.shrink(5.0),
                Icon::Folder,
                if resp2.hovered() { colors.text_primary } else { colors.text_muted },
            );
            if resp2.on_hover_text("Добавить папку с музыкой").clicked() {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_title("Выберите папку с музыкой")
                    .pick_folder()
                {
                    backend.scan_folder_async(folder.to_string_lossy().to_string());
                }
            }

            // Import external playlists (Spotify / SoundCloud) — 3rd icon matching `step_17_shot_1.png`!
            let (r3, resp3) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
            draw_icon(
                ui.painter(),
                r3.shrink(5.0),
                Icon::Download,
                if resp3.hovered() { colors.text_primary } else { colors.text_muted },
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

    // User Playlists (ScrollKind::VerticalClean — hidden scrollbar, bottom margin for floating dock + TG footer!)
    let avail_h = (ui.available_height() - 138.0).max(60.0);
    ScrollKind::VerticalClean
        .area("sidebar_playlists")
        .max_height(avail_h)
        .show(ui, |ui| {
            let playlists = state.playlists.clone();
            for pl in playlists {
                let is_active = state.active_tab == NavTab::Playlist(pl.id.clone());
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("pl_row").with(&pl.id),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                if is_active {
                    ui.painter().rect_filled(rect, RadiusToken::Sm.corner(), colors.bg_elevated);
                    ui.painter().rect_stroke(
                        rect,
                        RadiusToken::Sm.corner(),
                        Stroke::new(1.0_f32, colors.border_hover),
                        egui::StrokeKind::Inside,
                    );
                } else if ht > 0.01 {
                    ui.painter().rect_filled(
                        rect,
                        RadiusToken::Sm.corner(),
                        with_alpha(colors.bg_hover, (colors.bg_hover.a() as f32 * ht * 1.3) as u8),
                    );
                }

                // 32x32 rounded-lg cover tile matching screenshot!
                let (c1, _) = cover_gradient_colors(&pl.name);
                let cov_r = Rect::from_min_size(Pos2::new(rect.left() + 6.0, rect.top() + 6.0), Vec2::splat(32.0));
                ui.painter().rect_filled(cov_r, CornerRadius::same(8), c1);
                draw_icon(ui.painter(), cov_r.shrink(8.0), Icon::Music, with_alpha(Color32::WHITE, 190));

                // Чистая обрезка с многоточием, как в старой версии (`Плейлист дня (23 ...`)
                let clip_r = Rect::from_min_max(
                    Pos2::new(rect.left() + 48.0, rect.top()),
                    Pos2::new(rect.right() - 8.0, rect.bottom()),
                );
                let display_name = if pl.name.chars().count() > 17 {
                    let prefix: String = pl.name.chars().take(16).collect();
                    format!("{}...", prefix.trim_end())
                } else {
                    pl.name.clone()
                };
                ui.painter().with_clip_rect(clip_r).text(
                    Pos2::new(clip_r.left(), rect.center().y),
                    Align2::LEFT_CENTER,
                    &display_name,
                    FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
                    if is_active { colors.text_primary } else { colors.text_secondary },
                );

                if resp.clicked() {
                    state.navigate(NavTab::Playlist(pl.id.clone()), backend);
                }
            }
        });

    // Bottom Telegram credits pinned above floating dock (exact match!)
    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        ui.add_space(92.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            let (tg_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
            draw_brand_icon(ui.painter(), tg_r, BrandIcon::Telegram);
            ui.label(
                egui::RichText::new("@DX9D3D и @ArtemkaLipetsk")
                    .size(11.0)
                    .color(colors.text_muted),
            );
        });
    });
}
