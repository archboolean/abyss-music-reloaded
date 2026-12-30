use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, Response, Sense, Stroke,
    Ui, Vec2,
};

use crate::backend::models::TrackItem;
use crate::events::ToastKind;
use crate::state::AppState;
use crate::ui::anim::paint_eq_bars;
use crate::ui::design_system::{font_semibold, FontRole, MotionPreset, MotionSpec};
use crate::ui::icons::{draw_icon, draw_track_source_badge, Icon};
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, cover_gradient_colors, with_alpha, AbyssColors};

pub fn format_duration(secs: u64) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{}:{:02}", m, s)
}

pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    size: f32,
    color: Color32,
    hover_bg: Color32,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hover_t = MotionSpec::animate_bool(ui, resp.id, resp.hovered(), MotionPreset::InteractivePress);
    if hover_t > 0.01 {
        let bg = with_alpha(hover_bg, (hover_bg.a() as f32 * hover_t) as u8);
        ui.painter()
            .rect_filled(rect, CornerRadius::same((size * 0.5) as u8), bg);
    }
    let icon_rect = rect.shrink(size * 0.23);
    draw_icon(ui.painter(), icon_rect, icon, color);
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if !tooltip.is_empty() {
        resp.on_hover_text(tooltip)
    } else {
        resp
    }
}

pub fn pill_chip(ui: &mut Ui, label: &str, active: bool, colors: &AbyssColors) -> Response {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, colors.text_primary);
    let desired = Vec2::new(galley.size().x + 24.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hover_t = MotionSpec::animate_bool(ui, resp.id, resp.hovered(), MotionPreset::InteractivePress);

    let bg = if active {
        colors.accent
    } else {
        blend(colors.bg_elevated, colors.accent, hover_t * 0.12)
    };
    let fg = if active {
        colors.accent_on
    } else {
        colors.text_primary
    };
    let border = if active {
        colors.accent
    } else {
        blend(colors.border, colors.border_hover, hover_t)
    };

    ui.painter().rect_filled(rect, CornerRadius::same(15), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(15),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        fg,
    );
    resp
}

pub fn accent_button(ui: &mut Ui, label: &str, icon: Option<Icon>, colors: &AbyssColors) -> Response {
    let font = FontId::new(13.5, font_semibold());
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), colors.accent_on);
    let icon_w = if icon.is_some() { 20.0 } else { 0.0 };
    let desired = Vec2::new(galley.size().x + icon_w + 28.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hover_t = MotionSpec::animate_bool(ui, resp.id, resp.hovered(), MotionPreset::InteractivePress);
    let bg = blend(colors.accent, Color32::WHITE, hover_t * 0.10);

    ui.painter().rect_filled(rect, CornerRadius::same(18), bg);
    let mut x = rect.left() + 14.0;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(Pos2::new(x + 7.0, rect.center().y), Vec2::splat(14.0));
        draw_icon(ui.painter(), ir, ic, colors.accent_on);
        x += 20.0;
    }
    ui.painter().text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        colors.accent_on,
    );
    resp
}

/// Ultra-smooth custom slider with expanding white thumb
pub fn smooth_slider(
    ui: &mut Ui,
    id: Id,
    value: &mut f32,
    min: f32,
    max: f32,
    width: f32,
    accent: Color32,
    track_bg: Color32,
) -> (Response, bool) {
    let height = 18.0;
    let (rect, resp) =
        ui.allocate_exact_size(Vec2::new(width.max(40.0), height), Sense::click_and_drag());
    let mut changed = false;

    let track_left = rect.left() + 6.0;
    let track_right = (rect.right() - 6.0).max(track_left + 1.0);
    let track_w = track_right - track_left;

    if (resp.dragged() || resp.clicked()) && max > min {
        if let Some(pos) = resp.interact_pointer_pos() {
            let frac = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
            *value = min + frac * (max - min);
            changed = true;
        }
    }

    let frac = if max > min {
        ((*value - min) / (max - min)).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let active_t = MotionSpec::animate_bool(
        ui,
        id,
        resp.hovered() || resp.dragged(),
        MotionPreset::InteractivePress,
    );
    if resp.dragged() || (active_t > 0.01 && active_t < 0.99) {
        ui.ctx().request_repaint();
    }
    let bar_h = 5.0 + active_t * 1.0;
    let cy = rect.center().y;
    let track_rect = Rect::from_min_max(
        Pos2::new(track_left, cy - bar_h * 0.5),
        Pos2::new(track_right, cy + bar_h * 0.5),
    );
    let fill_x = track_left + track_w * frac;
    let fill_rect = Rect::from_min_max(
        track_rect.left_top(),
        Pos2::new(fill_x.max(track_left), track_rect.bottom()),
    );

    ui.painter()
        .rect_filled(track_rect, CornerRadius::same(3), track_bg);
    if fill_rect.width() > 0.5 {
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(3), accent);
    }

    let thumb_r = 5.2 + 1.2 * active_t;
    if max > min && (*value > min || active_t > 0.02) {
        let tc = Pos2::new(fill_x, cy);
        ui.painter().circle_filled(tc, thumb_r, Color32::WHITE);
        ui.painter().circle_stroke(
            tc,
            thumb_r,
            Stroke::new(1.25_f32, with_alpha(accent, 190)),
        );
    }

    (resp.on_hover_cursor(egui::CursorIcon::PointingHand), changed)
}

