use egui::{CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::views::{
    action_pill_button, format_ru_tracks_count, format_total_duration_ru, paint_adaptive_banner,
    show_load_more_button, shuffle_tracks, INITIAL_RENDER_LIMIT,
};
use crate::ui::widgets::{accent_button, draw_cover_art};

/// Exact 1:1 Favorites View matching `src/views/favorites_view.tsx`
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
                    || t.album.to_lowercase().contains(&filter_lc)
            })
            .cloned()
            .collect()
    };
    match sort_mode {
        1 => filtered.reverse(),
        2 => filtered.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        3 => filtered.sort_by(|a, b| a.artist.to_lowercase().cmp(&b.artist.to_lowercase())),
        _ => {}
    }

    // Pagination keyed by `(filter_lc, sort_mode)`
    let sig_id = Id::new("favs_pag_sig");
    let lim_id = Id::new("favs_pag_limit");
    let cur_sig = (filter_lc.clone(), sort_mode);
    let mut render_limit = ui.ctx().data_mut(|d| {
        let prev = d.get_temp::<(String, u8)>(sig_id);
        if prev.as_ref() != Some(&cur_sig) {
            d.insert_temp(sig_id, cur_sig);
            d.insert_temp(lim_id, INITIAL_RENDER_LIMIT);
            INITIAL_RENDER_LIMIT
        } else {
            d.get_temp::<usize>(lim_id).unwrap_or(INITIAL_RENDER_LIMIT)
        }
    });

    // Adaptive banner tinted from first track's cover
    let first_cover = all_favs.iter().find_map(|t| t.cover_url.clone());
    if let Some(ref url) = first_cover {
        let _ = images.get_or_load(ui.ctx(), url);
    }
    let banner_tint = first_cover
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    let (hdr_r, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 194.0), Sense::hover());
    paint_adaptive_banner(ui, hdr_r, banner_tint, shaders, colors);

    let is_favs_playing = state.playback.is_playing
        && state
            .current_track
            .as_ref()
            .map(|cur| filtered.iter().any(|t| t.id == cur.id))
            .unwrap_or(false);

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(22.0)));
    hdr_ui.horizontal_centered(|ui| {
        // 142x142 cover tile (first track's cover with subtle Heart badge, or dark Heart tile when empty)
        let (tile_r, tile_resp) = ui.allocate_exact_size(Vec2::splat(142.0), Sense::click());
        if first_cover.is_some() {
            draw_cover_art(
                ui,
                tile_r,
                16,
                first_cover.as_deref(),
                None,
                "Мне нравится",
                images,
                false,
                false,
                0.0,
                colors,
            );
            let badge_c = Pos2::new(tile_r.right() - 20.0, tile_r.bottom() - 20.0);
            ui.painter().circle_filled(
                badge_c,
                14.0,
                with_alpha(colors.bg_base, 215),
            );
            draw_icon(
                ui.painter(),
                Rect::from_center_size(badge_c, Vec2::splat(15.0)),
                Icon::HeartFilled,
                colors.accent,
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
            draw_icon(
                ui.painter(),
                tile_r.shrink(46.0),
                Icon::Heart,
                colors.text_primary,
            );
        }
        if tile_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            if is_favs_playing {
                state.toggle_play_pause(backend);
            } else if let Some(first) = filtered.first().cloned() {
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

            let mut meta = format_ru_tracks_count(all_favs.len());
            if total_secs > 0 {
                meta.push_str(" • ");
                meta.push_str(&format_total_duration_ru(total_secs));
            }
            ui.label(FontRole::Caption.text(meta, colors.text_secondary));
            ui.add_space(12.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

                if !filtered.is_empty() {
                    let play_lbl = if is_favs_playing {
                        "Пауза"
                    } else {
                        "Слушать"
                    };
                    let play_ic = if is_favs_playing {
                        Icon::Pause
                    } else {
                        Icon::Play
                    };
                    if accent_button(ui, play_lbl, Some(play_ic), colors).clicked() {
                        if is_favs_playing {
                            state.toggle_play_pause(backend);
                        } else if let Some(first) = filtered.first().cloned() {
                            state.is_wave_active = false;
                            state.play_track_in_queue(
                                first,
                                Some(filtered.clone()),
                                false,
                                backend,
                            );
                        }
                    }

                    if filtered.len() > 1
                        && action_pill_button(
                            ui,
                            "favs_shuffle",
                            "Перемешать",
                            Some(Icon::Shuffle),
                            false,
                            colors,
                        )
                        .clicked()
                    {
                        let shuffled = shuffle_tracks(&filtered);
                        if let Some(first) = shuffled.first().cloned() {
                            state.is_wave_active = false;
                            state.play_track_in_queue(first, Some(shuffled), false, backend);
                        }
                    }
                }

                if all_favs.len() > 1 {
                    let sort_label = match sort_mode {
                        1 => "⇅  По дате: сначала старые",
                        2 => "⇅  По названию: А–Я",
                        3 => "⇅  По исполнителю: А–Я",
                        _ => "⇅  По дате: сначала новые",
                    };
                    if action_pill_button(ui, "favs_sort_btn", sort_label, None, false, colors)
                        .clicked()
                    {
                        sort_mode = (sort_mode + 1) % 4;
                        ui.ctx().data_mut(|d| d.insert_temp(sort_id, sort_mode));
                    }
                }

                if action_pill_button(
                    ui,
                    "favs_import_btn",
                    "Импорт плейлистов",
                    Some(Icon::Download),
                    false,
                    colors,
                )
                .clicked()
                {
                    state.open_overlay(ActiveOverlay::ImportModal);
                }
            });
        });
    });

    ui.add_space(16.0);

    // Inline search filter bar when there are favorites
    if !all_favs.is_empty() {
        ui.horizontal(|ui| {
            let filter_w = ui.available_width().min(320.0);
            let (bar_r, bar_resp) =
                ui.allocate_exact_size(Vec2::new(filter_w, 36.0), Sense::hover());
            let fht = MotionSpec::animate_bool(
                ui,
                Id::new("favs_filter_hover"),
                bar_resp.hovered(),
                MotionPreset::InteractivePress,
            );
            ui.painter()
                .rect_filled(bar_r, CornerRadius::same(18), colors.bg_surface);
            ui.painter().rect_stroke(
                bar_r,
                CornerRadius::same(18),
                BorderKind::Glow.stroke(colors, fht),
                egui::StrokeKind::Inside,
            );
            draw_icon(
                ui.painter(),
                Rect::from_center_size(
                    Pos2::new(bar_r.left() + 17.0, bar_r.center().y),
                    Vec2::splat(14.5),
                ),
                Icon::Search,
                colors.text_muted,
            );

            let edit_rect = Rect::from_min_max(
                Pos2::new(bar_r.left() + 34.0, bar_r.center().y - 9.5),
                Pos2::new(bar_r.right() - 32.0, bar_r.center().y + 10.5),
            );
            let mut edit_ui = ui.new_child(egui::UiBuilder::new().max_rect(edit_rect));
            edit_ui.add_sized(
                edit_rect.size(),
                egui::TextEdit::singleline(&mut state.favorites_filter)
                    .frame(false)
                    .hint_text("Поиск в избранном...")
                    .font(FontId::proportional(13.0))
                    .text_color(colors.text_primary),
            );

            if !state.favorites_filter.is_empty() {
                let clr_r = Rect::from_center_size(
                    Pos2::new(bar_r.right() - 16.0, bar_r.center().y),
                    Vec2::splat(22.0),
                );
                let clr_resp = ui.interact(clr_r, Id::new("favs_filter_clear"), Sense::click());
                draw_icon(
                    ui.painter(),
                    clr_r.shrink(5.5),
                    Icon::Close,
                    if clr_resp.hovered() {
                        colors.text_primary
                    } else {
                        colors.text_muted
                    },
                );
                if clr_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.favorites_filter.clear();
                }
            }

            if !filter_lc.is_empty() {
                ui.add_space(8.0);
                ui.label(FontRole::Caption.text(
                    format!("Найдено: {}", format_ru_tracks_count(filtered.len())),
                    colors.text_muted,
                ));
            }
        });
        ui.add_space(14.0);
    }

    if all_favs.is_empty() {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 28))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                    draw_icon(ui.painter(), ic_r, Icon::Heart, colors.text_muted);
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new("В избранном пока пусто")
                            .font(FontId::new(16.0, egui::FontFamily::Name("semibold".into())))
                            .color(colors.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(FontRole::Caption.text(
                        "Нажимайте на сердечко рядом с треками, чтобы сохранять их сюда",
                        colors.text_muted,
                    ));
                });
            });
    } else if filtered.is_empty() {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 24))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(FontRole::Body.text(
                        "По вашему фильтру в избранном ничего не найдено",
                        colors.text_muted,
                    ));
                });
            });
    } else {
        let total = filtered.len();
        let limit = render_limit.min(total);
        let visible: Vec<_> = filtered[..limit].to_vec();
        render_track_list(ui, &visible, false, None, state, backend, images, colors);

        let remaining = total.saturating_sub(limit);
        if show_load_more_button(ui, remaining, colors) {
            render_limit += 40;
            ui.ctx().data_mut(|d| d.insert_temp(lim_id, render_limit));
        }
    }
}
