use crate::events::{BackendEvent, EventBus};

/// Starts background global hotkeys listener (Windows):
/// - Ctrl + Alt + Space : Play / Pause
/// - Ctrl + Alt + Right : Next track
/// - Ctrl + Alt + Left  : Previous track
pub fn start_global_hotkeys(bus: EventBus) {
    #[cfg(target_os = "windows")]
    std::thread::spawn(move || {
        use std::mem::zeroed;

        const MOD_ALT: u32 = 0x0001;
        const MOD_CONTROL: u32 = 0x0002;
        const MOD_NOREPEAT: u32 = 0x4000;
        const WM_HOTKEY: u32 = 0x0312;

        const VK_SPACE: u32 = 0x20;
        const VK_LEFT: u32 = 0x25;
        const VK_RIGHT: u32 = 0x27;

        const ID_TOGGLE: i32 = 1;
        const ID_NEXT: i32 = 2;
        const ID_PREV: i32 = 3;

        #[repr(C)]
        #[allow(clippy::upper_case_acronyms)]
        struct POINT {
            x: i32,
            y: i32,
        }

        #[repr(C)]
        #[allow(clippy::upper_case_acronyms)]
        struct MSG {
            hwnd: isize,
            message: u32,
            w_param: usize,
            l_param: isize,
            time: u32,
            pt: POINT,
        }

        #[link(name = "user32")]
        extern "system" {
            fn RegisterHotKey(h_wnd: isize, id: i32, fs_modifiers: u32, vk: u32) -> i32;
            fn UnregisterHotKey(h_wnd: isize, id: i32) -> i32;
            fn GetMessageW(lp_msg: *mut MSG, h_wnd: isize, min: u32, max: u32) -> i32;
        }

        let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        unsafe {
            let _ = RegisterHotKey(0, ID_TOGGLE, mods, VK_SPACE);
            let _ = RegisterHotKey(0, ID_NEXT, mods, VK_RIGHT);
            let _ = RegisterHotKey(0, ID_PREV, mods, VK_LEFT);

            let mut msg: MSG = zeroed();
            while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                if msg.message == WM_HOTKEY {
                    match msg.w_param as i32 {
                        ID_TOGGLE => bus.send(BackendEvent::MediaControl("toggle".to_string())),
                        ID_NEXT => bus.send(BackendEvent::MediaControl("next".to_string())),
                        ID_PREV => bus.send(BackendEvent::MediaControl("previous".to_string())),
                        _ => {}
                    }
                }
            }

            let _ = UnregisterHotKey(0, ID_TOGGLE);
            let _ = UnregisterHotKey(0, ID_NEXT);
            let _ = UnregisterHotKey(0, ID_PREV);
        }
    });

    #[cfg(not(target_os = "windows"))]
    let _ = bus;
}