pub fn draw_cover_art(
    ui: &mut Ui,
    rect: Rect,
    rounding: u8,
    cover_url: Option<&str>,
    bundled_key: Option<&str>,
    fallback_seed: &str,
    images: &mut ImageCache,
    is_active: bool,
    is_playing: bool,
    audio_level: f32,
    colors: &AbyssColors,
) {
    let tex_id = if let Some(url) = cover_url {
        images.get_or_load(ui.ctx(), url).map(|t| t.id())
    } else if let Some(bkey) = bundled_key {
        images.get_bundled_cover(ui.ctx(), bkey).map(|t| t.id())
    } else {
        None
    };

    if let Some(tid) = tex_id {
        egui::Image::new((tid, rect.size()))
            .corner_radius(CornerRadius::same(rounding))
            .paint_at(ui, rect);
    } else {
        let (c1, c2) = cover_gradient_colors(fallback_seed);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(rounding), blend(c1, c2, 0.35));
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(rounding),
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 14)),
            egui::StrokeKind::Inside,
        );
        let ir = rect.shrink(rect.width() * 0.28);
        draw_icon(ui.painter(), ir, Icon::Music, with_alpha(Color32::WHITE, 115));
    }

    if is_active {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(rounding),
            Color32::from_rgba_unmultiplied(0, 0, 0, 130),
        );
        let eq_rect = Rect::from_center_size(
            rect.center(),
            Vec2::splat((rect.width() * 0.38).clamp(11.0, 22.0)),
        );
        paint_eq_bars(
            ui.painter(),
            eq_rect,
            colors.accent,
            ui.ctx().input(|i| i.time),
            audio_level,
            is_playing,
        );
    }
}

/// Draws a track's cover art, automatically resolving missing or broken URLs via `(artist, title)`
/// metadata lookup (disk cache -> Deezer -> iTunes) so curated, Daily Mix, Spotify, SC, and YM
/// tracks always show crisp album artwork instead of blank music notes.
pub fn draw_track_cover_art(
    ui: &mut Ui,
    rect: Rect,
    rounding: u8,
    track: &TrackItem,
    images: &mut ImageCache,
    is_active: bool,
    is_playing: bool,
    audio_level: f32,
    colors: &AbyssColors,
) {
    let tex_id = images
        .get_or_resolve_track_cover(
            ui.ctx(),
            track.cover_url.as_deref(),
            &track.artist,
            &track.title,
        )
        .map(|t| t.id());

    if let Some(tid) = tex_id {
        egui::Image::new((tid, rect.size()))
            .corner_radius(CornerRadius::same(rounding))
            .paint_at(ui, rect);
    } else {
        let (c1, c2) = cover_gradient_colors(&track.title);
        ui.painter()
            .rect_filled(rect, CornerRadius::same(rounding), blend(c1, c2, 0.35));
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(rounding),
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 14)),
            egui::StrokeKind::Inside,
        );
        let ir = rect.shrink(rect.width() * 0.28);
        draw_icon(ui.painter(), ir, Icon::Music, with_alpha(Color32::WHITE, 115));
    }

    if is_active {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(rounding),
            Color32::from_rgba_unmultiplied(0, 0, 0, 130),
        );
        let eq_rect = Rect::from_center_size(
            rect.center(),
            Vec2::splat((rect.width() * 0.38).clamp(11.0, 22.0)),
        );
        paint_eq_bars(
            ui.painter(),
            eq_rect,
            colors.accent,
            ui.ctx().input(|i| i.time),
            audio_level,
            is_playing,
        );
    }
}

