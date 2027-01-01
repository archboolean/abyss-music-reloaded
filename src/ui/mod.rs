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
use crate::state::{ActiveOverlay, AppState, NavTab};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{
    paint_glass_surface, paint_seasonal_particles, ShaderPipeline, SharedShaders,
};
use crate::ui::theme::{
    apply_egui_style, blend, load_bundled_fonts, preset_by_id, with_alpha, AbyssColors,
};
use crate::ui::widgets::format_duration;

#[cfg(target_os = "windows")]
pub type TrayIconHandle = Option<tray_icon::TrayIcon>;
#[cfg(not(target_os = "windows"))]
pub type TrayIconHandle = ();

pub struct AbyssApp {
    backend: Backend,
    state: AppState,
    events_rx: Receiver<BackendEvent>,
    images: ImageCache,
    shaders: SharedShaders,
    cached_colors: AbyssColors,
    last_theme_sig: (String, bool),
    #[cfg(target_os = "windows")]
    tray_icon: Option<tray_icon::TrayIcon>,
    root_hwnd: isize,
    hidden_to_tray: bool,
    saved_placement: Option<[u8; 44]>,
    saved_ex_style: isize,
    tray_menu_pos: Option<Pos2>,
    tray_menu_opened_at: Instant,
    tray_menu_closed_at: Option<Instant>,
    tray_menu_focus_sent: bool,
    tray_menu_ever_focused: bool,
    tray_popup_hwnd: isize,
    allow_quit: bool,
    main_scroll_offset_y: f32,
    scroll_to_top_requested: bool,
}

