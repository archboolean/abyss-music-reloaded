pub mod album;
pub mod artist;
pub mod curated;
pub mod favorites;
pub mod home;
pub mod library;
pub mod playlist;
pub mod search;
pub mod stats;

use std::time::{SystemTime, UNIX_EPOCH};

use egui::{
    Align2, Color32, CornerRadius, FontId, Id, Painter, Pos2, Rect, Response, Sense, Stroke, Ui,
    Vec2,
};

use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::state::{AppState, NavTab};
use crate::ui::anim::{paint_diagonal_gradient, paint_shimmer};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_brand_icon_tinted, draw_icon, BrandIcon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_ambient_glow_shader, SharedShaders};
use crate::ui::theme::{blend, with_alpha, AbyssColors};

#[allow(dead_code)]
pub const INITIAL_RENDER_LIMIT: usize = 40;

/// Split a raw artist credit string into trimmed individual artist tokens.
/// Splits case-insensitively on `,`, `;`, ` (feat.`, ` (ft.`, ` feat.`, ` ft.`, ` & `, ` × `, ` x `.
pub fn split_artist_tokens(raw: &str) -> Vec<String> {
    const DELIMS: &[&str] = &[
        ",",
        ";",
        " (feat.",
        " (ft.",
        " feat.",
        " ft.",
        " & ",
        " × ",
        " x ",
    ];
    let mut tokens = Vec::new();
    let mut start = 0usize;
    let mut skip_until = 0usize;

    let push_clean = |slice: &str, out: &mut Vec<String>| {
        let mut t = slice.trim();
        // Strip unmatched trailing ')' left over from "(feat. Artist B)"
        while t.ends_with(')') && !t.contains('(') {
            t = t[..t.len() - 1].trim();
        }
        // Strip leading unmatched '(' if any
        while t.starts_with('(') && !t.contains(')') {
            t = t[1..].trim();
        }
        if !t.is_empty() {
            out.push(t.to_string());
        }
    };

    for (idx, _) in raw.char_indices() {
        if idx < skip_until {
            continue;
        }
        let rest = &raw[idx..];
        let mut matched_len = 0usize;
        for &d in DELIMS {
            if let Some(prefix) = rest.get(..d.len()) {
                if prefix.eq_ignore_ascii_case(d) {
                    matched_len = d.len();
                    break;
                }
            }
        }
        if matched_len > 0 {
            push_clean(&raw[start..idx], &mut tokens);
            start = idx + matched_len;
            skip_until = start;
        }
    }
    if start < raw.len() {
        push_clean(&raw[start..], &mut tokens);
    }
    tokens
}

/// Extract the primary (first) artist name from a credit string.
pub fn primary_artist(raw: &str) -> String {
    split_artist_tokens(raw)
        .into_iter()
        .next()
        .unwrap_or_else(|| raw.trim().to_string())
}