/// Exact 5-column Track Table Header (`#`, `Название`, `Альбом`, Clock icon, Actions) from `track_list.tsx`
pub fn track_table_header(ui: &mut Ui, colors: &AbyssColors) {
    track_table_header_ext(ui, false, colors);
}

pub fn track_table_header_ext(ui: &mut Ui, can_remove: bool, colors: &AbyssColors) {
    let width = ui.available_width().max(260.0);
    let (th_r, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
    let show_album = width >= 620.0;
    let album_x = th_r.left() + (width * 0.50).max(290.0);

    ui.painter().text(
        Pos2::new(th_r.left() + 22.0, th_r.center().y),
        Align2::CENTER_CENTER,
        "#",
        FontRole::Micro.font_id(),
        colors.text_muted,
    );
    ui.painter().text(
        Pos2::new(th_r.left() + 46.0, th_r.center().y),
        Align2::LEFT_CENTER,
        "Название",
        FontRole::Micro.font_id(),
        colors.text_muted,
    );
    if show_album {
        ui.painter().text(
            Pos2::new(album_x, th_r.center().y),
            Align2::LEFT_CENTER,
            "Альбом",
            FontRole::Micro.font_id(),
            colors.text_muted,
        );
    }
    let clock_x = th_r.right() - if can_remove { 128.0 } else { 102.0 };
    let clock_r = Rect::from_center_size(Pos2::new(clock_x, th_r.center().y), Vec2::splat(13.0));
    draw_icon(ui.painter(), clock_r, Icon::Clock, colors.text_muted);

    ui.painter().line_segment(
        [Pos2::new(th_r.left(), th_r.bottom()), Pos2::new(th_r.right(), th_r.bottom())],
        Stroke::new(1.0_f32, colors.border),
    );
    ui.add_space(4.0);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackRowAction {
    None,
    Play,
    ToggleFavorite,
    OpenArtist,
    OpenAlbum,
    AddToPlaylist,
    Remove,
}

/// Exact 1:1 5-column Track Row matching `src/components/track_list.tsx`
pub fn track_row(
    ui: &mut Ui,
    index: usize,
    track: &TrackItem,
    is_current: bool,
    is_playing: bool,
    is_fav: bool,
    audio_level: f32,
    can_remove: bool,
    images: &mut ImageCache,
    colors: &AbyssColors,
) -> TrackRowAction {
    let mut action = TrackRowAction::None;
    let row_h = 54.0;
    let width = ui.available_width().max(260.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::click());
    let row_hovered = resp.hovered() || ui.rect_contains_pointer(rect);

    let hover_t = MotionSpec::animate_bool(ui, resp.id, row_hovered, MotionPreset::InteractivePress);
    let bg = if is_current {
        with_alpha(colors.accent, 30)
    } else if hover_t > 0.01 {
        with_alpha(
            colors.bg_hover,
            (colors.bg_hover.a() as f32 * hover_t * 1.35).min(36.0) as u8,
        )
    } else {
        Color32::TRANSPARENT
    };
    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
    }

    // Col 1: `#` index OR EQ bars when playing OR hover Play triangle!
    let idx_center = Pos2::new(rect.left() + 22.0, rect.center().y);
    if is_current && is_playing {
        paint_eq_bars(
            ui.painter(),
            Rect::from_center_size(idx_center, Vec2::splat(13.0)),
            colors.accent,
            ui.ctx().input(|i| i.time),
            audio_level,
            true,
        );
    } else if row_hovered {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(idx_center, Vec2::splat(13.0)),
            Icon::Play,
            colors.text_primary,
        );
    } else {
        ui.painter().text(
            idx_center,
            Align2::CENTER_CENTER,
            format!("{}", index + 1),
            FontRole::Tabular.font_id(),
            if is_current { colors.accent } else { colors.text_muted },
        );
    }

    // Col 2: 38x38 Mini Cover + Title (+ Explicit [E]) + TrackSourceBadge + Artist
    let cover_rect = Rect::from_min_size(Pos2::new(rect.left() + 46.0, rect.top() + 8.0), Vec2::splat(38.0));
    draw_track_cover_art(
        ui,
        cover_rect,
        8,
        track,
        images,
        is_current && is_playing,
        is_playing,
        audio_level,
        colors,
    );

    let show_album = width >= 620.0;
    let right_controls_w = if can_remove { 176.0 } else { 142.0 };
    let album_x = rect.left() + (width * 0.50).max(290.0);
    let title_left = rect.left() + 96.0;
    let title_right = if show_album {
        (album_x - 16.0).max(title_left + 80.0)
    } else {
        (rect.right() - right_controls_w).max(title_left + 80.0)
    };

    let title_clip = Rect::from_min_max(Pos2::new(title_left, rect.top()), Pos2::new(title_right, rect.bottom()));
    let title_text_right = if track.is_explicit {
        (title_right - 18.0).max(title_left + 20.0)
    } else {
        title_right
    };
    let title_text_clip = Rect::from_min_max(
        Pos2::new(title_left, rect.top()),
        Pos2::new(title_text_right, rect.bottom()),
    );
    let painter_clipped = ui.painter().with_clip_rect(title_clip);
    let painter_title_text = ui.painter().with_clip_rect(title_text_clip);
    let title_color = if is_current { colors.accent } else { colors.text_primary };
    let title_galley = painter_title_text.layout_no_wrap(
        track.title.clone(),
        FontRole::Card.font_id(),
        title_color,
    );
    let title_y = rect.top() + 18.0;
    painter_title_text.galley(
        Pos2::new(title_left, title_y - title_galley.size().y * 0.5),
        title_galley.clone(),
        title_color,
    );

    if track.is_explicit {
        let ex_x = (title_left + title_galley.size().x + 11.0).min(title_right - 8.0);
        draw_icon(
            &painter_clipped,
            Rect::from_center_size(Pos2::new(ex_x, title_y), Vec2::splat(14.0)),
            Icon::Explicit,
            colors.text_muted,
        );
    }

    // TrackSourceBadge + Artist
    let artist_y = rect.top() + 37.0;
    let badge_w = draw_track_source_badge(
        &painter_clipped,
        Pos2::new(title_left + 7.0, artist_y),
        13.0,
        track,
        colors.text_muted,
    );
    let artist_x = title_left + badge_w + 6.0;
    let artist_galley = painter_clipped.layout_no_wrap(
        track.artist.clone(),
        FontRole::Caption.font_id(),
        Color32::PLACEHOLDER,
    );
    let artist_hit_w = artist_galley.size().x.min((title_right - artist_x).max(0.0));
    let artist_hovered = if artist_hit_w > 1.0 {
        let artist_resp = ui
            .interact(
                Rect::from_min_max(
                    Pos2::new(artist_x, rect.top() + 28.0),
                    Pos2::new(artist_x + artist_hit_w, rect.bottom() - 4.0),
                ),
                resp.id.with("artist"),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if artist_resp.clicked() {
            action = TrackRowAction::OpenArtist;
        }
        artist_resp.hovered()
    } else {
        false
    };
    painter_clipped.galley(
        Pos2::new(artist_x, artist_y - artist_galley.size().y * 0.5),
        artist_galley,
        if artist_hovered {
            colors.text_primary
        } else {
            colors.text_secondary
        },
    );

    // Col 3: Album column (clickable!)
    if show_album && !track.album.trim().is_empty() {
        let alb_right = (rect.right() - right_controls_w - 8.0).max(album_x + 40.0);
        let alb_clip = Rect::from_min_max(Pos2::new(album_x, rect.top()), Pos2::new(alb_right, rect.bottom()));
        let can_open_alb = track.album != "Яндекс Музыка" && track.album != "Локальная медиатека";
        let alb_painter = ui.painter().with_clip_rect(alb_clip);
        let alb_galley = alb_painter.layout_no_wrap(
            track.album.clone(),
            FontRole::Caption.font_id(),
            Color32::PLACEHOLDER,
        );
        let alb_hit_w = alb_galley.size().x.min((alb_right - album_x).max(0.0));
        let alb_hovered = if can_open_alb && alb_hit_w > 1.0 {
            let alb_resp = ui
                .interact(
                    Rect::from_min_max(
                        Pos2::new(album_x, rect.top() + 14.0),
                        Pos2::new(album_x + alb_hit_w, rect.bottom() - 14.0),
                    ),
                    resp.id.with("album"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if alb_resp.clicked() {
                action = TrackRowAction::OpenAlbum;
            }
            alb_resp.hovered()
        } else {
            false
        };
        alb_painter.galley(
            Pos2::new(album_x, rect.center().y - alb_galley.size().y * 0.5),
            alb_galley,
            if alb_hovered {
                colors.text_primary
            } else {
                colors.text_secondary
            },
        );
    }

    // Col 4: Tabular Duration (clear 24px gap before optional Trash button)
    ui.painter().text(
        Pos2::new(
            rect.right() - (if can_remove { 128.0 } else { 94.0 }),
            rect.center().y,
        ),
        Align2::RIGHT_CENTER,
        format_duration(track.duration_seconds),
        FontRole::Tabular.font_id(),
        colors.text_muted,
    );

    // Col 5: Actions spaced cleanly at 34px intervals (Heart -22, ListPlus -56, Trash -90)
    let heart_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 22.0, rect.center().y),
        Vec2::splat(28.0),
    );
    let heart_resp = ui
        .interact(heart_rect, resp.id.with("fav"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(if is_fav {
            "Убрать из избранного"
        } else {
            "В избранное"
        });
    if heart_resp.hovered() {
        ui.painter()
            .circle_filled(heart_rect.center(), 14.0, colors.bg_hover);
    }
    draw_icon(
        ui.painter(),
        heart_rect.shrink(6.0),
        if is_fav { Icon::HeartFilled } else { Icon::Heart },
        if is_fav {
            colors.accent
        } else if heart_resp.hovered() {
            colors.text_primary
        } else {
            with_alpha(colors.text_secondary, if row_hovered { 220 } else { 130 })
        },
    );
    if heart_resp.clicked() {
        action = TrackRowAction::ToggleFavorite;
    }

    let add_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 56.0, rect.center().y),
        Vec2::splat(28.0),
    );
    let add_resp = ui
        .interact(add_rect, resp.id.with("add"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Добавить в плейлист");
    if add_resp.hovered() {
        ui.painter()
            .circle_filled(add_rect.center(), 14.0, colors.bg_hover);
    }
    draw_icon(
        ui.painter(),
        add_rect.shrink(6.0),
        Icon::ListPlus,
        if add_resp.hovered() {
            colors.text_primary
        } else {
            with_alpha(colors.text_secondary, if row_hovered { 210 } else { 115 })
        },
    );
    if add_resp.clicked() {
        action = TrackRowAction::AddToPlaylist;
    }

    if can_remove {
        let del_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 90.0, rect.center().y),
            Vec2::splat(28.0),
        );
        let del_resp = ui
            .interact(del_rect, resp.id.with("del"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Удалить из списка");
        if del_resp.hovered() {
            ui.painter().circle_filled(
                del_rect.center(),
                14.0,
                with_alpha(colors.danger, 36),
            );
        }
        if row_hovered || del_resp.hovered() {
            draw_icon(
                ui.painter(),
                del_rect.shrink(6.0),
                Icon::Trash,
                if del_resp.hovered() {
                    colors.danger
                } else {
                    with_alpha(colors.danger, 200)
                },
            );
        }
        if del_resp.clicked() {
            action = TrackRowAction::Remove;
        }
    }

    if action == TrackRowAction::None && resp.clicked() {
        action = TrackRowAction::Play;
    }

    action
}

pub fn paint_toasts(ctx: &egui::Context, state: &AppState, colors: &AbyssColors) {
    if state.toasts.is_empty() {
        return;
    }
    let bottom_off = if ctx.screen_rect().width() <= 900.0 {
        -128.0
    } else {
        -104.0
    };
    egui::Area::new(Id::new("abyss_toasts"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, bottom_off))
        .interactable(false)
        .show(ctx, |ui| {
            ui.with_layout(Layout::bottom_up(Align::RIGHT), |ui| {
                for toast in state.toasts.iter().rev() {
                    let stripe = match toast.kind {
                        ToastKind::Success => colors.success,
                        ToastKind::Error => colors.danger,
                        ToastKind::Warning => Color32::from_rgb(245, 158, 11),
                        ToastKind::Info => colors.accent,
                    };
                    egui::Frame::NONE
                        .fill(colors.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, with_alpha(stripe, 120)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(&toast.message)
                                    .size(13.0)
                                    .color(colors.text_primary),
                            );
                        });
                }
            });
        });
}