#[cfg(target_os = "windows")]
mod win32_tray {
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: [i32; 4],
        rc_work: [i32; 4],
        dw_flags: u32,
    }

    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOOLWINDOW: isize = 0x0000_0080;
    const WS_EX_APPWINDOW: isize = 0x0004_0000;
    const WS_EX_NOACTIVATE: isize = 0x0800_0000;
    const SWP_NOSIZE: u32 = 0x0001;
    const SWP_NOMOVE: u32 = 0x0002;
    const SWP_NOZORDER: u32 = 0x0004;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const SWP_FRAMECHANGED: u32 = 0x0020;
    const SW_SHOWNORMAL: u32 = 1;
    const SW_SHOWMAXIMIZED: u32 = 3;
    const SW_RESTORE: i32 = 9;
    const WPF_RESTORETOMAXIMIZED: u32 = 0x0002;
    const DWMWA_CLOAK: u32 = 13;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWCP_ROUND: u32 = 2;
    const RDW_INVALIDATE: u32 = 0x0001;
    const RDW_ALLCHILDREN: u32 = 0x0080;
    const RDW_UPDATENOW: u32 = 0x0100;
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    const VK_LBUTTON: i32 = 0x01;
    const VK_RBUTTON: i32 = 0x02;

    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(
            lp_enum_func: unsafe extern "system" fn(isize, isize) -> i32,
            lparam: isize,
        ) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
        fn GetWindowTextW(hwnd: isize, lp_string: *mut u16, n_max_count: i32) -> i32;
        fn GetActiveWindow() -> isize;
        fn GetForegroundWindow() -> isize;
        fn GetWindowPlacement(hwnd: isize, lpwndpl: *mut core::ffi::c_void) -> i32;
        fn SetWindowPlacement(hwnd: isize, lpwndpl: *const core::ffi::c_void) -> i32;
        #[cfg(target_pointer_width = "64")]
        fn GetWindowLongPtrW(hwnd: isize, n_index: i32) -> isize;
        #[cfg(target_pointer_width = "64")]
        fn SetWindowLongPtrW(hwnd: isize, n_index: i32, dw_new_long: isize) -> isize;
        #[cfg(target_pointer_width = "32")]
        fn GetWindowLongW(hwnd: isize, n_index: i32) -> isize;
        #[cfg(target_pointer_width = "32")]
        fn SetWindowLongW(hwnd: isize, n_index: i32, dw_new_long: isize) -> isize;
        fn SetWindowPos(
            hwnd: isize,
            hwnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
        fn EnableWindow(hwnd: isize, b_enable: i32) -> i32;
        fn ShowWindow(hwnd: isize, n_cmd_show: i32) -> i32;
        fn IsIconic(hwnd: isize) -> i32;
        fn AttachThreadInput(id_attach: u32, id_attach_to: u32, f_attach: i32) -> i32;
        fn BringWindowToTop(hwnd: isize) -> i32;
        fn SetForegroundWindow(hwnd: isize) -> i32;
        fn RedrawWindow(
            hwnd: isize,
            lprc_update: *const core::ffi::c_void,
            hrgn_update: isize,
            flags: u32,
        ) -> i32;
        fn GetWindowRect(hwnd: isize, rect: *mut [i32; 4]) -> i32;
        fn SetWindowRgn(hwnd: isize, hrgn: isize, redraw: i32) -> i32;
        fn MonitorFromPoint(pt: Point, dw_flags: u32) -> isize;
        fn GetMonitorInfoW(hmonitor: isize, lpmi: *mut MonitorInfo) -> i32;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcessId() -> u32;
        fn GetCurrentThreadId() -> u32;
        fn GetModuleHandleW(lp_module_name: *const u16) -> isize;
        fn LoadLibraryW(lp_lib_file_name: *const u16) -> isize;
        fn GetProcAddress(h_module: isize, lp_proc_name: *const u8) -> *const core::ffi::c_void;
    }

    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            dw_attribute: u32,
            pv_attribute: *const core::ffi::c_void,
            cb_attribute: u32,
        ) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, cx: i32, cy: i32) -> isize;
    }

    #[inline]
    unsafe fn get_window_long_ptr(hwnd: isize, idx: i32) -> isize {
        #[cfg(target_pointer_width = "64")]
        {
            GetWindowLongPtrW(hwnd, idx)
        }
        #[cfg(target_pointer_width = "32")]
        {
            GetWindowLongW(hwnd, idx)
        }
    }

    #[inline]
    unsafe fn set_window_long_ptr(hwnd: isize, idx: i32, val: isize) -> isize {
        #[cfg(target_pointer_width = "64")]
        {
            SetWindowLongPtrW(hwnd, idx, val)
        }
        #[cfg(target_pointer_width = "32")]
        {
            SetWindowLongW(hwnd, idx, val)
        }
    }

    unsafe fn window_title(hwnd: isize) -> String {
        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    }

    /// Locate this process's main root HWND (`Abyss Music*`, excluding `"Abyss Tray"`).
    pub fn find_root_hwnd() -> isize {
        struct Ctx {
            pid: u32,
            best: isize,
        }
        unsafe extern "system" fn enum_proc(hwnd: isize, lparam: isize) -> i32 {
            let ctx = &mut *(lparam as *mut Ctx);
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != ctx.pid {
                return 1;
            }
            let title = window_title(hwnd);
            if title == "Abyss Tray" {
                return 1;
            }
            if title == "Abyss Music Reloaded" || title.starts_with("Abyss Music") {
                ctx.best = hwnd;
                return 0;
            }
            1
        }
        unsafe {
            let pid = GetCurrentProcessId();
            let mut ctx = Ctx { pid, best: 0 };
            EnumWindows(enum_proc, (&mut ctx as *mut Ctx) as isize);
            if ctx.best != 0 {
                return ctx.best;
            }
            for cand in [GetActiveWindow(), GetForegroundWindow()] {
                if cand != 0 {
                    let mut cpid: u32 = 0;
                    GetWindowThreadProcessId(cand, &mut cpid);
                    if cpid == pid {
                        let title = window_title(cand);
                        if title != "Abyss Tray" && title.starts_with("Abyss Music") {
                            return cand;
                        }
                    }
                }
            }
            0
        }
    }

    /// Locate a top-level window belonging strictly to THIS process by exact title.
    pub fn find_own_window_by_title(target: &str) -> isize {
        struct Ctx<'a> {
            pid: u32,
            target: &'a str,
            found: isize,
        }
        unsafe extern "system" fn enum_proc(hwnd: isize, lparam: isize) -> i32 {
            let ctx = &mut *(lparam as *mut Ctx<'_>);
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != ctx.pid {
                return 1;
            }
            if window_title(hwnd) == ctx.target {
                ctx.found = hwnd;
                return 0;
            }
            1
        }
        unsafe {
            let pid = GetCurrentProcessId();
            let mut ctx = Ctx {
                pid,
                target,
                found: 0,
            };
            EnumWindows(enum_proc, (&mut ctx as *mut Ctx<'_>) as isize);
            ctx.found
        }
    }

    pub fn apply_rounded_corners_hwnd(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let pref: u32 = DWMWCP_ROUND;
            let hr = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&pref as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            if hr != 0 {
                // Windows 10 fallback: clip window region to smooth rounded rectangle
                let mut rc = [0i32; 4];
                if GetWindowRect(hwnd, &mut rc) != 0 {
                    let w = (rc[2] - rc[0]).max(1);
                    let h = (rc[3] - rc[1]).max(1);
                    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, 20, 20);
                    if rgn != 0 {
                        SetWindowRgn(hwnd, rgn, 1);
                    }
                }
            }
        }
    }

    pub fn move_window_physical(hwnd: isize, px_x: i32, px_y: i32) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                0,
                px_x,
                px_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    /// Cloak-hide the root window while KEEPING `WS_VISIBLE` set so Windows continues
    /// delivering `WM_PAINT` and `eframe`'s `update()` loop NEVER deadlocks!
    pub fn hide_to_tray(hwnd: isize) -> (Option<[u8; 44]>, isize) {
        if hwnd == 0 {
            return (None, 0);
        }
        unsafe {
            let mut wp = [0u32; 11];
            wp[0] = 44; // sizeof(WINDOWPLACEMENT)
            let saved_placement = if GetWindowPlacement(hwnd, wp.as_mut_ptr().cast()) != 0 {
                let mut bytes = [0u8; 44];
                for (i, word) in wp.iter().enumerate() {
                    bytes[i * 4..(i + 1) * 4].copy_from_slice(&word.to_ne_bytes());
                }
                Some(bytes)
            } else {
                None
            };

            let saved_ex_style = get_window_long_ptr(hwnd, GWL_EXSTYLE);
            let hidden_ex = (saved_ex_style & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            set_window_long_ptr(hwnd, GWL_EXSTYLE, hidden_ex);

            let cloak: u32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                (&cloak as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let _ = SetWindowPos(
                hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            let _ = EnableWindow(hwnd, 0);

            (saved_placement, saved_ex_style)
        }
    }

    pub fn bring_to_foreground(hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            if IsIconic(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let fg = GetForegroundWindow();
            let cur_tid = GetCurrentThreadId();
            let fg_tid = if fg != 0 {
                let mut _pid = 0u32;
                GetWindowThreadProcessId(fg, &mut _pid)
            } else {
                0
            };
            let attached =
                fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, 1) != 0;
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            if attached {
                let _ = AttachThreadInput(cur_tid, fg_tid, 0);
            }
            let _ = RedrawWindow(
                hwnd,
                std::ptr::null(),
                0,
                RDW_INVALIDATE | RDW_UPDATENOW | RDW_ALLCHILDREN,
            );
        }
    }

    pub fn restore_from_tray(hwnd: isize, saved_placement: Option<[u8; 44]>, saved_ex_style: isize) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let _ = EnableWindow(hwnd, 1);

            let restore_ex = if saved_ex_style != 0 {
                saved_ex_style
            } else {
                (get_window_long_ptr(hwnd, GWL_EXSTYLE) & !(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE))
                    | WS_EX_APPWINDOW
            };
            set_window_long_ptr(hwnd, GWL_EXSTYLE, restore_ex);
            let _ = SetWindowPos(
                hwnd,
                0,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );

            let cloak: u32 = 0;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CLOAK,
                (&cloak as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );

            if let Some(bytes) = saved_placement {
                let mut wp = [0u32; 11];
                for i in 0..11 {
                    wp[i] = u32::from_ne_bytes([
                        bytes[i * 4],
                        bytes[i * 4 + 1],
                        bytes[i * 4 + 2],
                        bytes[i * 4 + 3],
                    ]);
                }
                wp[0] = 44;
                let was_maximized =
                    wp[2] == SW_SHOWMAXIMIZED || (wp[1] & WPF_RESTORETOMAXIMIZED) != 0;
                wp[2] = if was_maximized {
                    SW_SHOWMAXIMIZED
                } else {
                    SW_SHOWNORMAL
                };
                let _ = SetWindowPlacement(hwnd, wp.as_ptr().cast());
            } else {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }

            bring_to_foreground(hwnd);
        }
    }

    unsafe fn dpi_for_monitor(hmon: isize, fallback_hwnd: isize) -> u32 {
        type GetDpiForMonitorFn =
            unsafe extern "system" fn(isize, u32, *mut u32, *mut u32) -> i32;
        type GetDpiForWindowFn = unsafe extern "system" fn(isize) -> u32;

        if hmon != 0 {
            let shcore_name: Vec<u16> = "shcore.dll\0".encode_utf16().collect();
            let mut hmod = GetModuleHandleW(shcore_name.as_ptr());
            if hmod == 0 {
                hmod = LoadLibraryW(shcore_name.as_ptr());
            }
            if hmod != 0 {
                let proc = GetProcAddress(hmod, b"GetDpiForMonitor\0".as_ptr());
                if !proc.is_null() {
                    let func: GetDpiForMonitorFn = std::mem::transmute(proc);
                    let mut dpi_x: u32 = 96;
                    let mut dpi_y: u32 = 96;
                    if func(hmon, 0, &mut dpi_x, &mut dpi_y) == 0 && dpi_x >= 48 {
                        return dpi_x;
                    }
                }
            }
        }

        if fallback_hwnd != 0 {
            let user32_name: Vec<u16> = "user32.dll\0".encode_utf16().collect();
            let hmod = GetModuleHandleW(user32_name.as_ptr());
            if hmod != 0 {
                let proc = GetProcAddress(hmod, b"GetDpiForWindow\0".as_ptr());
                if !proc.is_null() {
                    let func: GetDpiForWindowFn = std::mem::transmute(proc);
                    let dpi = func(fallback_hwnd);
                    if dpi >= 48 {
                        return dpi;
                    }
                }
            }
        }

        96
    }

    /// Compute multi-monitor, mixed-DPI, and taskbar-edge-aware tray popup coordinates.
    /// Returns `(logical_pos_for_winit, physical_rect_px)`.
    pub fn compute_tray_popup_pos(
        anchor_px: egui::Pos2,
        popup_logical: egui::Vec2,
        root_ppp: f32,
        root_hwnd: isize,
    ) -> (egui::Pos2, [i32; 4]) {
        let ax = anchor_px.x.round() as i32;
        let ay = anchor_px.y.round() as i32;
        unsafe {
            let hmon = MonitorFromPoint(Point { x: ax, y: ay }, MONITOR_DEFAULTTONEAREST);
            let mon_dpi = dpi_for_monitor(hmon, root_hwnd);
            let mon_ppp = (mon_dpi as f32 / 96.0).clamp(1.0, 4.0);
            let w_px = (popup_logical.x * mon_ppp).round() as i32;
            let h_px = (popup_logical.y * mon_ppp).round() as i32;
            let margin_px = (8.0 * mon_ppp).round() as i32;

            let mut mi = MonitorInfo {
                cb_size: std::mem::size_of::<MonitorInfo>() as u32,
                rc_monitor: [0; 4],
                rc_work: [0; 4],
                dw_flags: 0,
            };

            let (px_x, px_y) = if hmon != 0 && GetMonitorInfoW(hmon, &mut mi) != 0 {
                let [ml, mt, mr, _mb] = mi.rc_monitor;
                let [wl, wt, wr, wb] = mi.rc_work;
                let min_x = wl + margin_px;
                let max_x = (wr - w_px - margin_px).max(min_x);
                let min_y = wt + margin_px;
                let max_y = (wb - h_px - margin_px).max(min_y);

                if wl > ml && ax <= wl {
                    // Taskbar on LEFT edge
                    (min_x, (ay - h_px / 2).clamp(min_y, max_y))
                } else if wr < mr && ax >= wr {
                    // Taskbar on RIGHT edge
                    (max_x, (ay - h_px / 2).clamp(min_y, max_y))
                } else if wt > mt && ay <= wt {
                    // Taskbar on TOP edge
                    ((ax - w_px / 2).clamp(min_x, max_x), min_y)
                } else {
                    // Taskbar on BOTTOM edge (or auto-hide / fallback)
                    let x = (ax - w_px / 2).clamp(min_x, max_x);
                    let y = (ay - h_px - margin_px).min(max_y).clamp(min_y, max_y);
                    (x, y)
                }
            } else {
                let x = ax - w_px / 2;
                let y = ay - h_px - margin_px;
                (x, y)
            };

            let scale = root_ppp.max(1.0);
            let logical = egui::Pos2::new(px_x as f32 / scale, px_y as f32 / scale);
            (logical, [px_x, px_y, px_x + w_px, px_y + h_px])
        }
    }

    /// Detect mouse clicks outside the tray popup even under UIPI (e.g. taskbar / elevated windows).
    pub fn clicked_outside_hwnd(tray_hwnd: isize, fallback_rect: [i32; 4]) -> bool {
        unsafe {
            let l_down = (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) != 0;
            let r_down = (GetAsyncKeyState(VK_RBUTTON) as u16 & 0x8000) != 0;
            if !l_down && !r_down {
                return false;
            }
            let mut pt = Point { x: 0, y: 0 };
            if GetCursorPos(&mut pt) == 0 {
                return false;
            }
            let mut rc = fallback_rect;
            if tray_hwnd != 0 {
                let mut live = [0i32; 4];
                if GetWindowRect(tray_hwnd, &mut live) != 0 {
                    rc = live;
                }
            }
            pt.x < rc[0] || pt.x > rc[2] || pt.y < rc[1] || pt.y > rc[3]
        }
    }
}

