use egui::{Align2, CornerRadius, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState};
use crate::ui::design_system::{BorderKind, FontRole, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::{paint_ambient_glow_shader, SharedShaders};
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::draw_cover_art;

fn plural_tracks(n: usize) -> &'static str {
    let m100 = n % 100;
    let m10 = n % 10;
    if (11..=14).contains(&m100) {
        "треков"
    } else if m10 == 1 {
        "трек"
    } else if (2..=4).contains(&m10) {
        "трека"
    } else {
        "треков"
    }
}

fn format_total_duration(total_secs: u64) -> String {
    let total_mins = total_secs / 60;
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    if hours > 0 {
        format!("{} ч {} мин", hours, mins)
    } else {
        format!("{} мин", mins)
    }
}

/// Exact 1:1 Favorites View matching `step_23_shot_1.png`
pub fn show_favorites_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let all_favs = state.all_favorites();
    let total_secs: u64 = all_favs.iter().map(|t| t.duration_seconds).sum();

    let sort_id = Id::new("favorites_sort_mode");
    let mut sort_mode = ui
        .ctx()
        .data_mut(|d| d.get_temp::<u8>(sort_id))
        .unwrap_or(0);

    let filter_lc = state.favorites_filter.trim().to_lowercase();
    let mut filtered: Vec<_> = if filter_lc.is_empty() {
        all_favs.clone()
    } else {
        all_favs
            .iter()
            .filter(|t| {
                t.title.to_lowercase().contains(&filter_lc)
                    || t.artist.to_lowercase().contains(&filter_lc)
            })
            .cloned()
            .collect()
    };
    match sort_mode {
        0 => filtered.sort_by(|a, b| b.favorited_at.unwrap_or(0).cmp(&a.favorited_at.unwrap_or(0))),
        1 => filtered.sort_by(|a, b| a.favorited_at.unwrap_or(0).cmp(&b.favorited_at.unwrap_or(0))),
        2 => filtered.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        3 => filtered.sort_by(|a, b| a.artist.to_lowercase().cmp(&b.artist.to_lowercase())),
        _ => {}
    }

    // Exact rounded-2xl ambient header card (GPU ambient_glow.fsh)
    let (hdr_r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 190.0), Sense::hover());
    let time = ui.ctx().input(|i| i.time) as f32;
    paint_ambient_glow_shader(
        ui.painter(),
        hdr_r,
        shaders,
        time,
        RadiusToken::Lg.px(),
        colors.bg_surface,
        colors.accent,
        colors.accent2,
        BorderKind::Subtle.color(colors, 0.0),
        0.26,
    );

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(22.0)));
    hdr_ui.horizontal_centered(|ui| {
        // 138x138 rounded-2xl обложка первого лайкнутого трека (как в старой версии), фоллбэк — сердечко
        let (tile_r, tile_resp) = ui.allocate_exact_size(Vec2::splat(138.0), Sense::click());
        let first_cover = filtered
            .iter()
            .find_map(|t| t.cover_url.as_deref().filter(|u| !u.trim().is_empty()));
        if let Some(cov) = first_cover {
            draw_cover_art(
                ui,
                tile_r,
                18,
                Some(cov),
                None,
                "Мне нравится",
                images,
                false,
                false,
                0.0,
                colors,
            );
        } else {
            ui.painter().rect_filled(
                tile_r,
                RadiusToken::Lg.corner(),
                with_alpha(colors.bg_base, 210),
            );
            ui.painter().rect_stroke(
                tile_r,
                RadiusToken::Lg.corner(),
                Stroke::new(1.0_f32, colors.border),
                egui::StrokeKind::Inside,
            );
            draw_icon(ui.painter(), tile_r.shrink(46.0), Icon::Heart, colors.text_primary);
        }
        if tile_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            if let Some(first) = filtered.first().cloned() {
                state.is_wave_active = false;
                state.play_track_in_queue(first, Some(filtered.clone()), false, backend);
            }
        }

        ui.add_space(22.0);
        ui.vertical(|ui| {
            ui.label(FontRole::Eyebrow.text("Плейлист", colors.accent));
            ui.add_space(2.0);
            ui.label(FontRole::Hero.text("Мне нравится", colors.text_primary));
            ui.add_space(4.0);
            ui.label(FontRole::Caption.text(
                format!(
                    "{} {} • {}",
                    all_favs.len(),
                    plural_tracks(all_favs.len()),
                    format_total_duration(total_secs)
                ),
                colors.text_secondary,
            ));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                let sort_label = match sort_mode {
                    1 => "↑↓  По дате: сначала старые",
                    2 => "↑↓  По названию: А–Я",
                    3 => "↑↓  По исполнителю: А–Я",
                    _ => "↑↓  По дате: сначала новые",
                };
                let sg = ui.painter().layout_no_wrap(
                    sort_label.to_string(),
                    FontRole::Caption.font_id(),
                    colors.text_primary,
                );
                let (sr, sresp) =
                    ui.allocate_exact_size(Vec2::new(sg.size().x + 28.0, 34.0), Sense::click());
                ui.painter()
                    .rect_filled(sr, CornerRadius::same(10), colors.bg_elevated);
                ui.painter().rect_stroke(
                    sr,
                    CornerRadius::same(10),
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    sr.center(),
                    Align2::CENTER_CENTER,
                    sort_label,
                    FontRole::Caption.font_id(),
                    colors.text_primary,
                );
                if sresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    sort_mode = (sort_mode + 1) % 4;
                    ui.ctx().data_mut(|d| d.insert_temp(sort_id, sort_mode));
                }

                let (ir, iresp) = ui.allocate_exact_size(Vec2::new(172.0, 34.0), Sense::click());
                ui.painter()
                    .rect_filled(ir, CornerRadius::same(10), colors.bg_elevated);
                ui.painter().rect_stroke(
                    ir,
                    CornerRadius::same(10),
                    Stroke::new(1.0_f32, colors.border),
                    egui::StrokeKind::Inside,
                );
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(Pos2::new(ir.left() + 20.0, ir.center().y), Vec2::splat(14.0)),
                    Icon::Download,
                    colors.text_primary,
                );
                ui.painter().text(
                    Pos2::new(ir.left() + 34.0, ir.center().y),
                    Align2::LEFT_CENTER,
                    "Импорт плейлистов",
                    FontRole::Caption.font_id(),
                    colors.text_primary,
                );
                if iresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.open_overlay(ActiveOverlay::ImportModal);
                }
            });
        });
    });

    ui.add_space(18.0);

    if filtered.is_empty() {
        ui.add_space(28.0);
        ui.label(
            FontRole::Body.text(
                "Пока нет избранных треков. Нажмите на сердечко у любого трека!",
                colors.text_muted,
            ),
        );
    } else {
        render_track_list(ui, &filtered, false, None, state, backend, images, colors);
    }
}