/// Normalize an optional entity ID so empty / whitespace-only IDs become `None`.
pub fn non_empty_id(id: Option<&str>) -> Option<String> {
    id.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Exact case-insensitive match of `target_artist` against `track_artist` or any of its split tokens.
/// Prevents substring false positives such as `"Ice"` matching `"Justice"`.
pub fn matches_artist_name(track_artist: &str, target_artist: &str) -> bool {
    let target = target_artist.trim();
    if target.is_empty() {
        return false;
    }
    let target_lc = target.to_lowercase();
    if track_artist.trim().to_lowercase() == target_lc {
        return true;
    }
    split_artist_tokens(track_artist)
        .iter()
        .any(|tok| tok.to_lowercase() == target_lc)
}

/// Strip Windows-illegal filename characters (`/ \ : * ? " < > |`) and control chars.
pub fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']).trim();
    if trimmed.is_empty() {
        "playlist".to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn show_active_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let tab = state.active_tab.clone();
    match tab {
        NavTab::Home => home::show_home_view(ui, state, backend, images, shaders, colors),
        NavTab::Search => search::show_search_view(ui, state, backend, images, colors),
        NavTab::Favorites => {
            favorites::show_favorites_view(ui, state, backend, images, shaders, colors)
        }
        NavTab::Library => library::show_library_view(ui, state, backend, images, colors),
        NavTab::Stats => stats::show_stats_view(ui, state, backend, images, shaders, colors),
        NavTab::Playlist(pid) => {
            playlist::show_playlist_view(ui, &pid, state, backend, images, shaders, colors)
        }
        NavTab::Curated(cid) => {
            curated::show_curated_view(ui, &cid, state, backend, images, shaders, colors)
        }
        NavTab::Artist { .. } => {
            artist::show_artist_view(ui, state, backend, images, shaders, colors)
        }
        NavTab::Album { .. } => {
            album::show_album_view(ui, state, backend, images, shaders, colors)
        }
    }
}

/// Exact Russian pluralization matching `formatTrackCount` in `src/utils/formatters.ts`
pub fn format_ru_tracks_count(n: usize) -> String {
    let m10 = n % 10;
    let m100 = n % 100;
    let word = if (11..=14).contains(&m100) {
        "треков"
    } else if m10 == 1 {
        "трек"
    } else if (2..=4).contains(&m10) {
        "трека"
    } else {
        "треков"
    };
    format!("{} {}", n, word)
}

/// Exact Russian duration formatter (`X ч Y мин` / `Y мин`) matching `formatTotalDuration`
pub fn format_total_duration_ru(total_sec: u64) -> String {
    if total_sec == 0 {
        return "0 мин".to_string();
    }
    let total_mins = ((total_sec as f64) / 60.0).round().max(1.0) as u64;
    let hrs = total_mins / 60;
    let mins = total_mins % 60;
    if hrs > 0 {
        if mins > 0 {
            format!("{} ч {} мин", hrs, mins)
        } else {
            format!("{} ч", hrs)
        }
    } else {
        format!("{} мин", total_mins)
    }
}

/// Spaced thousands separator (`1 234 567`) matching `toLocaleString('ru-RU')`
pub fn format_number_spaced(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(b as char);
    }
    out
}

/// Human-readable Russian release type (`Сингл` / `EP` / `Альбом` / `Сборник`)
pub fn format_release_type_ru(raw_type: &str, track_count: usize) -> &'static str {
    let norm = raw_type.trim().to_lowercase();
    match norm.as_str() {
        "single" | "сингл" => "Сингл",
        "ep" | "mini-album" | "мини-альбом" | "single/ep" => "EP",
        "compilation" | "compile" | "сборник" => "Сборник",
        "album" | "альбом" => "Альбом",
        _ => {
            if track_count > 0 && track_count <= 2 {
                "Сингл"
            } else if track_count > 0 && track_count <= 6 {
                "EP"
            } else {
                "Альбом"
            }
        }
    }
}

/// Uppercase eyebrow label (`АЛЬБОМ` / `СИНГЛ` / `EP` / `СБОРНИК`)
pub fn format_release_eyebrow_ru(raw_type: &str, track_count: usize) -> &'static str {
    let norm = raw_type.trim().to_lowercase();
    match norm.as_str() {
        "single" | "сингл" => "СИНГЛ",
        "ep" | "mini-album" | "мини-альбом" | "single/ep" => "EP",
        "compilation" | "compile" | "сборник" => "СБОРНИК",
        "album" | "альбом" => "АЛЬБОМ",
        _ => {
            if track_count > 0 && track_count <= 2 {
                "СИНГЛ"
            } else if track_count > 0 && track_count <= 6 {
                "EP"
            } else {
                "АЛЬБОМ"
            }
        }
    }
}