impl AbyssApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        backend: Backend,
        events_rx: Receiver<BackendEvent>,
        tray_icon: TrayIconHandle,
    ) -> Self {
        #[cfg(not(target_os = "windows"))]
        let _ = tray_icon;

        load_bundled_fonts(&cc.egui_ctx);
        backend.bus.attach_egui(cc.egui_ctx.clone());

        #[cfg(target_os = "windows")]
        let root_hwnd = {
            let hwnd = win32_tray::find_root_hwnd();
            if hwnd != 0 {
                backend.bus.set_root_hwnd(hwnd);
            }
            hwnd
        };
        #[cfg(not(target_os = "windows"))]
        let root_hwnd = 0isize;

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
        backend.fetch_remote_curated_async();
        backend.check_updates_async();

        Self {
            backend,
            state,
            events_rx,
            images: ImageCache::new(),
            shaders,
            cached_colors: colors,
            last_theme_sig,
            #[cfg(target_os = "windows")]
            tray_icon,
            root_hwnd,
            hidden_to_tray: false,
            saved_placement: None,
            saved_ex_style: 0,
            tray_menu_pos: None,
            tray_menu_opened_at: Instant::now(),
            tray_menu_closed_at: None,
            tray_menu_focus_sent: false,
            tray_menu_ever_focused: false,
            tray_popup_hwnd: 0,
            allow_quit: false,
            main_scroll_offset_y: 0.0,
            scroll_to_top_requested: false,
        }
    }

    fn ensure_root_hwnd(&mut self) {
        #[cfg(target_os = "windows")]
        if self.root_hwnd == 0 {
            let hwnd = win32_tray::find_root_hwnd();
            if hwnd != 0 {
                self.root_hwnd = hwnd;
                self.backend.bus.set_root_hwnd(hwnd);
            }
        }
    }

    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        self.ensure_root_hwnd();
        #[cfg(target_os = "windows")]
        {
            if !self.hidden_to_tray && self.root_hwnd != 0 {
                let (placement, ex_style) = win32_tray::hide_to_tray(self.root_hwnd);
                self.saved_placement = placement;
                self.saved_ex_style = ex_style;
            }
            self.hidden_to_tray = true;
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        #[cfg(not(target_os = "windows"))]
        {
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            self.hidden_to_tray = true;
        }
    }

    fn restore_from_tray(&mut self, ctx: &egui::Context) {
        self.tray_menu_pos = None;
        self.tray_menu_focus_sent = false;
        self.tray_menu_ever_focused = false;
        self.tray_popup_hwnd = 0;

        self.ensure_root_hwnd();
        #[cfg(target_os = "windows")]
        {
            if self.root_hwnd != 0 {
                if self.hidden_to_tray {
                    win32_tray::restore_from_tray(
                        self.root_hwnd,
                        self.saved_placement.take(),
                        self.saved_ex_style,
                    );
                    self.saved_ex_style = 0;
                } else {
                    win32_tray::bring_to_foreground(self.root_hwnd);
                }
            }
            self.hidden_to_tray = false;
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
            ctx.request_repaint_of(ViewportId::ROOT);
        }
        #[cfg(not(target_os = "windows"))]
        {
            self.hidden_to_tray = false;
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(true));
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
        }
    }

    fn close_tray_popup(&mut self, ctx: &egui::Context) {
        self.tray_menu_pos = None;
        self.tray_menu_focus_sent = false;
        self.tray_menu_ever_focused = false;
        self.tray_menu_closed_at = Some(Instant::now());
        self.tray_popup_hwnd = 0;
        ctx.request_repaint_of(ViewportId::ROOT);
    }

    fn handle_keyboard_hotkeys(&mut self, ctx: &egui::Context) {
        // Distinguish real TextEdit focus from non-text Sense::click() focus (e.g. NowPlaying backdrop!)
        let focused_id = ctx.memory(|m| m.focused());
        let text_input_focused = focused_id
            .and_then(|id| egui::text_edit::TextEditState::load(ctx, id))
            .is_some();

        let mut clear_stale_focus = false;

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

            if text_input_focused || i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command {
                return;
            }

            if i.key_pressed(Key::Space) {
                clear_stale_focus = true;
                self.state.toggle_play_pause(&self.backend);
            } else if i.key_pressed(Key::ArrowRight) && self.state.current_track.is_some() {
                clear_stale_focus = true;
                let dur = self
                    .state
                    .current_track
                    .as_ref()
                    .map(|t| t.duration_seconds)
                    .unwrap_or(0);
                let target = self.state.playback.position_sec.saturating_add(5);
                let clamped = if dur > 0 { target.min(dur) } else { target };
                self.state.seek_to(clamped, &self.backend);
            } else if i.key_pressed(Key::ArrowLeft) && self.state.current_track.is_some() {
                clear_stale_focus = true;
                let target = self.state.playback.position_sec.saturating_sub(5);
                self.state.seek_to(target, &self.backend);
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

        if clear_stale_focus {
            if let Some(fid) = focused_id {
                ctx.memory_mut(|m| m.surrender_focus(fid));
            }
        }
    }

    fn show_floating_update_banner(
        &mut self,
        ctx: &egui::Context,
        is_compact: bool,
        colors: &AbyssColors,
    ) {
        if self.state.update_banner_dismissed || self.state.now_playing_open {
            return;
        }
        let Some(info) = self.state.update_info.clone().filter(|u| u.has_update) else {
            return;
        };

        let screen = ctx.screen_rect();
        let banner_w = if is_compact {
            (screen.width() - 20.0).max(260.0)
        } else {
            460.0_f32.min(screen.width() - 40.0)
        };
        let banner_h = 68.0;
        let top_y = if is_compact {
            screen.top() + 34.0 + 48.0 + 10.0
        } else {
            screen.top() + 34.0 + 58.0
        };
        let pos = Pos2::new(screen.right() - banner_w - 14.0, top_y);

        let is_updating = self.state.update_progress.is_some();
        let (stage, pct) = self
            .state
            .update_progress
            .clone()
            .unwrap_or_else(|| (String::new(), 0));
        let btn_label = if is_updating {
            if stage == "installing" {
                "Перезапуск...".to_string()
            } else {
                format!("Загрузка {}%", pct)
            }
        } else {
            "Обновить".to_string()
        };

        egui::Area::new(Id::new("abyss_floating_update_banner"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(banner_w, banner_h), Sense::click());
                paint_glass_surface(
                    ui.painter(),
                    rect,
                    &self.shaders,
                    RadiusToken::Lg.px(),
                    colors.bg_glass,
                    with_alpha(colors.accent, 110),
                    colors.specular_top,
                    colors.accent,
                    0.25,
                );

                // Leading icon badge
                let ic_center = Pos2::new(rect.left() + 24.0, rect.center().y);
                ui.painter().circle_filled(
                    ic_center,
                    15.0,
                    with_alpha(colors.accent, 34),
                );
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(ic_center, Vec2::splat(15.0)),
                    if is_updating {
                        Icon::RefreshCw
                    } else {
                        Icon::Sparkles
                    },
                    colors.accent,
                );

                let right_reserve = if is_updating { 126.0 } else { 150.0 };
                let content_clip = Rect::from_min_max(
                    Pos2::new(rect.left() + 48.0, rect.top() + 8.0),
                    Pos2::new((rect.right() - right_reserve).max(rect.left() + 90.0), rect.bottom() - 8.0),
                );
                let cp = ui.painter().with_clip_rect(content_clip);

                let title_str = format!("Вышла новая версия v{}", info.latest_version);
                cp.text(
                    Pos2::new(content_clip.left(), rect.top() + 22.0),
                    Align2::LEFT_CENTER,
                    &title_str,
                    FontRole::Card.font_id(),
                    colors.text_primary,
                );

                if is_updating {
                    let tr_r = Rect::from_min_max(
                        Pos2::new(content_clip.left(), rect.top() + 42.0),
                        Pos2::new(content_clip.right() - 8.0, rect.top() + 48.0),
                    );
                    cp.rect_filled(tr_r, CornerRadius::same(3), colors.bg_elevated);
                    let fill_w = tr_r.width() * (pct.max(8) as f32 / 100.0).clamp(0.0, 1.0);
                    cp.rect_filled(
                        Rect::from_min_size(tr_r.min, Vec2::new(fill_w, tr_r.height())),
                        CornerRadius::same(3),
                        colors.accent,
                    );
                } else {
                    let sub = info
                        .release_notes
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(|s| s.lines().next().unwrap_or(s).to_string())
                        .unwrap_or_else(|| {
                            format!(
                                "v{} → v{} • автоматическая установка",
                                info.current_version, info.latest_version
                            )
                        });
                    cp.text(
                        Pos2::new(content_clip.left(), rect.top() + 44.0),
                        Align2::LEFT_CENTER,
                        &sub,
                        FontRole::Micro.font_id(),
                        colors.text_secondary,
                    );
                }

                // Right actions: Update button + × close
                let mut cur_right = rect.right() - 12.0;
                if !is_updating {
                    let close_r = Rect::from_center_size(
                        Pos2::new(cur_right - 13.0, rect.center().y),
                        Vec2::splat(26.0),
                    );
                    let close_resp =
                        ui.interact(close_r, Id::new("upd_banner_close"), Sense::click());
                    if close_resp.hovered() {
                        ui.painter()
                            .rect_filled(close_r, CornerRadius::same(13), colors.bg_hover);
                    }
                    draw_icon(
                        ui.painter(),
                        close_r.shrink(6.5),
                        Icon::Close,
                        if close_resp.hovered() {
                            colors.text_primary
                        } else {
                            colors.text_muted
                        },
                    );
                    if close_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Напомнить позже")
                        .clicked()
                    {
                        self.state.update_banner_dismissed = true;
                    }
                    cur_right = close_r.left() - 6.0;
                }

                let btn_w = 108.0;
                let btn_r = Rect::from_center_size(
                    Pos2::new(cur_right - btn_w * 0.5, rect.center().y),
                    Vec2::new(btn_w, 32.0),
                );
                let btn_resp = ui.interact(
                    btn_r,
                    Id::new("upd_banner_install"),
                    if is_updating {
                        Sense::hover()
                    } else {
                        Sense::click()
                    },
                );
                let btn_bg = if is_updating {
                    with_alpha(colors.accent, 165)
                } else if btn_resp.hovered() {
                    blend(colors.accent, Color32::WHITE, 0.12)
                } else {
                    colors.accent
                };
                ui.painter()
                    .rect_filled(btn_r, CornerRadius::same(16), btn_bg);
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(btn_r.left() + 16.0, btn_r.center().y),
                        Vec2::splat(13.0),
                    ),
                    Icon::Download,
                    colors.accent_on,
                );
                ui.painter().text(
                    Pos2::new(btn_r.left() + 28.0, btn_r.center().y),
                    Align2::LEFT_CENTER,
                    &btn_label,
                    FontId::new(11.5, egui::FontFamily::Name("semibold".into())),
                    colors.accent_on,
                );
                if !is_updating
                    && btn_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                {
                    if let Some(url) = info.download_url.clone() {
                        self.backend
                            .install_update_async(url, info.latest_version.clone());
                    }
                }
            });
    }

    fn show_floating_handoff_banner(
        &mut self,
        ctx: &egui::Context,
        is_compact: bool,
        colors: &AbyssColors,
    ) {
        if self.state.now_playing_open {
            return;
        }
        let Some(offer) = self.state.handoff_offer.clone() else {
            return;
        };
        let Some(tr) = offer.current_track.clone() else {
            return;
        };
        if self.state.playback.is_playing
            && self.state.current_track.as_ref().map(|c| c.id.as_str()) == Some(tr.id.as_str())
        {
            return;
        }

        let screen = ctx.screen_rect();
        let banner_w = (screen.width() - 28.0).clamp(280.0, 520.0);
        let banner_h = 46.0;

        // Position cleanly above player dock (and above mini karaoke pill if visible!)
        let karaoke_visible = !is_compact
            && !self.state.mini_ticker_hidden
            && self.state.current_track.is_some()
            && self.state.lyrics.is_synced;
        let bottom_clearance = if is_compact {
            128.0
        } else if karaoke_visible {
            158.0
        } else {
            98.0
        };
        let pos = Pos2::new(
            screen.center().x - banner_w * 0.5,
            screen.bottom() - bottom_clearance - banner_h,
        );

        egui::Area::new(Id::new("abyss_floating_handoff_banner"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(banner_w, banner_h), Sense::click());
                paint_glass_surface(
                    ui.painter(),
                    rect,
                    &self.shaders,
                    23.0,
                    colors.bg_glass,
                    with_alpha(colors.accent, 115),
                    colors.specular_top,
                    colors.accent,
                    0.2,
                );

                let actions_w = 176.0;
                let info_clip = Rect::from_min_max(
                    Pos2::new(rect.left() + 16.0, rect.top() + 4.0),
                    Pos2::new((rect.right() - actions_w).max(rect.left() + 80.0), rect.bottom() - 4.0),
                );
                let ip = ui.painter().with_clip_rect(info_clip);
                let line = format!(
                    "На {}: {} — {} ({})",
                    offer.device_name,
                    tr.title,
                    tr.artist,
                    format_duration(offer.position_sec)
                );
                ip.text(
                    Pos2::new(info_clip.left(), rect.center().y),
                    Align2::LEFT_CENTER,
                    &line,
                    FontRole::Caption.font_id(),
                    colors.text_primary,
                );

                let close_r = Rect::from_center_size(
                    Pos2::new(rect.right() - 20.0, rect.center().y),
                    Vec2::splat(24.0),
                );
                let close_resp =
                    ui.interact(close_r, Id::new("handoff_dismiss_btn"), Sense::click());
                if close_resp.hovered() {
                    ui.painter()
                        .rect_filled(close_r, CornerRadius::same(12), colors.bg_hover);
                }
                draw_icon(
                    ui.painter(),
                    close_r.shrink(6.0),
                    Icon::Close,
                    if close_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_muted
                    },
                );
                if close_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Скрыть")
                    .clicked()
                {
                    self.state.dismiss_handoff();
                }

                let btn_r = Rect::from_center_size(
                    Pos2::new(close_r.left() - 6.0 - 66.0, rect.center().y),
                    Vec2::new(132.0, 30.0),
                );
                let btn_resp =
                    ui.interact(btn_r, Id::new("handoff_accept_btn"), Sense::click());
                ui.painter().rect_filled(
                    btn_r,
                    CornerRadius::same(15),
                    if btn_resp.hovered() {
                        blend(colors.accent, Color32::WHITE, 0.14)
                    } else {
                        colors.accent
                    },
                );
                ui.painter().text(
                    btn_r.center(),
                    Align2::CENTER_CENTER,
                    "Продолжить здесь",
                    FontId::new(11.5, egui::FontFamily::Name("semibold".into())),
                    colors.accent_on,
                );
                if btn_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.state.accept_handoff(&self.backend);
                }
            });
    }

    fn show_undo_delete_playlist_toast(
        &mut self,
        ctx: &egui::Context,
        is_compact: bool,
        colors: &AbyssColors,
    ) {
        if self.state.pending_deleted_playlist.is_none() {
            return;
        }
        let bottom_off = if is_compact {
            -128.0
        } else if !self.state.toasts.is_empty() {
            -152.0
        } else {
            -104.0
        };
        egui::Area::new(Id::new("abyss_undo_playlist_toast"))
            .order(egui::Order::Tooltip)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, bottom_off))
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(colors.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, with_alpha(colors.accent, 140)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            ui.label(
                                egui::RichText::new("Плейлист удалён")
                                    .size(13.0)
                                    .color(colors.text_primary),
                            );
                            let font =
                                FontId::new(12.0, egui::FontFamily::Name("semibold".into()));
                            let (br, bresp) =
                                ui.allocate_exact_size(Vec2::new(84.0, 26.0), Sense::click());
                            ui.painter().rect_filled(
                                br,
                                CornerRadius::same(13),
                                if bresp.hovered() {
                                    blend(colors.accent, Color32::WHITE, 0.14)
                                } else {
                                    colors.accent
                                },
                            );
                            ui.painter().text(
                                br.center(),
                                Align2::CENTER_CENTER,
                                "Отменить",
                                font,
                                colors.accent_on,
                            );
                            if bresp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.state.undo_delete_playlist(&self.backend);
                            }
                        });
                    });
            });
    }

    fn show_scroll_to_top_button(
        &mut self,
        ctx: &egui::Context,
        is_compact: bool,
        colors: &AbyssColors,
    ) {
        let visible = self.main_scroll_offset_y > 120.0
            && !self.state.now_playing_open
            && self.state.active_overlay.is_none();
        let raw = ctx.animate_bool_with_time(
            Id::new("scroll_to_top_vis"),
            visible,
            MotionSpec::FAST_SEC,
        );
        let anim = MotionSpec::ease_standard(raw);
        if anim <= 0.02 {
            return;
        }

        let screen = ctx.screen_rect();
        let bottom_y = if is_compact {
            screen.bottom() - 134.0
        } else {
            screen.bottom() - 104.0
        };
        let pos = Pos2::new(
            screen.right() - 62.0,
            bottom_y - 40.0 + (1.0 - anim) * 8.0,
        );

        egui::Area::new(Id::new("abyss_scroll_to_top_btn"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("scroll_top_hover"),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                paint_glass_surface(
                    ui.painter(),
                    r,
                    &self.shaders,
                    20.0,
                    with_alpha(colors.bg_surface, (238.0 * anim) as u8),
                    BorderKind::Glow.color(colors, ht),
                    colors.specular_top,
                    colors.accent,
                    ht,
                );
                draw_icon(
                    ui.painter(),
                    r.shrink(11.0),
                    Icon::Expand,
                    with_alpha(
                        if resp.hovered() {
                            colors.accent
                        } else {
                            colors.text_primary
                        },
                        (255.0 * anim) as u8,
                    ),
                );
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Наверх")
                    .clicked()
                {
                    self.scroll_to_top_requested = true;
                }
            });
    }

    fn show_custom_tray_popup(&mut self, ctx: &egui::Context, colors: &AbyssColors) {
        let Some(anchor) = self.tray_menu_pos else {
            return;
        };

        // Compact Telegram-style popup with native Windows 11 DWM rounded corners + OS drop shadow
        let popup_size = Vec2::new(204.0, 174.0);
        let ppp = ctx.pixels_per_point().max(1.0);
        #[cfg(target_os = "windows")]
        let (popup_pos, expected_rect_px) =
            win32_tray::compute_tray_popup_pos(anchor, popup_size, ppp, self.root_hwnd);
        #[cfg(not(target_os = "windows"))]
        let popup_pos = Pos2::new(
            (anchor.x / ppp - popup_size.x * 0.5).max(8.0),
            (anchor.y / ppp - popup_size.y - 10.0).max(8.0),
        );

        let vp_id = ViewportId::from_hash_of("abyss_custom_tray_menu");
        let builder = ViewportBuilder::default()
            .with_title("Abyss Tray")
            .with_inner_size(popup_size)
            .with_position(popup_pos)
            .with_decorations(false)
            .with_transparent(false)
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
            .unwrap_or_else(|| "Abyss Music".to_string());
        let is_playing = self.state.playback.is_playing;
        let opened_elapsed = self.tray_menu_opened_at.elapsed();
        let opened_recently = opened_elapsed < Duration::from_millis(350);
        let uipi_grace_passed = opened_elapsed >= Duration::from_millis(180);
        let mut focus_sent = self.tray_menu_focus_sent;
        let mut ever_focused = self.tray_menu_ever_focused;
        let mut tray_hwnd = self.tray_popup_hwnd;

        ctx.show_viewport_immediate(vp_id, builder, |vctx, _class| {
            if !focus_sent {
                vctx.send_viewport_cmd(ViewportCommand::Focus);
                #[cfg(target_os = "windows")]
                {
                    let found = win32_tray::find_own_window_by_title("Abyss Tray");
                    if found != 0 {
                        tray_hwnd = found;
                        win32_tray::apply_rounded_corners_hwnd(found);
                        win32_tray::move_window_physical(
                            found,
                            expected_rect_px[0],
                            expected_rect_px[1],
                        );
                        focus_sent = true;
                    } else if opened_elapsed >= Duration::from_millis(150) {
                        focus_sent = true;
                    }
                }
                #[cfg(not(target_os = "windows"))]
                {
                    focus_sent = true;
                }
            }

            if vctx.input(|i| i.viewport().close_requested())
                || vctx.input(|i| i.key_pressed(Key::Escape))
            {
                close_popup = true;
            }

            let is_focused = vctx.input(|i| i.focused);
            let has_ptr = vctx.input(|i| i.pointer.has_pointer());
            if is_focused || has_ptr {
                ever_focused = true;
            }
            if ever_focused && !is_focused && !has_ptr && !opened_recently {
                close_popup = true;
            }

            // UIPI outside-click dismissal (catches clicks on taskbar / elevated apps even if focus never flipped)
            #[cfg(target_os = "windows")]
            if !close_popup
                && uipi_grace_passed
                && win32_tray::clicked_outside_hwnd(tray_hwnd, expected_rect_px)
            {
                close_popup = true;
            }

            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(colors.bg_surface)
                        .inner_margin(egui::Margin::symmetric(8, 7)),
                )
                .show(vctx, |ui| {
                    let inner = ui;
                    inner.spacing_mut().item_spacing.y = 3.0;

                    // Compact header + track title/artist
                    let clip_w = inner.available_width();
                    let info_r =
                        Rect::from_min_size(inner.cursor().min, Vec2::new(clip_w, 30.0));
                    let _ = inner.allocate_exact_size(Vec2::new(clip_w, 30.0), Sense::hover());
                    let p = inner.painter().with_clip_rect(info_r);
                    p.text(
                        Pos2::new(info_r.left() + 4.0, info_r.top() + 8.0),
                        Align2::LEFT_CENTER,
                        &track_title,
                        FontId::new(12.5, crate::ui::design_system::font_semibold()),
                        colors.text_primary,
                    );
                    p.text(
                        Pos2::new(info_r.left() + 4.0, info_r.top() + 22.0),
                        Align2::LEFT_CENTER,
                        &track_artist,
                        FontRole::Micro.font_id(),
                        colors.text_muted,
                    );

                    // Sleek compact transport capsule
                    let (tr_r, _) = inner.allocate_exact_size(
                        Vec2::new(inner.available_width(), 28.0),
                        Sense::hover(),
                    );
                    inner.painter().rect_filled(
                        tr_r,
                        CornerRadius::same(10),
                        colors.bg_elevated,
                    );
                    let cx = tr_r.center().x;
                    let cy = tr_r.center().y;

                    let prev_r =
                        Rect::from_center_size(Pos2::new(cx - 42.0, cy), Vec2::splat(24.0));
                    let prev_resp = inner
                        .interact(prev_r, Id::new("tray_prev"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    draw_icon(
                        inner.painter(),
                        prev_r.shrink(5.5),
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

                    let play_r = Rect::from_center_size(Pos2::new(cx, cy), Vec2::splat(24.0));
                    let play_resp = inner
                        .interact(play_r, Id::new("tray_play"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    inner.painter().circle_filled(
                        play_r.center(),
                        11.0,
                        if play_resp.hovered() {
                            blend(colors.accent, Color32::WHITE, 0.12)
                        } else {
                            colors.accent
                        },
                    );
                    draw_icon(
                        inner.painter(),
                        play_r.shrink(6.0),
                        if is_playing { Icon::Pause } else { Icon::Play },
                        colors.accent_on,
                    );
                    if play_resp.clicked() {
                        do_toggle = true;
                    }

                    let next_r =
                        Rect::from_center_size(Pos2::new(cx + 42.0, cy), Vec2::splat(24.0));
                    let next_resp = inner
                        .interact(next_r, Id::new("tray_next"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    draw_icon(
                        inner.painter(),
                        next_r.shrink(5.5),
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

                    // Hairline Telegram-style divider
                    let (div_r, _) = inner.allocate_exact_size(
                        Vec2::new(inner.available_width(), 5.0),
                        Sense::hover(),
                    );
                    inner.painter().line_segment(
                        [
                            Pos2::new(div_r.left() + 4.0, div_r.center().y),
                            Pos2::new(div_r.right() - 4.0, div_r.center().y),
                        ],
                        Stroke::new(1.0_f32, colors.border),
                    );

                    if tray_menu_row(
                        inner,
                        "tray_open",
                        Icon::Home,
                        "Открыть плеер",
                        false,
                        colors,
                    ) {
                        do_show = true;
                        close_popup = true;
                    }
                    if tray_menu_row(
                        inner,
                        "tray_wave",
                        Icon::Wave,
                        "Моя волна",
                        false,
                        colors,
                    ) {
                        do_wave = true;
                        close_popup = true;
                    }
                    if tray_menu_row(inner, "tray_quit", Icon::LogOut, "Выход", true, colors) {
                        do_quit = true;
                        close_popup = true;
                    }
                });
        });

        self.tray_menu_focus_sent = focus_sent;
        self.tray_menu_ever_focused = ever_focused;
        self.tray_popup_hwnd = tray_hwnd;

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
            self.restore_from_tray(ctx);
        }
        if do_quit {
            self.state.flush_before_exit(&self.backend);
            #[cfg(target_os = "windows")]
            {
                let _ = self.tray_icon.take();
            }
            self.allow_quit = true;
            ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
        if close_popup {
            self.close_tray_popup(ctx);
        }
    }
}

fn tray_menu_row(
    ui: &mut egui::Ui,
    _id: &str,
    icon: Icon,
    label: &str,
    danger: bool,
    colors: &AbyssColors,
) -> bool {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
    if resp.hovered() {
        let hover_bg = if danger {
            with_alpha(colors.danger, if colors.is_light { 26 } else { 36 })
        } else {
            blend(colors.bg_elevated, colors.accent, 0.14)
        };
        ui.painter().rect_filled(r, CornerRadius::same(8), hover_bg);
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
        Rect::from_center_size(Pos2::new(r.left() + 14.0, r.center().y), Vec2::splat(13.5)),
        icon,
        fg,
    );
    ui.painter().text(
        Pos2::new(r.left() + 28.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(12.0, crate::ui::design_system::font_semibold()),
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Enables smooth 8-direction edge/corner resizing on frameless (`with_decorations(false)`) windows.
fn handle_frameless_resize(ctx: &egui::Context) {
    let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if is_max {
        return;
    }
    let screen = ctx.screen_rect();
    if screen.width() < 100.0 || screen.height() < 100.0 {
        return;
    }
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let edge = 5.5_f32;
    let corner = 11.0_f32;
    let near_l = pos.x <= screen.left() + edge;
    let near_r = pos.x >= screen.right() - edge;
    let near_t = pos.y <= screen.top() + edge;
    let near_b = pos.y >= screen.bottom() - edge;

    let corner_l = pos.x <= screen.left() + corner;
    let corner_r = pos.x >= screen.right() - corner;
    let corner_t = pos.y <= screen.top() + corner;
    let corner_b = pos.y >= screen.bottom() - corner;

    let dir = if (near_l || near_t) && corner_l && corner_t {
        Some(egui::ResizeDirection::NorthWest)
    } else if (near_r || near_t) && corner_r && corner_t {
        Some(egui::ResizeDirection::NorthEast)
    } else if (near_l || near_b) && corner_l && corner_b {
        Some(egui::ResizeDirection::SouthWest)
    } else if (near_r || near_b) && corner_r && corner_b {
        Some(egui::ResizeDirection::SouthEast)
    } else if near_l {
        Some(egui::ResizeDirection::West)
    } else if near_r {
        Some(egui::ResizeDirection::East)
    } else if near_t {
        Some(egui::ResizeDirection::North)
    } else if near_b {
        Some(egui::ResizeDirection::South)
    } else {
        None
    };

    if let Some(d) = dir {
        let cursor = match d {
            egui::ResizeDirection::North | egui::ResizeDirection::South => {
                egui::CursorIcon::ResizeVertical
            }
            egui::ResizeDirection::East | egui::ResizeDirection::West => {
                egui::CursorIcon::ResizeHorizontal
            }
            egui::ResizeDirection::NorthWest | egui::ResizeDirection::SouthEast => {
                egui::CursorIcon::ResizeNwSe
            }
            egui::ResizeDirection::NorthEast | egui::ResizeDirection::SouthWest => {
                egui::CursorIcon::ResizeNeSw
            }
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
}

impl eframe::App for AbyssApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ensure_root_hwnd();

        // Intercept OS close (Alt+F4 / taskbar close) -> cloak-hide to tray unless Quit was chosen
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_quit {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide_to_tray(ctx);
        }

        while let Ok(ev) = self.events_rx.try_recv() {
            match ev {
                BackendEvent::TrayShow => {
                    self.restore_from_tray(ctx);
                }
                BackendEvent::TrayToggleMenu { x, y } => {
                    if self.tray_menu_pos.is_some() {
                        self.close_tray_popup(ctx);
                    } else {
                        let recently_closed = self
                            .tray_menu_closed_at
                            .map(|t| t.elapsed() < Duration::from_millis(250))
                            .unwrap_or(false);
                        if !recently_closed {
                            self.tray_menu_pos = Some(Pos2::new(x, y));
                            self.tray_menu_opened_at = Instant::now();
                            self.tray_menu_focus_sent = false;
                            self.tray_menu_ever_focused = false;
                            self.tray_popup_hwnd = 0;
                            ctx.request_repaint_of(ViewportId::ROOT);
                        }
                    }
                }
                BackendEvent::TrayQuit => {
                    self.close_tray_popup(ctx);
                    self.state.flush_before_exit(&self.backend);
                    #[cfg(target_os = "windows")]
                    {
                        let _ = self.tray_icon.take();
                    }
                    self.allow_quit = true;
                    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                }
                other => self.state.handle_event(other, &self.backend),
            }
        }

        self.state.tick(&self.backend);

        if self.last_theme_sig.0 != self.state.theme_id
            || self.last_theme_sig.1 != self.state.is_light_theme
        {
            let preset = preset_by_id(&self.state.theme_id);
            self.cached_colors = AbyssColors::from_preset(preset, self.state.is_light_theme);
            apply_egui_style(ctx, &self.cached_colors);
            self.last_theme_sig = (self.state.theme_id.clone(), self.state.is_light_theme);
        }
        let colors = self.cached_colors;

        // Custom Abyss dark tray popup (rendered as independent viewport above taskbar!)
        self.show_custom_tray_popup(ctx, &colors);

        // Low-CPU background loop when cloaked to tray (keeps auto-next, stats & tray events alive!)
        if self.hidden_to_tray {
            let interval_ms = if self.tray_menu_pos.is_some() {
                33
            } else if self.state.playback.is_playing || self.state.room_snapshot.is_some() {
                250
            } else {
                1000
            };
            ctx.request_repaint_after(Duration::from_millis(interval_ms));
            return;
        }

        // Guard against Windows restoring a tiny frameless window (e.g. after tray/minimize)
        let is_minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if !self.hidden_to_tray && !is_minimized {
            let sr = ctx.screen_rect();
            if sr.width() > 1.0 && sr.height() > 1.0 && (sr.width() < 440.0 || sr.height() < 440.0) {
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(1180.0, 760.0)));
            }
            handle_frameless_resize(ctx);
        }

        self.images.poll_uploads(ctx);
        self.handle_keyboard_hotkeys(ctx);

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

        let is_compact = ctx.screen_rect().width() <= player_bar::COMPACT_UI_MAX_WIDTH;

        // Detect fullscreen occlusion (NowPlaying settled at >= 0.999 or opaque Splash)
        let np_raw = if self.state.current_track.is_some() {
            ctx.animate_bool_with_time(
                Id::new("now_playing_anim"),
                self.state.now_playing_open,
                MotionSpec::BASE_SEC,
            )
        } else {
            0.0
        };
        let np_anim = MotionSpec::ease_standard(np_raw);
        let np_animating = np_raw > 0.001 && np_raw < 0.999;
        let occluded_by_fullscreen = (self.state.now_playing_open
            && self.state.current_track.is_some()
            && np_anim >= 0.999)
            || self.state.splash_alpha >= 0.999;

        let is_seasonal = matches!(
            self.state.theme_id.as_str(),
            "winter" | "spring" | "summer" | "autumn"
        );
        let is_seasonal_visible =
            is_seasonal && !self.state.now_playing_open && !occluded_by_fullscreen;

        if !occluded_by_fullscreen {
            // 2. Desktop 248px Left Sidebar OR Responsive Mobile TopBar + 5-Tab Bottom Nav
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
                        egui::Order::Middle,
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
                // Top compact bar (`ABYSS` shimmer, account chip, Room w/ badge, Import, EQ, Settings)
                egui::TopBottomPanel::top("abyss_mobile_top_bar")
                    .exact_height(48.0)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::NONE
                            .fill(colors.bg_sidebar)
                            .stroke(Stroke::new(1.0_f32, colors.border))
                            .inner_margin(egui::Margin::symmetric(10, 6)),
                    )
                    .show(ctx, |ui| {
                        sidebar::show_mobile_top_bar(
                            ui,
                            &mut self.state,
                            &self.backend,
                            &self.shaders,
                            &colors,
                        );
                    });

                // Bottom 5-tab nav (`Главная`, `Поиск`, `Мне нравится`, `Статистика`, `Коллекция`)
                egui::TopBottomPanel::bottom("abyss_compact_nav")
                    .exact_height(58.0)
                    .show_separator_line(false)
                    .frame(
                        egui::Frame::NONE
                            .fill(colors.bg_sidebar)
                            .stroke(Stroke::new(1.0_f32, colors.border))
                            .inner_margin(egui::Margin::symmetric(8, 6)),
                    )
                    .show(ctx, |ui| {
                        let is_collection_active = matches!(
                            self.state.active_tab,
                            NavTab::Library | NavTab::Playlist(_)
                        );
                        let tabs = [
                            (
                                NavTab::Home,
                                Icon::Home,
                                "Главная",
                                self.state.active_tab == NavTab::Home,
                            ),
                            (
                                NavTab::Search,
                                Icon::Search,
                                "Поиск",
                                self.state.active_tab == NavTab::Search,
                            ),
                            (
                                NavTab::Favorites,
                                if self.state.active_tab == NavTab::Favorites {
                                    Icon::HeartFilled
                                } else {
                                    Icon::Heart
                                },
                                "Мне нравится",
                                self.state.active_tab == NavTab::Favorites,
                            ),
                            (
                                NavTab::Stats,
                                Icon::Stats,
                                "Статистика",
                                self.state.active_tab == NavTab::Stats,
                            ),
                            (
                                NavTab::Library,
                                Icon::Library,
                                "Коллекция",
                                is_collection_active,
                            ),
                        ];
                        let item_w = ui.available_width() / tabs.len() as f32;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (tab, ic, lbl, active) in tabs {
                                let (r, resp) =
                                    ui.allocate_exact_size(Vec2::new(item_w, 46.0), Sense::click());
                                let col = if active {
                                    colors.accent
                                } else if resp.hovered() {
                                    colors.text_primary
                                } else {
                                    colors.text_muted
                                };
                                draw_icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        Pos2::new(r.center().x, r.top() + 14.0),
                                        Vec2::splat(18.0),
                                    ),
                                    ic,
                                    col,
                                );
                                ui.painter().text(
                                    Pos2::new(r.center().x, r.bottom() - 8.0),
                                    Align2::CENTER_CENTER,
                                    lbl,
                                    FontRole::Micro.font_id(),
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

            // 3. Main Workspace (with TopSearchBar + ScrollKind::Vertical)
            let side_pad = if is_compact { 12 } else { 26 };
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::NONE
                        .fill(colors.bg_base)
                        .inner_margin(egui::Margin {
                            left: side_pad,
                            right: side_pad,
                            top: 8,
                            bottom: 0,
                        }),
                )
                .show(ctx, |ui| {
                    top_search_bar::show_top_search_bar(
                        ui,
                        &mut self.state,
                        &self.backend,
                        &self.shaders,
                        &colors,
                    );
                    ui.add_space(if is_compact { 10.0 } else { 16.0 });

                    let mut scroll_area = ScrollKind::Vertical
                        .area("main_content_scroll")
                        .auto_shrink([false, false]);
                    if self.scroll_to_top_requested {
                        scroll_area = scroll_area.vertical_scroll_offset(0.0);
                        self.scroll_to_top_requested = false;
                    }

                    let scroll_out = scroll_area.show(ui, |ui| {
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
                        ui.add_space(if is_compact { 148.0 } else { 116.0 });
                    });
                    self.main_scroll_offset_y = scroll_out.state.offset.y;
                });

            // 3b. Batched native seasonal particles overlay (non-interactive, skipped while room drawer animates)
            let room_anim_now = ctx
                .data(|d| d.get_temp::<bool>(Id::new("room_panel_animating")))
                .unwrap_or(false);
            if is_seasonal_visible && !room_anim_now {
                let screen = ctx.screen_rect();
                let s_rect = Rect::from_min_max(
                    Pos2::new(screen.left(), screen.top() + 34.0),
                    screen.max,
                );
                let time = ctx.input(|i| i.time) as f32;
                let sp = ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Middle,
                    Id::new("seasonal_particles_layer"),
                ));
                paint_seasonal_particles(
                    &sp,
                    s_rect,
                    &self.state.theme_id,
                    time,
                    self.state.is_light_theme,
                );
            }

            // 4. Floating Glass Player Dock + Scroll-to-Top + Floating Update & Handoff Banners
            player_bar::show_floating_player_dock(
                ctx,
                &mut self.state,
                &self.backend,
                &mut self.images,
                &self.shaders,
                &colors,
            );
            self.show_scroll_to_top_button(ctx, is_compact, &colors);
            self.show_floating_update_banner(ctx, is_compact, &colors);
            self.show_floating_handoff_banner(ctx, is_compact, &colors);
        }

        // 5. Overlays, Drawers, Modals, Toasts & Interactive Undo Toast
        overlays::show_all_overlays(
            ctx,
            &mut self.state,
            &self.backend,
            &mut self.images,
            &self.shaders,
            &colors,
        );
        widgets::paint_toasts(ctx, &self.state, &colors);
        self.show_undo_delete_playlist_toast(ctx, is_compact, &colors);

        // 6. True Tone Night Mode warm amber overlay (strictly non-interactive layer!)
        if self.state.is_night_mode {
            let screen = ctx.screen_rect();
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                Id::new("night_mode_filter"),
            ))
            .rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(255, 166, 74, 24),
            );
        }

        // 7. Rich SplashScreen (`state.splash_alpha > 0.01`, click dismisses when `state.is_ready`)
        if self.state.is_ready && self.state.splash_alpha > 0.0 {
            let dt = ctx.input(|i| i.stable_dt).min(0.05);
            self.state.splash_alpha = (self.state.splash_alpha - dt * 2.8).max(0.0);
        }
        if self.state.splash_alpha > 0.01 {
            let screen = ctx.screen_rect();
            let alpha_f = self.state.splash_alpha.clamp(0.0, 1.0);
            let a = (255.0 * alpha_f) as u8;
            let time = ctx.input(|i| i.time) as f32;
            let icon_tex_id = self
                .images
                .get_app_icon_variant(ctx, &self.state.app_icon_id)
                .map(|t| t.id());

            egui::Area::new(Id::new("abyss_splash_screen_overlay"))
                .order(egui::Order::Tooltip)
                .fixed_pos(screen.min)
                .show(ctx, |ui| {
                    let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(r, CornerRadius::ZERO, with_alpha(colors.bg_base, a));

                    // Ambient aura orbs
                    let c = r.center();
                    p.circle_filled(
                        Pos2::new(c.x - 42.0, c.y - 54.0),
                        160.0,
                        with_alpha(colors.accent, (26.0 * alpha_f) as u8),
                    );
                    p.circle_filled(
                        Pos2::new(c.x + 48.0, c.y - 26.0),
                        130.0,
                        with_alpha(colors.accent2, (20.0 * alpha_f) as u8),
                    );

                    // Medallion + ripples
                    let med_center = Pos2::new(c.x, c.y - 52.0);
                    let ripple = (time * 1.4).rem_euclid(1.0);
                    p.circle_stroke(
                        med_center,
                        40.0 + ripple * 24.0,
                        Stroke::new(
                            1.2_f32,
                            with_alpha(colors.accent, ((1.0 - ripple) * 90.0 * alpha_f) as u8),
                        ),
                    );
                    let med_r = Rect::from_center_size(med_center, Vec2::splat(72.0));
                    p.rect_filled(
                        med_r,
                        CornerRadius::same(20),
                        with_alpha(colors.bg_elevated, a),
                    );
                    p.rect_stroke(
                        med_r,
                        CornerRadius::same(20),
                        Stroke::new(1.0_f32, with_alpha(colors.border_hover, a)),
                        egui::StrokeKind::Inside,
                    );
                    if let Some(tid) = icon_tex_id {
                        p.image(
                            tid,
                            med_r.shrink(12.0),
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            with_alpha(Color32::WHITE, a),
                        );
                    }

                    // Title
                    p.text(
                        Pos2::new(c.x, c.y + 8.0),
                        Align2::CENTER_CENTER,
                        "ABYSS MUSIC",
                        FontId::new(24.0, egui::FontFamily::Name("extrabold".into())),
                        with_alpha(colors.text_primary, a),
                    );

                    // 5 Animated EQ Bars
                    for idx in 0..5 {
                        let phase = time * 4.8 + idx as f32 * 0.75;
                        let bh = 6.0 + (phase.sin() * 0.5 + 0.5) * 12.0;
                        let bx = c.x - 16.0 + idx as f32 * 8.0;
                        let bar_r = Rect::from_center_size(
                            Pos2::new(bx, c.y + 36.0),
                            Vec2::new(3.5, bh),
                        );
                        p.rect_filled(
                            bar_r,
                            CornerRadius::same(2),
                            with_alpha(colors.accent, a),
                        );
                    }

                    // Progress track
                    let tr_r =
                        Rect::from_center_size(Pos2::new(c.x, c.y + 58.0), Vec2::new(160.0, 4.0));
                    p.rect_filled(
                        tr_r,
                        CornerRadius::same(2),
                        with_alpha(colors.bg_elevated, a),
                    );
                    let prog_frac = if self.state.is_ready {
                        1.0
                    } else {
                        0.35 + 0.5 * ((time * 1.8).sin() * 0.5 + 0.5)
                    };
                    p.rect_filled(
                        Rect::from_min_size(
                            tr_r.min,
                            Vec2::new(tr_r.width() * prog_frac, tr_r.height()),
                        ),
                        CornerRadius::same(2),
                        with_alpha(colors.accent, a),
                    );

                    p.text(
                        Pos2::new(c.x, c.y + 78.0),
                        Align2::CENTER_CENTER,
                        &self.state.splash_status,
                        FontId::proportional(12.5),
                        with_alpha(colors.text_secondary, a),
                    );

                    if self.state.is_ready {
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            self.state.splash_alpha = 0.0;
                        }
                    }
                });
            ctx.request_repaint();
        }

        // 8. Adaptive VSync-locked refresh scheduler (never spins at max Hz when idle or paused)
        let pointer_moving = ctx.input(|i| i.pointer.delta().length_sq() > 0.01);
        let pointer_down = ctx.input(|i| i.pointer.any_down());
        let room_animating = ctx
            .data(|d| d.get_temp::<bool>(Id::new("room_panel_animating")))
            .unwrap_or(false);
        let queue_animating = ctx
            .data(|d| d.get_temp::<bool>(Id::new("queue_drawer_animating")))
            .unwrap_or(false);
        let karaoke_visible = !is_compact
            && !self.state.mini_ticker_hidden
            && self.state.current_track.is_some()
            && self.state.lyrics.is_synced
            && !occluded_by_fullscreen;
        let needs_vsync = !self.hidden_to_tray
            && (room_animating
                || queue_animating
                || np_animating
                || pointer_down
                || pointer_moving
                || (self.state.now_playing_open && self.state.playback.is_playing)
                || (karaoke_visible && self.state.playback.is_playing)
                || is_seasonal_visible
                || self.state.splash_alpha > 0.01
                || self.state.tab_changed_at.elapsed().as_millis() < 350
                || self.state.is_loading_stream
                || self.state.wave_loading
                || self.state.is_searching);

        if needs_vsync {
            ctx.request_repaint();
        } else if self.hidden_to_tray {
            let interval_ms =
                if self.state.playback.is_playing || self.state.room_snapshot.is_some() {
                    250
                } else {
                    1000
                };
            ctx.request_repaint_after(Duration::from_millis(interval_ms));
        } else if self.state.playback.is_playing {
            ctx.request_repaint_after(Duration::from_millis(66));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        #[cfg(target_os = "windows")]
        {
            let _ = self.tray_icon.take();
        }
        self.state.flush_before_exit(&self.backend);
        if let Some(gl) = gl {
            crate::ui::shaders::destroy_shaders(&self.shaders, gl);
        }
    }
}
