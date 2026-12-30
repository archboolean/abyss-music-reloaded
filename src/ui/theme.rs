use egui::{Color32, CornerRadius, Stroke, Style, Visuals};

#[derive(Debug, Clone, Copy)]
pub struct ThemePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub accent: Color32,
    pub accent2: Color32,
    pub bg_base: Color32,
    pub sidebar_top: Color32,
}

pub const fn hex(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Exact 1:1 24 presets matching `src/shared/themes.ts`
pub const THEME_PRESETS: &[ThemePreset] = &[
    ThemePreset { id: "obsidian", name: "Obsidian", accent: hex(0xff, 0xff, 0xff), accent2: hex(0x8e, 0x8e, 0x9e), bg_base: hex(0x09, 0x09, 0x0b), sidebar_top: hex(0x13, 0x13, 0x16) },
    ThemePreset { id: "abyss-violet", name: "Abyss Violet", accent: hex(0xa8, 0x55, 0xf7), accent2: hex(0x63, 0x66, 0xf1), bg_base: hex(0x0a, 0x08, 0x10), sidebar_top: hex(0x15, 0x11, 0x20) },
    ThemePreset { id: "crimson", name: "Crimson Night", accent: hex(0xf4, 0x3f, 0x5e), accent2: hex(0xfb, 0x71, 0x85), bg_base: hex(0x0d, 0x08, 0x0a), sidebar_top: hex(0x1a, 0x10, 0x14) },
    ThemePreset { id: "cyber-cyan", name: "Cyber Cyan", accent: hex(0x22, 0xd3, 0xee), accent2: hex(0x3b, 0x82, 0xf6), bg_base: hex(0x07, 0x0b, 0x0e), sidebar_top: hex(0x0f, 0x17, 0x1d) },
    ThemePreset { id: "emerald", name: "Emerald Pulse", accent: hex(0x10, 0xb9, 0x81), accent2: hex(0x6e, 0xe7, 0xb7), bg_base: hex(0x07, 0x0c, 0x0a), sidebar_top: hex(0x0f, 0x1a, 0x15) },
    ThemePreset { id: "sakura", name: "Sakura Dark", accent: hex(0xf4, 0x72, 0xb6), accent2: hex(0xc0, 0x84, 0xfc), bg_base: hex(0x0d, 0x09, 0x0c), sidebar_top: hex(0x1a, 0x12, 0x18) },
    ThemePreset { id: "solar-gold", name: "Solar Gold", accent: hex(0xf5, 0x9e, 0x0b), accent2: hex(0xfd, 0xe6, 0x8a), bg_base: hex(0x0c, 0x0a, 0x07), sidebar_top: hex(0x1a, 0x16, 0x0f) },
    ThemePreset { id: "arctic", name: "Arctic Ice", accent: hex(0xba, 0xe6, 0xfd), accent2: hex(0x60, 0xa5, 0xfa), bg_base: hex(0x08, 0x0b, 0x0f), sidebar_top: hex(0x11, 0x17, 0x20) },
    ThemePreset { id: "sunset", name: "Sunset Vapor", accent: hex(0xfb, 0x92, 0x3c), accent2: hex(0xec, 0x48, 0x99), bg_base: hex(0x0e, 0x09, 0x0a), sidebar_top: hex(0x1c, 0x12, 0x15) },
    ThemePreset { id: "toxic-lime", name: "Toxic Lime", accent: hex(0xa3, 0xe6, 0x35), accent2: hex(0x4a, 0xde, 0x80), bg_base: hex(0x09, 0x0c, 0x07), sidebar_top: hex(0x14, 0x1a, 0x0f) },
    ThemePreset { id: "indigo", name: "Royal Indigo", accent: hex(0x81, 0x8c, 0xf8), accent2: hex(0x38, 0xbd, 0xf8), bg_base: hex(0x08, 0x09, 0x10), sidebar_top: hex(0x11, 0x14, 0x24) },
    ThemePreset { id: "blood-orange", name: "Blood Orange", accent: hex(0xef, 0x44, 0x44), accent2: hex(0xf9, 0x73, 0x16), bg_base: hex(0x0e, 0x08, 0x07), sidebar_top: hex(0x1c, 0x11, 0x0f) },
    ThemePreset { id: "oceanic", name: "Oceanic", accent: hex(0x14, 0xb8, 0xa6), accent2: hex(0x0e, 0xa5, 0xe9), bg_base: hex(0x07, 0x0b, 0x0d), sidebar_top: hex(0x0e, 0x17, 0x1b) },
    ThemePreset { id: "lavender", name: "Lavender Haze", accent: hex(0xd8, 0xb4, 0xfe), accent2: hex(0xf0, 0xab, 0xfc), bg_base: hex(0x0b, 0x09, 0x0e), sidebar_top: hex(0x17, 0x12, 0x1e) },
    ThemePreset { id: "copper", name: "Copper Noir", accent: hex(0xd9, 0x77, 0x57), accent2: hex(0xf4, 0xc2, 0xa1), bg_base: hex(0x0c, 0x09, 0x08), sidebar_top: hex(0x19, 0x13, 0x11) },
    ThemePreset { id: "matcha", name: "Matcha Dark", accent: hex(0x86, 0xef, 0xac), accent2: hex(0xbe, 0xf2, 0x64), bg_base: hex(0x08, 0x0c, 0x09), sidebar_top: hex(0x11, 0x19, 0x13) },
    ThemePreset { id: "neon-berry", name: "Neon Berry", accent: hex(0xe8, 0x79, 0xf9), accent2: hex(0x8b, 0x5c, 0xf6), bg_base: hex(0x0c, 0x08, 0x0f), sidebar_top: hex(0x19, 0x10, 0x20) },
    ThemePreset { id: "steel", name: "Steel Blue", accent: hex(0x94, 0xa3, 0xb8), accent2: hex(0xe2, 0xe8, 0xf0), bg_base: hex(0x08, 0x0a, 0x0d), sidebar_top: hex(0x12, 0x16, 0x1c) },
    ThemePreset { id: "champagne", name: "Champagne", accent: hex(0xe7, 0xd4, 0xb5), accent2: hex(0xff, 0xff, 0xff), bg_base: hex(0x0b, 0x0a, 0x09), sidebar_top: hex(0x17, 0x15, 0x13) },
    ThemePreset { id: "matrix", name: "Matrix", accent: hex(0x22, 0xc5, 0x5e), accent2: hex(0x86, 0xef, 0xac), bg_base: hex(0x05, 0x0b, 0x07), sidebar_top: hex(0x0b, 0x17, 0x0f) },
    ThemePreset { id: "winter", name: "Зима", accent: hex(0xe0, 0xf2, 0xfe), accent2: hex(0x7d, 0xd3, 0xfc), bg_base: hex(0x06, 0x0a, 0x10), sidebar_top: hex(0x0e, 0x17, 0x24) },
    ThemePreset { id: "spring", name: "Весна", accent: hex(0xf9, 0xa8, 0xd4), accent2: hex(0x86, 0xef, 0xac), bg_base: hex(0x0c, 0x08, 0x0c), sidebar_top: hex(0x18, 0x10, 0x18) },
    ThemePreset { id: "summer", name: "Лето", accent: hex(0xfd, 0xe0, 0x47), accent2: hex(0x38, 0xbd, 0xf8), bg_base: hex(0x0a, 0x0b, 0x07), sidebar_top: hex(0x16, 0x18, 0x0e) },
    ThemePreset { id: "autumn", name: "Осень", accent: hex(0xfb, 0x92, 0x3c), accent2: hex(0xf5, 0x9e, 0x0b), bg_base: hex(0x0e, 0x08, 0x05), sidebar_top: hex(0x1c, 0x10, 0x0a) },
];

pub fn preset_by_id(id: &str) -> ThemePreset {
    let migrated = if id == "night-oled" { "obsidian" } else { id };
    THEME_PRESETS
        .iter()
        .copied()
        .find(|t| t.id == migrated)
        .unwrap_or(THEME_PRESETS[1])
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let rn = r / 255.0;
    let gn = g / 255.0;
    let bn = b / 255.0;
    let max = rn.max(gn).max(bn);
    let min = rn.min(gn).min(bn);
    let mut h = 0.0;
    let mut s = 0.0;
    let l = (max + min) * 0.5;
    if (max - min).abs() > f32::EPSILON {
        let d = max - min;
        s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        if (max - rn).abs() <= f32::EPSILON {
            h = (gn - bn) / d + if gn < bn { 6.0 } else { 0.0 };
        } else if (max - gn).abs() <= f32::EPSILON {
            h = (bn - rn) / d + 2.0;
        } else {
            h = (rn - gn) / d + 4.0;
        }
        h /= 6.0;
    }
    (h, s, l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    if s <= 0.0 {
        let v = l * 255.0;
        return (v, v, v);
    }
    let hue2rgb = |p: f32, q: f32, mut t: f32| -> f32 {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            return p + (q - p) * 6.0 * t;
        }
        if t < 0.5 {
            return q;
        }
        if t < 2.0 / 3.0 {
            return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
        }
        p
    };
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    (
        hue2rgb(p, q, h + 1.0 / 3.0) * 255.0,
        hue2rgb(p, q, h) * 255.0,
        hue2rgb(p, q, h - 1.0 / 3.0) * 255.0,
    )
}

fn rgb_f32_to_color(r: f32, g: f32, b: f32) -> Color32 {
    Color32::from_rgb(
        r.round().clamp(0.0, 255.0) as u8,
        g.round().clamp(0.0, 255.0) as u8,
        b.round().clamp(0.0, 255.0) as u8,
    )
}

fn rel_lum_rgb(r: f32, g: f32, b: f32) -> f32 {
    let ch = |v: f32| -> f32 {
        let n = (v / 255.0).clamp(0.0, 1.0);
        if n <= 0.03928 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)
}

fn clamp_hsl_luminance_for_light(mut h: f32, s: f32, l: f32, orig: Color32) -> Color32 {
    let deg = h * 360.0;
    let hue_shifted = (46.0..=66.0).contains(&deg);
    if hue_shifted {
        h = 40.0 / 360.0;
    }
    let target_s = s.min(0.86);
    let max_lum = 0.21;
    if !hue_shifted
        && (target_s - s).abs() < 1e-4
        && rel_lum_rgb(orig.r() as f32, orig.g() as f32, orig.b() as f32) <= max_lum
    {
        return orig;
    }
    let (cr, cg, cb) = hsl_to_rgb(h, target_s, l);
    if rel_lum_rgb(cr, cg, cb) <= max_lum {
        return rgb_f32_to_color(cr, cg, cb);
    }

    let mut lo = 0.12_f32;
    let mut hi = l;
    for _ in 0..18 {
        let mid = (lo + hi) * 0.5;
        let (mr, mg, mb) = hsl_to_rgb(h, target_s, mid);
        if rel_lum_rgb(mr, mg, mb) > max_lum {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    let (fr, fg, fb) = hsl_to_rgb(h, target_s, lo);
    rgb_f32_to_color(fr, fg, fb)
}

/// Exact 1:1 port of `getLightSafeAccent` from `src/utils/theme_color.ts`
pub fn get_light_safe_accent(accent: Color32, fallback: Color32) -> Color32 {
    let (h, s, l) = rgb_to_hsl(accent.r() as f32, accent.g() as f32, accent.b() as f32);
    if s < 0.08 {
        let (fh, fs, _) = rgb_to_hsl(fallback.r() as f32, fallback.g() as f32, fallback.b() as f32);
        if fs >= 0.14 {
            let seeded_s = fs.max(0.48).min(0.76);
            let (sr, sg, sb) = hsl_to_rgb(fh, seeded_s, 0.42);
            let seeded = rgb_f32_to_color(sr, sg, sb);
            return clamp_hsl_luminance_for_light(fh, seeded_s, 0.42, seeded);
        }
        return if l > 0.72 {
            hex(0x18, 0x18, 0x1b)
        } else {
            hex(0x3f, 0x3f, 0x46)
        };
    }
    clamp_hsl_luminance_for_light(h, s, l, accent)
}

/// Exact 1:1 port of `computeAccentContrast` from `src/utils/theme_color.ts`
pub fn compute_accent_contrast(accent: Color32) -> Color32 {
    if rel_lum_rgb(accent.r() as f32, accent.g() as f32, accent.b() as f32) > 0.34 {
        hex(0x09, 0x09, 0x0b)
    } else {
        hex(0xff, 0xff, 0xff)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AbyssColors {
    pub bg_base: Color32,
    pub bg_sidebar: Color32,
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub bg_glass: Color32,
    pub bg_hover: Color32,
    pub specular_top: Color32,
    pub border: Color32,
    pub border_hover: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent2: Color32,
    pub accent_on: Color32,
    pub contrast_btn_bg: Color32,
    pub contrast_btn_fg: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub is_light: bool,
}

impl AbyssColors {
    pub fn from_preset(preset: ThemePreset, is_light: bool) -> Self {
        if is_light {
            let safe_accent = get_light_safe_accent(preset.accent, preset.accent2);
            let safe_accent2 = get_light_safe_accent(preset.accent2, preset.accent);
            let bg_base = blend(hex(0xf6, 0xf7, 0xfa), safe_accent, 0.020);
            let bg_sidebar = blend(hex(0xee, 0xf0, 0xf4), safe_accent, 0.042);
            let bg_elevated = blend(hex(0xf0, 0xf2, 0xf6), safe_accent, 0.032);
            Self {
                bg_base,
                bg_sidebar,
                bg_surface: hex(0xff, 0xff, 0xff),
                bg_elevated,
                bg_glass: Color32::from_rgba_unmultiplied(255, 255, 255, 246),
                bg_hover: Color32::from_rgba_unmultiplied(15, 17, 24, 15),
                specular_top: Color32::from_rgba_unmultiplied(255, 255, 255, 235),
                border: Color32::from_rgba_unmultiplied(15, 17, 24, 26),
                border_hover: Color32::from_rgba_unmultiplied(15, 17, 24, 52),
                text_primary: hex(0x13, 0x15, 0x1a),
                text_secondary: hex(0x4b, 0x50, 0x5c),
                text_muted: hex(0x6e, 0x74, 0x82),
                accent: safe_accent,
                accent2: safe_accent2,
                accent_on: compute_accent_contrast(safe_accent),
                contrast_btn_bg: safe_accent,
                contrast_btn_fg: compute_accent_contrast(safe_accent),
                danger: hex(0xe1, 0x1d, 0x48),
                success: hex(0x05, 0x96, 0x69),
                is_light: true,
            }
        } else {
            // Exact authentic dark palette matching `src/shared/themes.ts` (zero gray washout!)
            let bg_base = preset.bg_base;
            let bg_sidebar = preset.sidebar_top;
            let bg_surface = blend(preset.bg_base, preset.sidebar_top, 0.60);
            let bg_elevated = blend(preset.sidebar_top, Color32::WHITE, 0.055);
            let bg_glass = with_alpha(bg_surface, 244);
            let tinted_border = blend(
                Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                Color32::from_rgba_unmultiplied(
                    preset.accent.r(),
                    preset.accent.g(),
                    preset.accent.b(),
                    30,
                ),
                0.35,
            );
            Self {
                bg_base,
                bg_sidebar,
                bg_surface,
                bg_elevated,
                bg_glass,
                bg_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                specular_top: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                border: tinted_border,
                border_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 36),
                text_primary: hex(0xed, 0xed, 0xef),
                text_secondary: hex(0xa1, 0xa1, 0xaa),
                text_muted: hex(0x84, 0x84, 0x8e),
                accent: preset.accent,
                accent2: preset.accent2,
                accent_on: compute_accent_contrast(preset.accent),
                contrast_btn_bg: hex(0xf4, 0xf4, 0xf7),
                contrast_btn_fg: hex(0x11, 0x11, 0x13),
                danger: hex(0xf4, 0x3f, 0x5e),
                success: hex(0x10, 0xb9, 0x81),
                is_light: false,
            }
        }
    }
}

pub fn blend(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let r = (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8;
    let g = (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8;
    let bl = (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8;
    let al = (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(r, g, bl, al)
}

pub fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), alpha)
}

pub fn apply_egui_style(ctx: &egui::Context, colors: &AbyssColors) {
    let mut style = Style::default();
    let mut visuals = if colors.is_light {
        Visuals::light()
    } else {
        Visuals::dark()
    };

    visuals.panel_fill = colors.bg_base;
    visuals.window_fill = colors.bg_surface;
    visuals.faint_bg_color = colors.bg_elevated;
    visuals.extreme_bg_color = colors.bg_surface;
    visuals.override_text_color = Some(colors.text_primary);
    visuals.selection.bg_fill = with_alpha(colors.accent, 64);
    visuals.selection.stroke = Stroke::new(1.0_f32, colors.accent);

    visuals.widgets.noninteractive.bg_fill = colors.bg_surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, colors.text_secondary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(10);

    visuals.widgets.inactive.bg_fill = colors.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = colors.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, colors.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, colors.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);

    visuals.widgets.hovered.bg_fill = blend(colors.bg_elevated, colors.accent, 0.10);
    visuals.widgets.hovered.weak_bg_fill = blend(colors.bg_elevated, colors.accent, 0.10);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, colors.border_hover);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, colors.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);

    visuals.widgets.active.bg_fill = blend(colors.bg_elevated, colors.accent, 0.20);
    visuals.widgets.active.weak_bg_fill = blend(colors.bg_elevated, colors.accent, 0.20);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, colors.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, colors.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(10);

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.scroll.bar_width = 5.0;
    style.spacing.scroll.floating = true;
    style.spacing.scroll.foreground_color = false;
    style.spacing.scroll.dormant_handle_opacity = 0.0;
    style.spacing.scroll.active_handle_opacity = 0.35;
    style.spacing.scroll.interact_handle_opacity = 0.55;
    style.spacing.scroll.dormant_background_opacity = 0.0;
    style.spacing.scroll.active_background_opacity = 0.0;
    style.spacing.scroll.interact_background_opacity = 0.0;
    style.animation_time = 0.18;

    ctx.set_style(style);
}

pub fn load_bundled_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "geologica_regular".to_owned(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Geologica-400.ttf")).into(),
    );
    fonts.font_data.insert(
        "geologica_medium".to_owned(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Geologica-500.ttf")).into(),
    );
    fonts.font_data.insert(
        "geologica_semibold".to_owned(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Geologica-600.ttf")).into(),
    );
    fonts.font_data.insert(
        "geologica_bold".to_owned(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Geologica-700.ttf")).into(),
    );
    fonts.font_data.insert(
        "geologica_extrabold".to_owned(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Geologica-800.ttf")).into(),
    );

    let fallbacks: Vec<String> = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let with_fallbacks = |primary: &str| -> Vec<String> {
        let mut list = Vec::with_capacity(1 + fallbacks.len());
        list.push(primary.to_owned());
        list.extend(fallbacks.iter().cloned());
        list
    };

    fonts
        .families
        .insert(egui::FontFamily::Proportional, with_fallbacks("geologica_medium"));
    fonts
        .families
        .insert(egui::FontFamily::Name("regular".into()), with_fallbacks("geologica_regular"));
    fonts
        .families
        .insert(egui::FontFamily::Name("medium".into()), with_fallbacks("geologica_medium"));
    fonts
        .families
        .insert(egui::FontFamily::Name("semibold".into()), with_fallbacks("geologica_semibold"));
    fonts
        .families
        .insert(egui::FontFamily::Name("bold".into()), with_fallbacks("geologica_bold"));
    fonts
        .families
        .insert(egui::FontFamily::Name("extrabold".into()), with_fallbacks("geologica_extrabold"));
    fonts
        .families
        .insert(egui::FontFamily::Monospace, with_fallbacks("geologica_medium"));

    ctx.set_fonts(fonts);
}

pub fn cover_gradient_colors(seed: &str) -> (Color32, Color32) {
    const PALETTE: [(Color32, Color32); 6] = [
        (hex(0x3a, 0x35, 0x32), hex(0x1c, 0x1b, 0x1a)),
        (hex(0x4a, 0x3f, 0x35), hex(0x21, 0x1e, 0x1c)),
        (hex(0x2d, 0x38, 0x46), hex(0x18, 0x1c, 0x22)),
        (hex(0x4b, 0x2e, 0x32), hex(0x1f, 0x17, 0x19)),
        (hex(0x31, 0x3b, 0x38), hex(0x18, 0x1d, 0x1b)),
        (hex(0x3c, 0x37, 0x47), hex(0x1b, 0x19, 0x20)),
    ];
    let mut h: i32 = 0;
    for b in seed.bytes() {
        h = h.wrapping_mul(31).wrapping_add(b as i32);
    }
    PALETTE[(h.unsigned_abs() as usize) % PALETTE.len()]
}