/// Exact origin source classifier matching `getTrackOriginSource`
pub fn track_origin_key(track: &TrackItem) -> &'static str {
    let raw = track.origin_source.as_deref().unwrap_or("");
    if raw.eq_ignore_ascii_case("spotify")
        || track.source_type.eq_ignore_ascii_case("spotify")
        || track.audio_url.starts_with("sp://")
        || track.id.starts_with("sp-")
    {
        "spotify"
    } else if raw.eq_ignore_ascii_case("soundcloud")
        || track.source_type.eq_ignore_ascii_case("soundcloud")
        || track.audio_url.starts_with("sc://")
        || track.id.starts_with("sc-")
    {
        "soundcloud"
    } else if raw.eq_ignore_ascii_case("local")
        || track.source_type.eq_ignore_ascii_case("local")
        || track.id.starts_with("local-")
    {
        "local"
    } else {
        "yandex"
    }
}

/// Fisher-Yates shuffle seeded from high-res system clock
pub fn shuffle_tracks(tracks: &[TrackItem]) -> Vec<TrackItem> {
    let mut out = tracks.to_vec();
    if out.len() <= 1 {
        return out;
    }
    let mut rng = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        ^ 0x517C_C1B7_2722_0A95;
    for i in (1..out.len()).rev() {
        rng = rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let j = ((rng >> 32) as usize) % (i + 1);
        out.swap(i, j);
    }
    out
}

/// Crisp «← Назад» navigation button matching `.wave-settings-btn`
pub fn back_nav_button(ui: &mut Ui, id_salt: impl std::hash::Hash, label: &str, colors: &AbyssColors) -> Response {
    let font = FontRole::Caption.font_id();
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), colors.text_primary);
    let desired = Vec2::new(galley.size().x + 42.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let ht = MotionSpec::animate_bool(
        ui,
        Id::new("back_btn_h").with(id_salt),
        resp.hovered(),
        MotionPreset::InteractivePress,
    );
    ui.painter().rect_filled(
        rect,
        RadiusToken::Sm.corner(),
        blend(colors.bg_elevated, Color32::WHITE, ht * 0.06),
    );
    ui.painter().rect_stroke(
        rect,
        RadiusToken::Sm.corner(),
        BorderKind::Glow.stroke(colors, ht),
        egui::StrokeKind::Inside,
    );
    draw_icon(
        ui.painter(),
        Rect::from_center_size(Pos2::new(rect.left() + 17.0, rect.center().y), Vec2::splat(15.0)),
        Icon::Back,
        colors.text_primary,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        colors.text_primary,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Pill / ghost action button used in entity hero banners & toolbars
pub fn action_pill_button(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    label: &str,
    icon: Option<Icon>,
    danger: bool,
    colors: &AbyssColors,
) -> Response {
    let font = FontId::new(13.0, egui::FontFamily::Name("semibold".into()));
    let fg = if danger {
        colors.danger
    } else {
        colors.text_primary
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), fg);
    let icon_w = if icon.is_some() { 20.0 } else { 0.0 };
    let desired = Vec2::new(galley.size().x + icon_w + 28.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let ht = MotionSpec::animate_bool(
        ui,
        Id::new("act_pill_h").with(id_salt),
        resp.hovered(),
        MotionPreset::InteractivePress,
    );
    let bg = if danger {
        blend(colors.bg_elevated, with_alpha(colors.danger, 50), ht * 0.65)
    } else {
        blend(colors.bg_elevated, Color32::WHITE, ht * 0.07)
    };
    let border_col = if danger {
        blend(with_alpha(colors.danger, 85), colors.danger, ht * 0.6)
    } else {
        BorderKind::Glow.color(colors, ht)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(18), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(18),
        Stroke::new(1.0_f32, border_col),
        egui::StrokeKind::Inside,
    );
    let mut x = rect.left() + 14.0;
    if let Some(ic) = icon {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(Pos2::new(x + 7.0, rect.center().y), Vec2::splat(14.5)),
            ic,
            fg,
        );
        x += 20.0;
    }
    ui.painter().text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Adaptive tinted hero banner background using GPU `ambient_glow.fsh` + subtle diagonal tint
pub fn paint_adaptive_banner(
    ui: &mut Ui,
    rect: Rect,
    tint: Color32,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let time = ui.ctx().input(|i| i.time) as f32;
    let secondary = blend(tint, colors.accent2, 0.45);
    paint_ambient_glow_shader(
        ui.painter(),
        rect,
        shaders,
        time,
        RadiusToken::Lg.px(),
        colors.bg_surface,
        tint,
        secondary,
        BorderKind::Subtle.color(colors, 0.0),
        0.30,
    );
    let clipped = ui.painter().with_clip_rect(rect);
    paint_diagonal_gradient(
        &clipped,
        rect,
        with_alpha(tint, if colors.is_light { 30 } else { 52 }),
        Color32::TRANSPARENT,
    );
    ui.painter().rect_stroke(
        rect,
        RadiusToken::Lg.corner(),
        Stroke::new(
            1.0_f32,
            if colors.is_light {
                with_alpha(tint, 78)
            } else {
                with_alpha(tint, 56)
            },
        ),
        egui::StrokeKind::Inside,
    );
}

/// Dynamic-height adaptive tinted hero banner: measures inner wrapped content height so wrapped
/// action buttons never clip out the bottom at narrow or medium widths.
pub fn show_adaptive_hero_banner<R>(
    ui: &mut Ui,
    id_salt: impl std::hash::Hash,
    min_height: f32,
    tint: Color32,
    shaders: &SharedShaders,
    colors: &AbyssColors,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let avail_w = ui.available_width().max(220.0);
    let width_bucket = (avail_w / 8.0).round() as i32;
    let h_key = Id::new("adaptive_hero_h").with(&id_salt).with(width_bucket);
    let cached_h = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(h_key))
        .unwrap_or(min_height)
        .max(min_height);

    let (hdr_r, _) = ui.allocate_exact_size(Vec2::new(avail_w, cached_h), Sense::hover());
    paint_adaptive_banner(ui, hdr_r, tint, shaders, colors);

    let inner_w = (hdr_r.width() - 44.0).max(120.0);
    let inner_max = Rect::from_min_size(hdr_r.min + Vec2::splat(22.0), Vec2::new(inner_w, 4000.0));
    let mut inner_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner_max));
    inner_ui.set_width(inner_w);
    let result = add_contents(&mut inner_ui);
    let measured_h = (inner_ui.min_rect().height() + 44.0).max(min_height);
    if (measured_h - cached_h).abs() > 1.0 {
        ui.ctx().data_mut(|d| d.insert_temp(h_key, measured_h));
        ui.ctx().request_repaint();
    }
    if measured_h > hdr_r.height() {
        ui.add_space(measured_h - hdr_r.height());
    }
    result
}

