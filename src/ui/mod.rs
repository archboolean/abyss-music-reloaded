pub mod anim;
pub mod design_system;
pub mod icons;
pub mod images;
pub mod overlays;
pub mod player_bar;
pub mod seasonal;
pub mod shaders;
pub mod sidebar;
pub mod theme;
pub mod titlebar;
pub mod top_search_bar;
pub mod views;
pub mod widgets;

use std::time::Duration;

use crossbeam_channel::Receiver;
use egui::{Color32, CornerRadius, FontId, Id, Key, Pos2, Stroke, ViewportCommand};

use crate::backend::Backend;
use crate::events::BackendEvent;
use crate::state::{ActiveOverlay, AppState};
use crate::ui::design_system::{MotionSpec, ScrollKind};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_seasonal_gpu, ShaderPipeline, SharedShaders};
use crate::ui::theme::{apply_egui_style, load_bundled_fonts, preset_by_id, with_alpha, AbyssColors};

pub struct AbyssApp {
    backend: Backend,
    state: AppState,
    events_rx: Receiver<BackendEvent>,
    images: ImageCache,
    shaders: SharedShaders,
    last_theme_sig: (String, bool),
}

impl AbyssApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        backend: Backend,
        events_rx: Receiver<BackendEvent>,
    ) -> Self {
        load_bundled_fonts(&cc.egui_ctx);
        backend.bus.attach_egui(cc.egui_ctx.clone());

        let shaders = if let Some(gl) = cc.gl.as_ref() {
            ShaderPipeline::new(gl)
        } else {
            ShaderPipeline::empty()
        };

        let state = AppState::new(&backend);
        let preset = preset_by_id(&state.theme_id);
        let colors = AbyssColors::from_preset(preset, state.is_light_theme);
        apply_egui_style(&cc.egui_ctx, &colors);

        let last_theme_sig = (state.theme_id.clone(), state.is_light_theme);

        backend.load_initial_data_async();
        backend.check_updates_async();

        Self {
            backend,
            state,
            events_rx,
            images: ImageCache::new(),
            shaders,
            last_theme_sig,
        }
    }

    fn handle_keyboard_hotkeys(&mut self, ctx: &egui::Context) {
        let wants_kb = ctx.wants_keyboard_input();

        ctx.input(|i| {
            if (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(Key::K) {
                self.state.toggle_overlay(ActiveOverlay::CommandPalette);
                return;
            }

            if i.key_pressed(Key::Escape) {
                if !self.state.active_overlay.is_none() {
                    self.state.close_all_overlays();
                } else if self.state.now_playing_open {
                    self.state.now_playing_open = false;
                }
                return;
            }

            if wants_kb || i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command {
                return;
            }

            if i.key_pressed(Key::Space) {
                self.state.toggle_play_pause(&self.backend);
            } else if i.key_pressed(Key::ArrowRight) && self.state.current_track.is_some() {
                let dur = self
                    .state
                    .current_track
                    .as_ref()
                    .map(|t| t.duration_seconds)
                    .unwrap_or(0);
                let target = self.state.playback.position_sec.saturating_add(5);
                self.backend
                    .seek(if dur > 0 { target.min(dur) } else { target });
            } else if i.key_pressed(Key::ArrowLeft) && self.state.current_track.is_some() {
                self.backend
                    .seek(self.state.playback.position_sec.saturating_sub(5));
            } else if i.key_pressed(Key::M) {
                self.backend.toggle_mute();
            } else if i.key_pressed(Key::L) {
                if let Some(cur) = self.state.current_track.clone() {
                    self.state.toggle_favorite(&cur, &self.backend);
                }
            } else if i.key_pressed(Key::F) && self.state.current_track.is_some() {
                self.state.close_all_overlays();
                self.state.now_playing_open = !self.state.now_playing_open;
            } else if i.key_pressed(Key::E) {
                self.state.toggle_overlay(ActiveOverlay::Equalizer);
            }
        });
    }
}

impl eframe::App for AbyssApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(ev) = self.events_rx.try_recv() {
            match ev {
                BackendEvent::TrayShow => {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                BackendEvent::TrayQuit => {
                    std::process::exit(0);
                }
                other => self.state.handle_event(other, &self.backend),
            }
        }

        self.images.poll_uploads(ctx);
        self.state.tick(&self.backend);
        self.handle_keyboard_hotkeys(ctx);

        let preset = preset_by_id(&self.state.theme_id);
        let colors = AbyssColors::from_preset(preset, self.state.is_light_theme);
        if self.last_theme_sig.0 != self.state.theme_id
            || self.last_theme_sig.1 != self.state.is_light_theme
        {
            apply_egui_style(ctx, &colors);
            self.last_theme_sig = (self.state.theme_id.clone(), self.state.is_light_theme);
        }

