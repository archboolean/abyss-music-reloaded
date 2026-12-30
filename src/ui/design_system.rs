use std::sync::OnceLock;

use egui::{Color32, CornerRadius, FontFamily, FontId, Frame, Id, Margin, RichText, ScrollArea, Stroke, Ui};

use crate::ui::theme::{blend, with_alpha, AbyssColors};

pub fn font_regular() -> FontFamily {
    static F: OnceLock<FontFamily> = OnceLock::new();
    F.get_or_init(|| FontFamily::Name("regular".into())).clone()
}

pub fn font_medium() -> FontFamily {
    static F: OnceLock<FontFamily> = OnceLock::new();
    F.get_or_init(|| FontFamily::Name("medium".into())).clone()
}

pub fn font_semibold() -> FontFamily {
    static F: OnceLock<FontFamily> = OnceLock::new();
    F.get_or_init(|| FontFamily::Name("semibold".into())).clone()
}

pub fn font_bold() -> FontFamily {
    static F: OnceLock<FontFamily> = OnceLock::new();
    F.get_or_init(|| FontFamily::Name("bold".into())).clone()
}

pub fn font_extrabold() -> FontFamily {
    static F: OnceLock<FontFamily> = OnceLock::new();
    F.get_or_init(|| FontFamily::Name("extrabold".into())).clone()
}

/// Exact port of `src/shared/design_system.ts` & `src/styles/design_system.css`

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollKind {
    /// Standard vertical scroll with thin subtle scrollbar (`ds-scroll-y`)
    Vertical,
    /// Vertical scroll with hidden scrollbar (`ds-scroll-y-hidden` — sidebar, lists)
    VerticalClean,
    /// Horizontal scroll with hidden scrollbar (`ds-scroll-x` — cards, chips)
    Horizontal,
    /// Smooth lyrics scroll (`ds-scroll-lyrics`)
    Lyrics,
    /// Bounded modal scroll (`ds-scroll-modal`)
    Modal,
}

impl ScrollKind {
    pub fn area(self, id: impl std::hash::Hash) -> ScrollArea {
        match self {
            ScrollKind::Vertical => ScrollArea::vertical()
                .id_salt(id)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded),
            ScrollKind::VerticalClean | ScrollKind::Lyrics => ScrollArea::vertical()
                .id_salt(id)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden),
            ScrollKind::Horizontal => ScrollArea::horizontal()
                .id_salt(id)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden),
            ScrollKind::Modal => ScrollArea::vertical()
                .id_salt(id)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotionPreset {
    FadeUp,
    ModalIn,
    ToastIn,
    InteractivePress,
}

pub struct MotionSpec;

impl MotionSpec {
    pub const FAST_SEC: f32 = 0.15;
    pub const BASE_SEC: f32 = 0.22;
    pub const SLOW_SEC: f32 = 0.30;

    /// Exact CSS `cubic-bezier(0.22, 1.0, 0.36, 1.0)` curve (calm deceleration, zero overshoot)
    pub fn ease_standard(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        // Accurate cubic-bezier(0.22, 1, 0.36, 1) evaluation via Newton-Raphson on X
        let mut u = t;
        for _ in 0..4 {
            let x = 3.0 * (1.0 - u) * (1.0 - u) * u * 0.22
                + 3.0 * (1.0 - u) * u * u * 0.36
                + u * u * u;
            let dx = 3.0 * (1.0 - u) * (1.0 - u) * 0.22
                + 6.0 * (1.0 - u) * u * (0.36 - 0.22)
                + 3.0 * u * u * (1.0 - 0.36);
            if dx.abs() < 1e-5 {
                break;
            }
            u = (u - (x - t) / dx).clamp(0.0, 1.0);
        }
        3.0 * (1.0 - u) * (1.0 - u) * u * 1.0 + 3.0 * (1.0 - u) * u * u * 1.0 + u * u * u
    }

    pub fn duration_for(preset: MotionPreset) -> f32 {
        match preset {
            MotionPreset::FadeUp => Self::BASE_SEC,
            MotionPreset::ModalIn => Self::BASE_SEC,
            MotionPreset::ToastIn => Self::FAST_SEC,
            MotionPreset::InteractivePress => Self::FAST_SEC,
        }
    }

