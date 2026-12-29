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

use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Key, Pos2, Rect, Sense, Stroke, Vec2,
    ViewportBuilder, ViewportCommand, ViewportId,
};

use crate::backend::Backend;
use crate::events::BackendEvent;
use crate::state::{ActiveOverlay, AppState};
use crate::ui::design_system::{FontRole, MotionSpec, ScrollKind};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_seasonal_gpu, ShaderPipeline, SharedShaders};
use crate::ui::theme::{
    apply_egui_style, blend, load_bundled_fonts, preset_by_id, with_alpha, AbyssColors,
};

pub struct AbyssApp {
    backend: Backend,
    state: AppState,
    events_rx: Receiver<BackendEvent>,
    images: ImageCache,
    shaders: SharedShaders,
    last_theme_sig: (String, bool),
    tray_menu_pos: Option<Pos2>,
    tray_menu_opened_at: Instant,
    window_hidden: bool,
    allow_quit: bool,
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
            tray_menu_pos: None,
            tray_menu_opened_at: Instant::now(),
            window_hidden: false,
            allow_quit: false,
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

    fn show_custom_tray_popup(&mut self, ctx: &egui::Context, colors: &AbyssColors) {
        let Some(anchor) = self.tray_menu_pos else {
            return;
        };

        let popup_size = Vec2::new(258.0, 214.0);
        let ppp = ctx.pixels_per_point().max(1.0);
        let logical_x = (anchor.x / ppp - popup_size.x * 0.5).max(8.0);
        let logical_y = (anchor.y / ppp - popup_size.y - 12.0).max(8.0);

        let vp_id = ViewportId::from_hash_of("abyss_custom_tray_menu");
        let builder = ViewportBuilder::default()
            .with_title("Abyss Tray")
            .with_inner_size(popup_size)
            .with_position(Pos2::new(logical_x, logical_y))
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false);

        let mut close_popup = false;
        let mut do_show = false;
        let mut do_quit = false;
        let mut do_wave = false;
        let mut do_prev = false;
        let mut do_toggle = false;
        let mut do_next = false;

        let track_title = self
            .state
            .current_track
            .as_ref()
            .map(|t| t.title.clone())
            .unwrap_or_else(|| "Трек не выбран".to_string());
        let track_artist = self
            .state
            .current_track
            .as_ref()
            .map(|t| t.artist.clone())
            .unwrap_or_else(|| "Abyss Music Reloaded".to_string());
        let is_playing = self.state.playback.is_playing;
        let opened_recently = self.tray_menu_opened_at.elapsed() < Duration::from_millis(450);