/// Standard `+40` «Показать ещё (N)» pagination button
#[allow(dead_code)]
pub fn show_load_more_button(ui: &mut Ui, remaining: usize, colors: &AbyssColors) -> bool {
    if remaining == 0 {
        return false;
    }
    let mut clicked = false;
    ui.add_space(14.0);
    ui.vertical_centered(|ui| {
        let label = format!("Показать ещё ({})", remaining);
        if action_pill_button(ui, ("load_more", remaining), &label, None, false, colors).clicked() {
            clicked = true;
        }
    });
    clicked
}

/// Shimmer skeleton track rows matching `.skeleton-track-row` in `search_view.tsx` / `artist_view.tsx`
pub fn paint_skeleton_track_rows(ui: &mut Ui, count: usize, colors: &AbyssColors) {
    let time = ui.ctx().input(|i| i.time);
    let avail_w = ui.available_width().max(240.0);
    for idx in 0..count {
        let (row_r, _) = ui.allocate_exact_size(Vec2::new(avail_w, 54.0), Sense::hover());
        ui.painter().rect_filled(
            row_r,
            CornerRadius::same(12),
            with_alpha(colors.bg_surface, 150),
        );
        let thumb_r = Rect::from_min_size(row_r.min + Vec2::new(14.0, 8.0), Vec2::splat(38.0));
        paint_shimmer(ui.painter(), thumb_r, colors.bg_elevated, time + idx as f64 * 0.15);

        let w1 = ((0.36 + ((idx % 3) as f32) * 0.12) * avail_w).clamp(90.0, avail_w - 110.0);
        let line1 = Rect::from_min_size(Pos2::new(thumb_r.right() + 14.0, row_r.top() + 13.0), Vec2::new(w1, 12.0));
        paint_shimmer(ui.painter(), line1, colors.bg_elevated, time + idx as f64 * 0.15);

        let w2 = ((0.20 + ((idx % 2) as f32) * 0.10) * avail_w).clamp(64.0, avail_w - 140.0);
        let line2 = Rect::from_min_size(Pos2::new(thumb_r.right() + 14.0, row_r.top() + 31.0), Vec2::new(w2, 10.0));
        paint_shimmer(ui.painter(), line2, colors.bg_elevated, time + idx as f64 * 0.15);

        ui.add_space(5.0);
    }
    ui.ctx().request_repaint();
}