    pub fn animate_bool(ui: &Ui, id: Id, value: bool, preset: MotionPreset) -> f32 {
        let raw = ui
            .ctx()
            .animate_bool_with_time(id, value, Self::duration_for(preset));
        Self::ease_standard(raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRole {
    Hero,    // 32px Bold
    Title,   // 22px Bold
    Section, // 18px Semibold
    Card,    // 14px Semibold
    Body,    // 14px Medium/Regular
    Caption, // 12.5px
    Micro,   // 11.5px
    Eyebrow, // 12.5px Semibold muted
    Tabular, // 12px tabular timestamps
}

impl FontRole {
    pub fn font_id(self) -> FontId {
        match self {
            FontRole::Hero => FontId::new(32.0, font_bold()),
            FontRole::Title => FontId::new(22.0, font_bold()),
            FontRole::Section => FontId::new(18.0, font_semibold()),
            FontRole::Card => FontId::new(14.0, font_semibold()),
            FontRole::Body => FontId::new(14.0, FontFamily::Proportional),
            FontRole::Caption => FontId::new(12.5, FontFamily::Proportional),
            FontRole::Micro => FontId::new(11.5, FontFamily::Proportional),
            FontRole::Eyebrow => FontId::new(12.5, font_semibold()),
            FontRole::Tabular => FontId::new(11.5, FontFamily::Monospace),
        }
    }

    pub fn text(self, s: impl Into<String>, color: Color32) -> RichText {
        RichText::new(s).font(self.font_id()).color(color)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadiusToken {
    Xs,   // 6px
    Sm,   // 10px
    Md,   // 14px
    Lg,   // 18px
    Xl,   // 22px
    Pill, // 999px (clamped to half height)
}

impl RadiusToken {
    pub const fn px(self) -> f32 {
        match self {
            RadiusToken::Xs => 6.0,
            RadiusToken::Sm => 10.0,
            RadiusToken::Md => 14.0,
            RadiusToken::Lg => 18.0,
            RadiusToken::Xl => 22.0,
            RadiusToken::Pill => 999.0,
        }
    }

    pub const fn corner(self) -> CornerRadius {
        match self {
            RadiusToken::Xs => CornerRadius::same(6),
            RadiusToken::Sm => CornerRadius::same(10),
            RadiusToken::Md => CornerRadius::same(14),
            RadiusToken::Lg => CornerRadius::same(18),
            RadiusToken::Xl => CornerRadius::same(22),
            RadiusToken::Pill => CornerRadius::same(255),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceRole {
    Glass,
    Card,
    Elevated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderKind {
    None,
    Subtle,
    Glow,
    Active,
}

impl BorderKind {
    pub fn color(self, colors: &AbyssColors, hover_t: f32) -> Color32 {
        match self {
            BorderKind::None => Color32::TRANSPARENT,
            BorderKind::Subtle => colors.border,
            BorderKind::Glow => blend(colors.border, colors.border_hover, hover_t),
            BorderKind::Active => blend(with_alpha(colors.accent, 140), colors.border_hover, 0.25),
        }
    }

    pub fn stroke(self, colors: &AbyssColors, hover_t: f32) -> Stroke {
        if self == BorderKind::None {
            Stroke::NONE
        } else {
            Stroke::new(1.0_f32, self.color(colors, hover_t))
        }
    }
}

impl SurfaceRole {
    pub fn fill(self, colors: &AbyssColors) -> Color32 {
        match self {
            SurfaceRole::Glass => colors.bg_glass,
            SurfaceRole::Card => colors.bg_surface,
            SurfaceRole::Elevated => colors.bg_elevated,
        }
    }

    pub fn frame(self, colors: &AbyssColors, border: BorderKind, radius: RadiusToken, margin: Margin) -> Frame {
        Frame::NONE
            .fill(self.fill(colors))
            .stroke(border.stroke(colors, 0.0))
            .corner_radius(radius.corner())
            .inner_margin(margin)
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZLayer {
    Dock,
    Banner,
    Overlay,
    Modal,
    Titlebar,
    Toast,
    Night,
    Splash,
}
