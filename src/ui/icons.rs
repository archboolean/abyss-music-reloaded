use std::cell::RefCell;

use egui::{Color32, ColorImage, Painter, Pos2, Rect, TextureHandle, TextureOptions};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    Play,
    Pause,
    Next,
    Prev,
    Heart,
    HeartFilled,
    Shuffle,
    Repeat,
    RepeatOne,
    Volume,
    VolumeMute,
    Sliders,
    Queue,
    Lyrics,
    Wave,
    Room,
    Settings,
    Home,
    Search,
    Library,
    Stats,
    Plus,
    Folder,
    Download,
    Share,
    Trash,
    Close,
    Minimize,
    Maximize,
    Back,
    Sun,
    Moon,
    Music,
    Expand,
    Globe,
    Clock,
    Sparkles,
    ChevronDown,
    ThumbsDown,
    ListPlus,
    HardDrive,
    Explicit,
    User,
    UserCheck,
    Palette,
    LogIn,
    LogOut,
    RotateCcw,
    RefreshCw,
    ShieldCheck,
    Check,
    ArrowUpDown,
    Archive,
    Users,
}

impl Icon {
    pub const COUNT: usize = 54;

    #[inline]
    pub const fn as_index(self) -> usize {
        match self {
            Icon::Play => 0,
            Icon::Pause => 1,
            Icon::Next => 2,
            Icon::Prev => 3,
            Icon::Heart => 4,
            Icon::HeartFilled => 5,
            Icon::Shuffle => 6,
            Icon::Repeat => 7,
            Icon::RepeatOne => 8,
            Icon::Volume => 9,
            Icon::VolumeMute => 10,
            Icon::Sliders => 11,
            Icon::Queue => 12,
            Icon::Lyrics => 13,
            Icon::Wave => 14,
            Icon::Room => 15,
            Icon::Settings => 16,
            Icon::Home => 17,
            Icon::Search => 18,
            Icon::Library => 19,
            Icon::Stats => 20,
            Icon::Plus => 21,
            Icon::Folder => 22,
            Icon::Download => 23,
            Icon::Share => 24,
            Icon::Trash => 25,
            Icon::Close => 26,
            Icon::Minimize => 27,
            Icon::Maximize => 28,
            Icon::Back => 29,
            Icon::Sun => 30,
            Icon::Moon => 31,
            Icon::Music => 32,
            Icon::Expand => 33,
            Icon::Globe => 34,
            Icon::Clock => 35,
            Icon::Sparkles => 36,
            Icon::ChevronDown => 37,
            Icon::ThumbsDown => 38,
            Icon::ListPlus => 39,
            Icon::HardDrive => 40,
            Icon::Explicit => 41,
            Icon::User => 42,
            Icon::UserCheck => 43,
            Icon::Palette => 44,
            Icon::LogIn => 45,
            Icon::LogOut => 46,
            Icon::RotateCcw => 47,
            Icon::RefreshCw => 48,
            Icon::ShieldCheck => 49,
            Icon::Check => 50,
            Icon::ArrowUpDown => 51,
            Icon::Archive => 52,
            Icon::Users => 53,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BrandIcon {
    YandexMusic,
    Spotify,
    SoundCloud,
    Telegram,
}

impl BrandIcon {
    pub const COUNT: usize = 4;

    #[inline]
    pub const fn as_index(self) -> usize {
        match self {
            BrandIcon::YandexMusic => 0,
            BrandIcon::Spotify => 1,
            BrandIcon::SoundCloud => 2,
            BrandIcon::Telegram => 3,
        }
    }
}

fn lucide_svg(icon: Icon) -> &'static str {
    match icon {
        Icon::Play => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M6.2 3.8c-.9-.54-2.0.12-2.0 1.18v14.04c0 1.06 1.1 1.72 2.0 1.18l12.2-7.02c.9-.52.9-1.84 0-2.36L6.2 3.8Z"/></svg>"##,
        Icon::Pause => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><rect x="5.5" y="4.25" width="5.2" height="15.5" rx="1.6"/><rect x="13.3" y="4.25" width="5.2" height="15.5" rx="1.6"/></svg>"##,
        Icon::Next => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><polygon points="6 5 16 12 6 19 6 5"/><line x1="18.5" y1="5.5" x2="18.5" y2="18.5"/></svg>"##,
        Icon::Prev => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round"><polygon points="18 19 8 12 18 5 18 19"/><line x1="5.5" y1="18.5" x2="5.5" y2="5.5"/></svg>"##,
        Icon::Heart => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/></svg>"##,
        Icon::HeartFilled => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#FFFFFF"><path d="M19 14c1.49-1.46 3-3.21 3-5.5A5.5 5.5 0 0 0 16.5 3c-1.76 0-3 .5-4.5 2-1.5-1.5-2.74-2-4.5-2A5.5 5.5 0 0 0 2 8.5c0 2.3 1.5 4.05 3 5.5l7 7Z"/></svg>"##,
        Icon::Shuffle => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m18 14 4 4-4 4"/><path d="m18 2 4 4-4 4"/><path d="M2 18h1.973a4 4 0 0 0 3.3-1.7l5.454-8.6a4 4 0 0 1 3.3-1.7H22"/><path d="M2 6h1.972a4 4 0 0 1 3.6 2.2"/><path d="M22 18h-6.041a4 4 0 0 1-3.3-1.8l-.359-.45"/></svg>"##,
        Icon::Repeat => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/></svg>"##,
        Icon::RepeatOne => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m17 2 4 4-4 4"/><path d="M3 11v-1a4 4 0 0 1 4-4h14"/><path d="m7 22-4-4 4-4"/><path d="M21 13v1a4 4 0 0 1-4 4H3"/><path d="M11 10h1v4"/></svg>"##,
        Icon::Volume => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/><path d="M19.364 18.364a9 9 0 0 0 0-12.728"/></svg>"##,
        Icon::VolumeMute => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><line x1="22" y1="9" x2="16" y2="15"/><line x1="16" y1="9" x2="22" y2="15"/></svg>"##,
        Icon::Sliders => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><line x1="4" x2="4" y1="21" y2="14"/><line x1="4" x2="4" y1="10" y2="3"/><line x1="12" x2="12" y1="21" y2="12"/><line x1="12" x2="12" y1="8" y2="3"/><line x1="20" x2="20" y1="21" y2="16"/><line x1="20" x2="20" y1="12" y2="3"/><line x1="2" x2="6" y1="14" y2="14"/><line x1="10" x2="14" y1="8" y2="8"/><line x1="18" x2="22" y1="16" y2="16"/></svg>"##,
        Icon::Queue => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15V6"/><path d="M18.5 18a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5Z"/><path d="M12 12H3"/><path d="M16 6H3"/><path d="M12 18H3"/></svg>"##,
        Icon::Lyrics => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m11 7.601-5.994 8.19a1 1 0 0 0 .1 1.298l.817.818a1 1 0 0 0 1.314.087L15.09 12"/><path d="M16.5 21.174C15.5 20.5 14.372 20 13 20c-2.058 0-3.928 2.356-6 2-2.072-.356-2.775-3.369-1.5-4.5"/><circle cx="16" cy="7" r="5"/></svg>"##,
        Icon::Wave => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M2 12h2l2-5 3 10 3-12 3 14 2-7h5"/></svg>"##,
        Icon::Room => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3"/></svg>"##,
        Icon::Settings => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>"##,
        Icon::Home => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .709-1.528l7-5.999a2 2 0 0 1 2.582 0l7 5.999A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>"##,
        Icon::Search => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/></svg>"##,
        Icon::Library => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m16 6 4 14"/><path d="M12 6v14"/><path d="M8 8v12"/><path d="M4 4v16"/></svg>"##,
        Icon::Stats => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 3v18h18"/><path d="M18 17V9"/><path d="M13 17V5"/><path d="M8 17v-3"/></svg>"##,
        Icon::Plus => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/><path d="M12 5v14"/></svg>"##,
        Icon::Folder => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>"##,
        Icon::Download => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><polyline points="7 10 12 15 17 10"/><line x1="12" y1="15" x2="12" y2="3"/></svg>"##,
        Icon::Share => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="18" cy="5" r="3"/><circle cx="6" cy="12" r="3"/><circle cx="18" cy="19" r="3"/><line x1="8.59" y1="13.51" x2="15.42" y2="17.49"/><line x1="15.41" y1="6.51" x2="8.59" y2="10.49"/></svg>"##,
        Icon::Trash => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6h18"/><path d="M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6"/><path d="M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2"/><line x1="10" x2="10" y1="11" y2="17"/><line x1="14" x2="14" y1="11" y2="17"/></svg>"##,
        Icon::Close => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>"##,
        Icon::Minimize => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14"/></svg>"##,
        Icon::Maximize => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="16" height="16" rx="2.5"/></svg>"##,
        Icon::Back => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>"##,
        Icon::Sun => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/></svg>"##,
        Icon::Moon => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"/></svg>"##,
        Icon::Music => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l12-2v13"/><circle cx="6" cy="18" r="3"/><circle cx="18" cy="16" r="3"/></svg>"##,
        Icon::Expand => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m18 15-6-6-6 6"/></svg>"##,
        Icon::Globe => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20"/><path d="M2 12h20"/></svg>"##,
        Icon::Clock => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><polyline points="12 6 12 12 16 14"/></svg>"##,
        Icon::Sparkles => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z"/><path d="M20 3v4"/><path d="M22 5h-4"/><path d="M4 17v2"/><path d="M5 18H3"/></svg>"##,
        Icon::ChevronDown => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"##,
        Icon::ThumbsDown => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M17 14V2"/><path d="M9 18.12 10 14H4.17a2 2 0 0 1-1.92-2.56l2.33-8A2 2 0 0 1 6.5 2H20a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-2.76a2 2 0 0 0-1.79 1.11L12 22a3.13 3.13 0 0 1-3-3.88Z"/></svg>"##,
        Icon::ListPlus => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M11 12H3"/><path d="M16 6H3"/><path d="M16 18H3"/><path d="M18 9v6"/><path d="M21 12h-6"/></svg>"##,
        Icon::HardDrive => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><line x1="22" x2="2" y1="12" y2="12"/><path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z"/><line x1="6" x2="6.01" y1="16" y2="16"/><line x1="10" x2="10.01" y1="16" y2="16"/></svg>"##,
        Icon::Explicit => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none"><rect x="0.75" y="0.75" width="14.5" height="14.5" rx="3.25" fill="#FFFFFF" fill-opacity="0.16" stroke="#FFFFFF" stroke-opacity="0.34" stroke-width="1.1"/><path d="M5.25 4.25H10.9V5.7H6.85V7.3H10.35V8.7H6.85V10.3H10.95V11.75H5.25V4.25Z" fill="#FFFFFF"/></svg>"##,
        Icon::User => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/></svg>"##,
        Icon::UserCheck => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><polyline points="16 11 18 13 22 9"/></svg>"##,
        Icon::Palette => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="13.5" cy="6.5" r=".5" fill="#FFFFFF"/><circle cx="17.5" cy="10.5" r=".5" fill="#FFFFFF"/><circle cx="8.5" cy="7.5" r=".5" fill="#FFFFFF"/><circle cx="6.5" cy="12.5" r=".5" fill="#FFFFFF"/><path d="M12 2C6.5 2 2 6.5 2 12s4.5 10 10 10c.926 0 1.648-.746 1.648-1.688 0-.437-.18-.835-.437-1.125-.29-.289-.438-.652-.438-1.125a1.64 1.64 0 0 1 1.668-1.668h1.996c3.051 0 5.555-2.503 5.555-5.554C21.965 6.012 17.461 2 12 2z"/></svg>"##,
        Icon::LogIn => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4"/><polyline points="10 17 15 12 10 7"/><line x1="15" x2="3" y1="12" y2="12"/></svg>"##,
        Icon::LogOut => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><polyline points="16 17 21 12 16 7"/><line x1="21" x2="9" y1="12" y2="12"/></svg>"##,
        Icon::RotateCcw => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/></svg>"##,
        Icon::RefreshCw => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/><path d="M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16"/><path d="M8 16H3v5"/></svg>"##,
        Icon::ShieldCheck => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/></svg>"##,
        Icon::Check => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 6 9 17l-5-5"/></svg>"##,
        Icon::ArrowUpDown => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="m21 16-4 4-4-4"/><path d="M17 20V4"/><path d="m3 8 4-4 4 4"/><path d="M7 4v16"/></svg>"##,
        Icon::Archive => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/></svg>"##,
        Icon::Users => r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#FFFFFF" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><path d="M16 3.13a4 4 0 0 1 0 7.75"/></svg>"##,
    }
}

fn brand_svg(brand: BrandIcon) -> (&'static str, u32, u32) {
    match brand {
        BrandIcon::YandexMusic => (
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><path fill="#FFCC00" d="M12 1.25L14.1 8.15L19.6 2.9L15.85 9.5L22.75 8.55L16.35 12.0L22.15 16.45L15.05 14.5L16.65 21.85L12.0 15.85L7.15 22.1L8.95 14.75L1.85 16.9L7.45 12.0L1.25 8.25L8.35 9.3L4.95 3.1L10.25 8.2Z"/></svg>"##,
            48,
            48,
        ),
        BrandIcon::Spotify => (
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="11.4" fill="#1ED760"/><path d="M6.2 8.9c3.85-1.2 8.3-.9 11.75 1.0" stroke="#0B0F0C" stroke-width="2.35" stroke-linecap="round"/><path d="M7.15 12.8c3.2-.98 6.85-.72 9.7.82" stroke="#0B0F0C" stroke-width="2.05" stroke-linecap="round"/><path d="M8.05 16.5c2.5-.76 5.3-.56 7.55.66" stroke="#0B0F0C" stroke-width="1.8" stroke-linecap="round"/></svg>"##,
            48,
            48,
        ),
        BrandIcon::SoundCloud => (
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 18" fill="none"><g fill="#FF5500"><path d="M14.6 16.5h11.8a4.35 4.35 0 0 0 .4-8.68A6.45 6.45 0 0 0 14.95 5.2a1.15 1.15 0 0 0-.35.85v9.4a1.05 1.05 0 0 0 0 1.05Z"/><rect x="10.2" y="6.8" width="2.45" height="9.7" rx="1.22"/><rect x="5.9" y="9.0" width="2.45" height="7.5" rx="1.22"/><rect x="1.6" y="11.2" width="2.45" height="5.3" rx="1.22"/></g></svg>"##,
            64,
            36,
        ),
        BrandIcon::Telegram => (
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none"><circle cx="12" cy="12" r="11.4" fill="#2AABEE"/><path fill="#FFFFFF" d="M17.35 7.45c.14-.55-.38-.95-.88-.74L5.55 11.1c-.56.23-.54 1.03.03 1.22l2.78.92 1.06 3.34c.14.43.7.56 1.01.24l1.52-1.58 2.98 2.2c.41.3 1 .08 1.11-.42l1.31-9.57zm-2.38 2.02-4.62 4.18-.23 2.08-.77-2.44 5.62-3.82z"/></svg>"##,
            48,
            48,
        ),
    }
}

fn rasterize_svg(svg_str: &str, w: u32, h: u32) -> Option<ColorImage> {
    let opt = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_str(svg_str, &opt).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    let sx = w as f32 / tree.size().width();
    let sy = h as f32 / tree.size().height();
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    Some(ColorImage::from_rgba_premultiplied(
        [w as usize, h as usize],
        pixmap.data(),
    ))
}

thread_local! {
    static ICON_CACHE: RefCell<Vec<Option<TextureHandle>>> = RefCell::new(vec![None; Icon::COUNT]);
    static BRAND_CACHE: RefCell<Vec<Option<TextureHandle>>> = RefCell::new(vec![None; BrandIcon::COUNT]);
}

pub fn draw_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let idx = icon.as_index();
    let tex_id = ICON_CACHE.with(|cell| {
        if let Some(tex) = cell.borrow().get(idx).and_then(|o| o.as_ref()) {
            return Some(tex.id());
        }
        if let Some(img) = rasterize_svg(lucide_svg(icon), 64, 64) {
            let tex = painter.ctx().load_texture(
                format!("lucide_{:?}", icon),
                img,
                TextureOptions::LINEAR,
            );
            let id = tex.id();
            let mut cache = cell.borrow_mut();
            if idx < cache.len() {
                cache[idx] = Some(tex);
            }
            Some(id)
        } else {
            None
        }
    });

    if let Some(tid) = tex_id {
        painter.image(
            tid,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            color,
        );
    }
}

pub fn draw_brand_icon(painter: &Painter, rect: Rect, brand: BrandIcon) {
    draw_brand_icon_tinted(painter, rect, brand, Color32::WHITE);
}

pub fn draw_brand_icon_tinted(painter: &Painter, rect: Rect, brand: BrandIcon, tint: Color32) {
    let idx = brand.as_index();
    let tex_id = BRAND_CACHE.with(|cell| {
        if let Some(tex) = cell.borrow().get(idx).and_then(|o| o.as_ref()) {
            return Some(tex.id());
        }
        let (svg, w, h) = brand_svg(brand);
        if let Some(img) = rasterize_svg(svg, w, h) {
            let tex = painter.ctx().load_texture(
                format!("brand_{:?}", brand),
                img,
                TextureOptions::LINEAR,
            );
            let id = tex.id();
            let mut cache = cell.borrow_mut();
            if idx < cache.len() {
                cache[idx] = Some(tex);
            }
            Some(id)
        } else {
            None
        }
    });

    if let Some(tid) = tex_id {
        painter.image(
            tid,
            rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            tint,
        );
    }
}

/// Exact 1:1 port of `TrackSourceBadge` from `brand_icons.tsx`
pub fn draw_track_source_badge(
    painter: &Painter,
    center: Pos2,
    size: f32,
    track: &crate::backend::models::TrackItem,
    local_color: Color32,
) -> f32 {
    let origin = track.origin_source.as_deref().unwrap_or_else(|| {
        if track.source_type == "spotify"
            || track.audio_url.starts_with("sp://")
            || track.id.starts_with("sp-")
        {
            "spotify"
        } else if track.source_type == "soundcloud"
            || track.audio_url.starts_with("sc://")
            || track.id.starts_with("sc-")
        {
            "soundcloud"
        } else if track.source_type == "local" || track.id.starts_with("local-") {
            "local"
        } else {
            "yandex"
        }
    });

    match origin {
        "spotify" => {
            let r = Rect::from_center_size(center, egui::Vec2::splat(size));
            draw_brand_icon(painter, r, BrandIcon::Spotify);
            size
        }
        "soundcloud" => {
            let w = (size * 1.46).round();
            let h = (size * 0.86).round();
            let r = Rect::from_center_size(center, egui::Vec2::new(w, h));
            draw_brand_icon(painter, r, BrandIcon::SoundCloud);
            w
        }
        "local" => {
            let s = (size - 1.0).max(11.0);
            let r = Rect::from_center_size(center, egui::Vec2::splat(s));
            draw_icon(painter, r, Icon::HardDrive, local_color);
            s
        }
        _ => {
            let r = Rect::from_center_size(center, egui::Vec2::splat(size));
            draw_brand_icon(painter, r, BrandIcon::YandexMusic);
            size
        }
    }
}