/// Exact horizontal `SourceFilterBar` (`Все источники`, `Яндекс Музыка`, `Spotify`, `SoundCloud`)
pub fn show_horizontal_source_filter_bar(
    ui: &mut Ui,
    id_prefix: &str,
    current: &str,
    all_label: &str,
    colors: &AbyssColors,
) -> Option<String> {
    let sources: [(&str, &str, Color32); 4] = [
        ("all", all_label, colors.accent),
        ("yandex", "Яндекс Музыка", Color32::from_rgb(0xea, 0xb3, 0x08)),
        ("spotify", "Spotify", Color32::from_rgb(0x1e, 0xd7, 0x60)),
        ("soundcloud", "SoundCloud", Color32::from_rgb(0xff, 0x55, 0x00)),
    ];
    let font_src = FontId::new(14.0, egui::FontFamily::Name("semibold".into()));
    let mut selected: Option<String> = None;

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(18.0, 8.0);
        for (id, label, underline_col) in sources {
            let active = current == id;
            let galley = ui
                .painter()
                .layout_no_wrap(label.to_string(), font_src.clone(), colors.text_primary);
            let icon_slot_w = if id == "soundcloud" { 28.0 } else { 22.0 };
            let pill_w = icon_slot_w + 8.0 + galley.size().x + 6.0;
            let (pill_r, resp) = ui.allocate_exact_size(Vec2::new(pill_w, 34.0), Sense::click());
            let ht = MotionSpec::animate_bool(
                ui,
                Id::new(id_prefix).with("h").with(id),
                resp.hovered(),
                MotionPreset::InteractivePress,
            );
            let active_t = MotionSpec::animate_bool(
                ui,
                Id::new(id_prefix).with("act").with(id),
                active,
                MotionPreset::FadeUp,
            );
            let opacity = if active { 1.0 } else { 0.60 + 0.35 * ht };
            let alpha_u8 = (255.0 * opacity).round() as u8;
            let brand_tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha_u8);
            let text_col = if active {
                colors.text_primary
            } else {
                with_alpha(blend(colors.text_secondary, colors.text_primary, ht), alpha_u8)
            };

            let ic_center = Pos2::new(pill_r.left() + icon_slot_w * 0.5, pill_r.center().y - 1.0);
            match id {
                "all" => draw_icon(
                    ui.painter(),
                    Rect::from_center_size(ic_center, Vec2::splat(18.0)),
                    Icon::Globe,
                    text_col,
                ),
                "yandex" => draw_brand_icon_tinted(
                    ui.painter(),
                    Rect::from_center_size(ic_center, Vec2::splat(20.0)),
                    BrandIcon::YandexMusic,
                    brand_tint,
                ),
                "spotify" => draw_brand_icon_tinted(
                    ui.painter(),
                    Rect::from_center_size(ic_center, Vec2::splat(19.0)),
                    BrandIcon::Spotify,
                    brand_tint,
                ),
                "soundcloud" => draw_brand_icon_tinted(
                    ui.painter(),
                    Rect::from_center_size(ic_center, Vec2::new(26.0, 15.0)),
                    BrandIcon::SoundCloud,
                    brand_tint,
                ),
                _ => {}
            }

            ui.painter().text(
                Pos2::new(pill_r.left() + icon_slot_w + 8.0, pill_r.center().y - 1.0),
                Align2::LEFT_CENTER,
                label,
                font_src.clone(),
                text_col,
            );

            if active_t > 0.01 {
                let scale_x = 0.3 + 0.7 * active_t;
                let ul_w = pill_r.width() * scale_x;
                let ul_r = Rect::from_min_size(
                    Pos2::new(pill_r.left(), pill_r.bottom() - 2.0),
                    Vec2::new(ul_w, 2.0),
                );
                ui.painter().rect_filled(
                    ul_r,
                    CornerRadius::same(2),
                    with_alpha(underline_col, (255.0 * active_t) as u8),
                );
            }

            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !active {
                selected = Some(id.to_string());
            }
        }
    });

    selected
}