        ctx.show_viewport_immediate(vp_id, builder, |vctx, _class| {
            // Auto-dismiss when clicking outside the custom tray menu
            if !opened_recently && !vctx.input(|i| i.focused) {
                close_popup = true;
            }
            if vctx.input(|i| i.key_pressed(Key::Escape)) {
                close_popup = true;
            }

            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(colors.bg_surface)
                        .stroke(Stroke::new(1.0_f32, colors.border_hover))
                        .inner_margin(egui::Margin::same(12)),
                )
                .show(vctx, |ui| {
                    // Header: ABYSS MUSIC + live track
                    ui.label(
                        egui::RichText::new("ABYSS MUSIC")
                            .font(FontId::new(10.5, egui::FontFamily::Name("extrabold".into())))
                            .color(colors.accent),
                    );
                    ui.add_space(2.0);
                    let clip_r = Rect::from_min_size(ui.cursor().min, Vec2::new(230.0, 34.0));
                    let _ = ui.allocate_exact_size(Vec2::new(230.0, 34.0), Sense::hover());
                    let p = ui.painter().with_clip_rect(clip_r);
                    p.text(
                        Pos2::new(clip_r.left(), clip_r.top() + 9.0),
                        Align2::LEFT_CENTER,
                        &track_title,
                        FontRole::Card.font_id(),
                        colors.text_primary,
                    );
                    p.text(
                        Pos2::new(clip_r.left(), clip_r.top() + 26.0),
                        Align2::LEFT_CENTER,
                        &track_artist,
                        FontRole::Micro.font_id(),
                        colors.text_muted,
                    );

                    ui.add_space(6.0);

                    // Compact Transport Strip
                    let (tr_r, _) =
                        ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::hover());
                    ui.painter()
                        .rect_filled(tr_r, CornerRadius::same(10), colors.bg_elevated);
                    let cx = tr_r.center().x;
                    let cy = tr_r.center().y;

                    let prev_r = Rect::from_center_size(Pos2::new(cx - 46.0, cy), Vec2::splat(28.0));
                    let prev_resp = ui.interact(prev_r, Id::new("tray_prev"), Sense::click());
                    draw_icon(
                        ui.painter(),
                        prev_r.shrink(6.0),
                        Icon::Prev,
                        if prev_resp.hovered() {
                            colors.text_primary
                        } else {
                            colors.text_secondary
                        },
                    );
                    if prev_resp.clicked() {
                        do_prev = true;
                    }

                    let play_r = Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(28.0));
                    let play_resp = ui.interact(play_r, Id::new("tray_play"), Sense::click());
                    ui.painter().circle_filled(play_r.center(), 13.0, colors.accent);
                    draw_icon(
                        ui.painter(),
                        play_r.shrink(7.0),
                        if is_playing { Icon::Pause } else { Icon::Play },
                        colors.accent_on,
                    );
                    if play_resp.clicked() {
                        do_toggle = true;
                    }

                    let next_r = Rect::from_center_size(Pos2::new(cx + 46.0, cy), Vec2::splat(28.0));
                    let next_resp = ui.interact(next_r, Id::new("tray_next"), Sense::click());
                    draw_icon(
                        ui.painter(),
                        next_r.shrink(6.0),
                        Icon::Next,
                        if next_resp.hovered() {
                            colors.text_primary
                        } else {
                            colors.text_secondary
                        },
                    );
                    if next_resp.clicked() {
                        do_next = true;
                    }

                    ui.add_space(8.0);

                    if tray_menu_row(ui, "tray_open", Icon::Home, "Открыть Abyss Music", false, colors) {
                        do_show = true;
                        close_popup = true;
                    }
                    if tray_menu_row(ui, "tray_wave", Icon::Wave, "Моя волна", false, colors) {
                        do_wave = true;
                        close_popup = true;
                    }
                    if tray_menu_row(ui, "tray_quit", Icon::LogOut, "Выход", true, colors) {
                        do_quit = true;
                        close_popup = true;
                    }
                });
        });

        if do_prev {
            self.state.play_prev(&self.backend);
        }
        if do_toggle {
            self.state.toggle_play_pause(&self.backend);
        }
        if do_next {
            self.state.play_next(false, &self.backend);
        }
        if do_wave {
            self.state.start_wave(false, &self.backend);
        }
        if do_show {
            self.window_hidden = false;
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if do_quit {
            self.allow_quit = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if close_popup {
            self.tray_menu_pos = None;
        }
    }
}