        // 1. Exact 34px Minimal Frameless Titlebar (ZERO horizontal separator line!)
        egui::TopBottomPanel::top("abyss_titlebar")
            .exact_height(34.0)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(colors.bg_base))
            .show(ctx, |ui| {
                titlebar::show_titlebar(
                    ui,
                    &mut self.state,
                    &self.backend,
                    &mut self.images,
                    &colors,
                );
            });

        let is_compact = ctx.screen_rect().width() < 780.0;

        // 2. Exact 248px Left Sidebar на широком экране; на узком (<780px) — компактная верхняя и нижняя панели (1:1 со скрином)
        if !is_compact {
            egui::SidePanel::left("abyss_sidebar")
                .exact_width(248.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(colors.bg_sidebar)
                        .inner_margin(egui::Margin::symmetric(12, 8)),
                )
                .show(ctx, |ui| {
                    sidebar::show_sidebar(
                        ui,
                        &mut self.state,
                        &self.backend,
                        &self.shaders,
                        &colors,
                    );
                });

            // Paint ONE single hairline border strictly on the outer right edge of the 248px sidebar
            {
                let screen = ctx.screen_rect();
                let fg = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Background,
                    Id::new("sidebar_outer_divider"),
                ));
                let line_col = if colors.is_light {
                    Color32::from_rgba_unmultiplied(17, 17, 22, 18)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 13)
                };
                fg.line_segment(
                    [
                        Pos2::new(screen.left() + 248.0, screen.top() + 34.0),
                        Pos2::new(screen.left() + 248.0, screen.bottom()),
                    ],
                    Stroke::new(1.0_f32, line_col),
                );
            }
        } else {
            // Компактная нижняя 5-вкладочная панель навигации (Главная | Поиск | Мне нравится | Статистика | Коллекция)
            egui::TopBottomPanel::bottom("abyss_compact_nav")
                .exact_height(56.0)
                .show_separator_line(false)
                .frame(
                    egui::Frame::NONE
                        .fill(colors.bg_sidebar)
                        .stroke(Stroke::new(1.0_f32, colors.border))
                        .inner_margin(egui::Margin::symmetric(8, 6)),
                )
                .show(ctx, |ui| {
                    let tabs = [
                        (crate::state::NavTab::Home, crate::ui::icons::Icon::Home, "Главная"),
                        (crate::state::NavTab::Search, crate::ui::icons::Icon::Search, "Поиск"),
                        (crate::state::NavTab::Favorites, crate::ui::icons::Icon::Heart, "Мне нравится"),
                        (crate::state::NavTab::Stats, crate::ui::icons::Icon::Stats, "Статистика"),
                        (crate::state::NavTab::Library, crate::ui::icons::Icon::Library, "Коллекция"),
                    ];
                    let item_w = ui.available_width() / tabs.len() as f32;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (tab, ic, lbl) in tabs {
                            let active = self.state.active_tab == tab;
                            let (r, resp) = ui.allocate_exact_size(
                                egui::Vec2::new(item_w, 44.0),
                                egui::Sense::click(),
                            );
                            let col = if active { colors.accent } else { colors.text_muted };
                            crate::ui::icons::draw_icon(
                                ui.painter(),
                                egui::Rect::from_center_size(
                                    Pos2::new(r.center().x, r.top() + 14.0),
                                    egui::Vec2::splat(18.0),
                                ),
                                ic,
                                col,
                            );
                            ui.painter().text(
                                Pos2::new(r.center().x, r.bottom() - 8.0),
                                egui::Align2::CENTER_CENTER,
                                lbl,
                                FontId::new(10.0, egui::FontFamily::Name("semibold".into())),
                                col,
                            );
                            if resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.state.navigate(tab, &self.backend);
                            }
                        }
                    });
                });
        }

        // 3. Main Workspace (with TopSearchBar + GPU seasonal.fsh + ScrollKind::Vertical)
        let pad_x = if is_compact { 12 } else { 26 };
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(colors.bg_base)
                    .inner_margin(egui::Margin {
                        left: pad_x,
                        right: pad_x,
                        top: 8,
                        bottom: 0,
                    }),
            )
            .show(ctx, |ui| {
                if is_compact {
                    // Компактная верхняя шапка: ABYSS + быстрые кнопки (Комната / Импорт / EQ / Настройки)
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("ABYSS")
                                .font(FontId::new(18.0, egui::FontFamily::Name("extrabold".into())))
                                .color(colors.accent),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if widgets::icon_button(ui, icons::Icon::Settings, 30.0, colors.text_secondary, colors.bg_elevated, "Настройки").clicked() {
                                self.state.open_overlay(ActiveOverlay::Settings);
                            }
                            if widgets::icon_button(ui, icons::Icon::Sliders, 30.0, colors.text_secondary, colors.bg_elevated, "Эквалайзер").clicked() {
                                self.state.toggle_overlay(ActiveOverlay::Equalizer);
                            }
                            if widgets::icon_button(ui, icons::Icon::Download, 30.0, colors.text_secondary, colors.bg_elevated, "Импорт").clicked() {
                                self.state.open_overlay(ActiveOverlay::ImportModal);
                            }
                            if widgets::icon_button(ui, icons::Icon::Room, 30.0, colors.text_secondary, colors.bg_elevated, "Комната").clicked() {
                                self.state.toggle_overlay(ActiveOverlay::RoomPanel);
                            }
                        });
                    });
                    ui.add_space(6.0);
                }
                let time = ctx.input(|i| i.time) as f32;
                paint_seasonal_gpu(
                    ui.painter(),
                    ui.max_rect(),
                    &self.shaders,
                    &self.state.theme_id,
                    time,
                );

                // Persistent TopSearchBar (Search pill + Room btn + Light/Dark Moon btn)
                top_search_bar::show_top_search_bar(
                    ui,
                    &mut self.state,
                    &self.backend,
                    &self.shaders,
                    &colors,
                );
                ui.add_space(16.0);

                ScrollKind::Vertical
                    .area("main_content_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // Smooth MotionPreset::FadeUp view transition on tab switch
                        let elapsed = self.state.tab_changed_at.elapsed().as_secs_f32();
                        let t = MotionSpec::ease_standard((elapsed / MotionSpec::BASE_SEC).clamp(0.0, 1.0));
                        let slide_y = (1.0 - t) * 10.0;
                        if slide_y > 0.1 {
                            ui.add_space(slide_y);
                        }

                        views::show_active_view(
                            ui,
                            &mut self.state,
                            &self.backend,
                            &mut self.images,
                            &self.shaders,
                            &colors,
                        );
                        // Bottom breathing room so content scrolls cleanly behind the floating glass dock!
                        ui.add_space(112.0);
                    });
            });

        // 4. Floating Glass Player Dock (.player-dock rendered via glass_surface.fsh!)
        player_bar::show_floating_player_dock(
            ctx,
            &mut self.state,
            &self.backend,
            &mut self.images,
            &self.shaders,
            &colors,
        );

        // 5. Overlays, Drawers, Modals & Toasts
        overlays::show_all_overlays(
            ctx,
            &mut self.state,
            &self.backend,
            &mut self.images,
            &self.shaders,
            &colors,
        );
        widgets::paint_toasts(ctx, &self.state, &colors);

        // 6. True Tone Night Mode filter
        if self.state.is_night_mode {
            let screen = ctx.screen_rect();
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                Id::new("night_mode_filter"),
            ))
            .rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(255, 168, 76, 22),
            );
        }

        // 7. Smooth fade-out Splash Screen
        if self.state.is_ready && self.state.splash_alpha > 0.0 {
            let dt = ctx.input(|i| i.stable_dt).min(0.05);
            self.state.splash_alpha = (self.state.splash_alpha - dt * 3.8).max(0.0);
        }
        if self.state.splash_alpha > 0.01 {
            let screen = ctx.screen_rect();
            let a = (255.0 * self.state.splash_alpha) as u8;
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                Id::new("splash_screen"),
            ));
            painter.rect_filled(screen, CornerRadius::ZERO, with_alpha(colors.bg_base, a));
            painter.text(
                Pos2::new(screen.center().x, screen.center().y - 12.0),
                egui::Align2::CENTER_CENTER,
                "ABYSS MUSIC",
                FontId::new(28.0, egui::FontFamily::Name("bold".into())),
                with_alpha(colors.accent, a),
            );
            painter.text(
                Pos2::new(screen.center().x, screen.center().y + 20.0),
                egui::Align2::CENTER_CENTER,
                &self.state.splash_status,
                FontId::proportional(13.0),
                with_alpha(colors.text_secondary, a),
            );
            ctx.request_repaint();
        }

        // 8. Плавный VSync-синхронизированный цикл: при активном воспроизведении или анимациях
        // запрашиваем следующий VSync-кадр напрямую (без 16ms sleep, который резал FPS вдвое!)
        let is_seasonal = matches!(
            self.state.theme_id.as_str(),
            "winter" | "spring" | "summer" | "autumn"
        );
        let tab_animating = self.state.tab_changed_at.elapsed().as_secs_f32() < MotionSpec::BASE_SEC + 0.05;
        if self.state.playback.is_playing
            || self.state.now_playing_open
            || !self.state.active_overlay.is_none()
            || self.state.splash_alpha > 0.01
            || tab_animating
            || is_seasonal
            || !self.state.toasts.is_empty()
            || self.state.wave_loading
            || self.state.lyrics_loading
            || self.state.room_loading
        {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}