/// Crisp vector Lucide Pencil icon (for inline playlist rename)
pub fn draw_pencil_icon(painter: &Painter, rect: Rect, color: Color32) {
    let s = Stroke::new(1.55_f32, color);
    let p = |nx: f32, ny: f32| Pos2::new(rect.left() + nx * rect.width(), rect.top() + ny * rect.height());
    painter.add(egui::epaint::PathShape::closed_line(
        vec![p(0.72, 0.14), p(0.86, 0.28), p(0.32, 0.82), p(0.14, 0.86), p(0.18, 0.68)],
        s,
    ));
    painter.line_segment([p(0.61, 0.25), p(0.75, 0.39)], s);
}

/// Crisp vector ChevronRight icon (`›`) for clickable section headers
pub fn draw_chevron_right(painter: &Painter, rect: Rect, color: Color32) {
    let s = Stroke::new(1.85_f32, color);
    let p = |nx: f32, ny: f32| Pos2::new(rect.left() + nx * rect.width(), rect.top() + ny * rect.height());
    painter.line_segment([p(0.36, 0.22), p(0.66, 0.50)], s);
    painter.line_segment([p(0.66, 0.50), p(0.36, 0.78)], s);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_primary_artist_and_matches() {
        assert_eq!(primary_artist("Juice WRLD feat. Marshmello"), "Juice WRLD");
        assert_eq!(primary_artist("Artist A, Artist B; Artist C"), "Artist A");
        assert_eq!(primary_artist("Daft Punk & Pharrell Williams"), "Daft Punk");
        assert_eq!(primary_artist("Skrillex × Fred again.."), "Skrillex");
        assert_eq!(primary_artist("Fred again.. x Baby Keem"), "Fred again..");
        assert_eq!(primary_artist("Artist A (ft. Artist B)"), "Artist A");

        assert!(!matches_artist_name("Justice", "Ice"));
        assert!(matches_artist_name("Justice, Ice", "Ice"));
        assert!(matches_artist_name("Ice feat. Guest", "ice"));
        assert!(matches_artist_name("Guest (Feat. Ice)", "ICE"));
        assert!(matches_artist_name("Simon & Garfunkel", "Simon & Garfunkel"));
        assert!(!matches_artist_name("Artist", ""));
    }

    #[test]
    fn test_non_empty_id_and_sanitize_filename() {
        assert_eq!(non_empty_id(None), None);
        assert_eq!(non_empty_id(Some("")), None);
        assert_eq!(non_empty_id(Some("   \t ")), None);
        assert_eq!(non_empty_id(Some(" 12345 ")), Some("12345".to_string()));

        assert_eq!(sanitize_filename("My: Mix / 2026*?\"<>|"), "My Mix  2026");
        assert_eq!(sanitize_filename("..."), "playlist");
        assert_eq!(sanitize_filename("   "), "playlist");
        assert_eq!(sanitize_filename("Lo-Fi Beats."), "Lo-Fi Beats");
    }
}