fn tray_menu_row(
    ui: &mut egui::Ui,
    id: &str,
    icon: Icon,
    label: &str,
    danger: bool,
    colors: &AbyssColors,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 30.0), Sense::click());
    if resp.hovered() {
        let hover_bg = if danger {
            with_alpha(colors.danger, 36)
        } else {
            blend(colors.bg_elevated, colors.accent, 0.14)
        };
        ui.painter().rect_filled(r, CornerRadius::same(7), hover_bg);
    }
    let fg = if danger {
        colors.danger
    } else if resp.hovered() {
        colors.text_primary
    } else {
        colors.text_secondary
    };
    draw_icon(
        ui.painter(),
        Rect::from_center_size(Pos2::new(r.left() + 16.0, r.center().y), Vec2::splat(14.5)),
        icon,
        fg,
    );
    ui.painter().text(
        Pos2::new(r.left() + 32.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.5, egui::FontFamily::Name("semibold".into())),
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

impl eframe::App for AbyssApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Intercept OS close (Alt+F4 / taskbar close) -> minimize to tray unless Quit was chosen
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_quit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.window_hidden = true;
        }

        while let Ok(ev) = self.events_rx.try_recv() {
            match ev {
                BackendEvent::TrayShow => {
                    self.tray_menu_pos = None;
                    self.window_hidden = false;
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                BackendEvent::TrayToggleMenu { x, y } => {
                    if self.tray_menu_pos.is_some() {
                        self.tray_menu_pos = None;
                    } else {
                        self.tray_menu_pos = Some(Pos2::new(x, y));
                        self.tray_menu_opened_at = Instant::now();
                    }
                }
                BackendEvent::TrayQuit => {
                    self.tray_menu_pos = None;
                    self.allow_quit = true;
                    ctx.send_viewport_cmd(ViewportCommand::Close);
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

        // Custom Abyss dark tray popup (rendered as independent viewport above taskbar!)
        self.show_custom_tray_popup(ctx, &colors);

        // 1. Exact 34px Minimal Frameless Titlebar (ALWAYS visible above Lyrics & Modals!)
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

        // 2. Exact 248px Left Sidebar (ZERO egui separator — ONE crisp outer 1px line at x=248!)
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

        // 3. Main Workspace (with TopSearchBar + ScrollKind::Vertical)
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(colors.bg_base)
                    .inner_margin(egui::Margin {
                        left: 26,
                        right: 26,
                        top: 8,
                        bottom: 0,
                    }),
            )
            .show(ctx, |ui| {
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
                        let t = MotionSpec::ease_standard(
                            (elapsed / MotionSpec::BASE_SEC).clamp(0.0, 1.0),
                        );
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
                        ui.add_space(112.0);
                    });
            });

        // 3b. Full-window GPU Seasonal Effects overlay (non-interactive, below modals & dock)
        let is_seasonal = matches!(
            self.state.theme_id.as_str(),
            "winter" | "spring" | "summer" | "autumn"
        );
        if is_seasonal && !self.state.now_playing_open {
            let screen = ctx.screen_rect();
            let s_rect = Rect::from_min_max(
                Pos2::new(screen.left(), screen.top() + 34.0),
                screen.max,
            );
            let time = ctx.input(|i| i.time) as f32;
            let sp = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                Id::new("seasonal_gpu_layer"),
            ));
            paint_seasonal_gpu(
                &sp,
                s_rect,
                &self.shaders,
                &self.state.theme_id,
                time,
                self.state.is_light_theme,
            );
        }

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
                Align2::CENTER_CENTER,
                "ABYSS MUSIC",
                FontId::new(28.0, egui::FontFamily::Name("bold".into())),
                with_alpha(colors.accent, a),
            );
            painter.text(
                Pos2::new(screen.center().x, screen.center().y + 20.0),
                Align2::CENTER_CENTER,
                &self.state.splash_status,
                FontId::proportional(13.0),
                with_alpha(colors.text_secondary, a),
            );
            ctx.request_repaint();
        }

        // 8. Smart adaptive repaint scheduler (60 FPS when active/playing/seasonal, ultra-low CPU when idle!)
        let needs_high_fps = !self.window_hidden
            && (self.state.playback.is_playing
                || is_seasonal
                || self.state.splash_alpha > 0.01
                || self.state.tab_changed_at.elapsed().as_millis() < 350
                || self.state.is_loading_stream
                || self.state.wave_loading
                || self.state.is_searching
                || self.tray_menu_pos.is_some());

        if needs_high_fps {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if self.window_hidden {
            ctx.request_repaint_after(Duration::from_millis(400));
        } else {
            ctx.request_repaint_after(Duration::from_millis(180));
        }
    }
}
