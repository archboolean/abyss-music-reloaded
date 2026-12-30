use std::sync::Arc;

use egui::{CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab};
use crate::ui::design_system::{BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::views::{
    action_pill_button, format_ru_tracks_count, format_total_duration_ru, non_empty_id,
    primary_artist, show_adaptive_hero_banner, shuffle_tracks,
};
use crate::ui::widgets::{
    accent_button, draw_cover_art, track_row, track_table_header_ext, TrackRowAction,
};

#[derive(Clone)]
struct FavMetaCache {
    version: u64,
    total_count: usize,
    total_secs: u64,
    first_cover: Option<String>,
}

#[derive(Clone)]
struct FavFilteredCache {
    key: (u64, String, u8),
    indices: Arc<Vec<usize>>,
}

/// Exact 1:1 Favorites View matching `src/views/favorites_view.tsx`
pub fn show_favorites_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let sort_id = Id::new("favorites_sort_mode");
    let mut sort_mode = ui
        .ctx()
        .data_mut(|d| d.get_temp::<u8>(sort_id))
        .unwrap_or(0);

    let fav_ver = state.favorites_version;
    let filter_lc = state.favorites_filter.trim().to_lowercase();
    let cur_id = state.current_track.as_ref().map(|t| t.id.clone());
    let is_playing = state.playback.is_playing;
    let audio_level = state.playback.audio_level;
    let is_wave_active = state.is_wave_active;

    // 1. Compute / reuse cached metadata + filtered & sorted indices in a single borrow
    let meta_id = Id::new("favs_meta_cache");
    let filt_id = Id::new("favs_filtered_indices_cache");

    let (all_favs_len, total_secs, first_cover, filtered_indices, is_favs_current) = {
        let all_favs = state.cached_favorites();

        let meta = match ui.ctx().data(|d| d.get_temp::<FavMetaCache>(meta_id)) {
            Some(c) if c.version == fav_ver && c.total_count == all_favs.len() => c,
            _ => {
                let total_secs: u64 = all_favs.iter().map(|t| t.duration_seconds).sum();
                let first_cover = all_favs.iter().find_map(|t| t.cover_url.clone());
                let fresh = FavMetaCache {
                    version: fav_ver,
                    total_count: all_favs.len(),
                    total_secs,
                    first_cover,
                };
                ui.ctx().data_mut(|d| d.insert_temp(meta_id, fresh.clone()));
                fresh
            }
        };

        let cache_key = (fav_ver, filter_lc.clone(), sort_mode);
        let indices: Arc<Vec<usize>> =
            match ui.ctx().data(|d| d.get_temp::<FavFilteredCache>(filt_id)) {
                Some(c) if c.key == cache_key => Arc::clone(&c.indices),
                _ => {
                    let mut idxs: Vec<usize> = if filter_lc.is_empty() {
                        (0..all_favs.len()).collect()
                    } else {
                        all_favs
                            .iter()
                            .enumerate()
                            .filter(|(_, t)| {
                                t.title.to_lowercase().contains(&filter_lc)
                                    || t.artist.to_lowercase().contains(&filter_lc)
                                    || t.album.to_lowercase().contains(&filter_lc)
                            })
                            .map(|(i, _)| i)
                            .collect()
                    };
                    match sort_mode {
                        1 => idxs.reverse(),
                        2 => idxs.sort_by_cached_key(|&i| {
                            (
                                all_favs[i].title.to_lowercase(),
                                all_favs[i].artist.to_lowercase(),
                            )
                        }),
                        3 => idxs.sort_by_cached_key(|&i| {
                            (
                                all_favs[i].artist.to_lowercase(),
                                all_favs[i].title.to_lowercase(),
                            )
                        }),
                        _ => {}
                    }
                    let arc = Arc::new(idxs);
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(
                            filt_id,
                            FavFilteredCache {
                                key: cache_key,
                                indices: Arc::clone(&arc),
                            },
                        );
                    });
                    arc
                }
            };

        let is_cur = !is_wave_active
            && cur_id
                .as_deref()
                .map(|cid| {
                    indices
                        .iter()
                        .any(|&i| all_favs.get(i).map(|t| t.id.as_str()) == Some(cid))
                })
                .unwrap_or(false);

        (
            all_favs.len(),
            meta.total_secs,
            meta.first_cover,
            indices,
            is_cur,
        )
    };

    let is_favs_playing = is_favs_current && is_playing;

    // Adaptive banner tinted from first track's cover
    if let Some(ref url) = first_cover {
        let _ = images.get_or_load(ui.ctx(), url);
    }
    let banner_tint = first_cover
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    let mut hero_play_clicked = false;
    let mut hero_shuffle_clicked = false;
    let mut open_import_clicked = false;

    show_adaptive_hero_banner(ui, "favorites_hero", 192.0, banner_tint, shaders, colors, |ui| {
        let compact = ui.available_width() < 460.0;
        let tile_side = if compact { 104.0 } else { 142.0 };
        ui.horizontal_top(|ui| {
            let (tile_r, tile_resp) = ui.allocate_exact_size(Vec2::splat(tile_side), Sense::click());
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
                ui.painter()
                    .circle_filled(badge_c, 14.0, with_alpha(colors.bg_base, 215));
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
                    tile_r.shrink(tile_side * 0.32),
                    Icon::Heart,
                    colors.text_primary,
                );
            }
            if tile_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
                && !filtered_indices.is_empty()
            {
                hero_play_clicked = true;
            }

            ui.add_space(if compact { 14.0 } else { 22.0 });
            ui.vertical(|ui| {
                ui.label(FontRole::Eyebrow.text("Плейлист", colors.accent));
                ui.add_space(2.0);
                ui.label(FontRole::Hero.text("Мне нравится", colors.text_primary));
                ui.add_space(4.0);

                let mut meta = format_ru_tracks_count(all_favs_len);
                if total_secs > 0 {
                    meta.push_str(" • ");
                    meta.push_str(&format_total_duration_ru(total_secs));
                }
                ui.label(FontRole::Caption.text(meta, colors.text_secondary));
                ui.add_space(12.0);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

                    if !filtered_indices.is_empty() {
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
                        if accent_button(ui, play_lbl, Some(play_ic), colors)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            hero_play_clicked = true;
                        }

                        if filtered_indices.len() > 1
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
                            hero_shuffle_clicked = true;
                        }
                    }

                    if all_favs_len > 1 {
                        let sort_label = match sort_mode {
                            1 => "По дате: сначала старые",
                            2 => "По названию: А–Я",
                            3 => "По исполнителю: А–Я",
                            _ => "По дате: сначала новые",
                        };
                        if action_pill_button(
                            ui,
                            "favs_sort_btn",
                            sort_label,
                            Some(Icon::ArrowUpDown),
                            false,
                            colors,
                        )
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
                        open_import_clicked = true;
                    }
                });
            });
        });
    });

    if hero_play_clicked {
        if is_favs_current {
            state.toggle_play_pause(backend);
        } else {
            let queue: Vec<TrackItem> = {
                let favs = state.cached_favorites();
                filtered_indices
                    .iter()
                    .filter_map(|&i| favs.get(i).cloned())
                    .collect()
            };
            if let Some(first) = queue.first().cloned() {
                state.is_wave_active = false;
                state.play_track_in_queue(first, Some(queue), false, backend);
            }
        }
    } else if hero_shuffle_clicked {
        let queue: Vec<TrackItem> = {
            let favs = state.cached_favorites();
            filtered_indices
                .iter()
                .filter_map(|&i| favs.get(i).cloned())
                .collect()
        };
        let shuffled = shuffle_tracks(&queue);
        if let Some(first) = shuffled.first().cloned() {
            state.is_wave_active = false;
            state.play_track_in_queue(first, Some(shuffled), false, backend);
        }
    } else if open_import_clicked {
        state.open_overlay(ActiveOverlay::ImportModal);
    }

    ui.add_space(16.0);

    // Inline search filter bar when there are favorites
    if all_favs_len > 0 {
        let filter_input_id = Id::new("favs_filter_input");
        let is_filter_focused = ui.ctx().memory(|m| m.has_focus(filter_input_id));

        ui.horizontal_wrapped(|ui| {
            let filter_w = ui.available_width().min(320.0);
            let (bar_r, bar_resp) =
                ui.allocate_exact_size(Vec2::new(filter_w, 36.0), Sense::click());
            let fht = MotionSpec::animate_bool(
                ui,
                Id::new("favs_filter_hover"),
                bar_resp.hovered() || ui.rect_contains_pointer(bar_r) || is_filter_focused,
                MotionPreset::InteractivePress,
            );
            ui.painter()
                .rect_filled(bar_r, CornerRadius::same(18), colors.bg_surface);
            ui.painter().rect_stroke(
                bar_r,
                CornerRadius::same(18),
                if is_filter_focused {
                    BorderKind::Active.stroke(colors, fht)
                } else {
                    BorderKind::Glow.stroke(colors, fht)
                },
                egui::StrokeKind::Inside,
            );
            draw_icon(
                ui.painter(),
                Rect::from_center_size(
                    Pos2::new(bar_r.left() + 17.0, bar_r.center().y),
                    Vec2::splat(14.5),
                ),
                Icon::Search,
                if is_filter_focused {
                    colors.accent
                } else {
                    colors.text_muted
                },
            );

            let right_pad = if state.favorites_filter.is_empty() {
                14.0
            } else {
                32.0
            };
            let edit_rect = Rect::from_min_max(
                Pos2::new(bar_r.left() + 34.0, bar_r.top() + 2.0),
                Pos2::new(
                    (bar_r.right() - right_pad).max(bar_r.left() + 60.0),
                    bar_r.bottom() - 2.0,
                ),
            );
            let mut edit_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(edit_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let edit_resp = edit_ui.add_sized(
                edit_rect.size(),
                egui::TextEdit::singleline(&mut state.favorites_filter)
                    .id(filter_input_id)
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .vertical_align(egui::Align::Center)
                    .hint_text("Поиск в избранном...")
                    .font(FontId::proportional(13.0))
                    .text_color(colors.text_primary),
            );

            let mut clear_clicked = false;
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
                    clear_clicked = true;
                    state.favorites_filter.clear();
                    ui.ctx().request_repaint();
                }
            }

            if !clear_clicked
                && bar_resp
                    .on_hover_cursor(egui::CursorIcon::Text)
                    .clicked()
            {
                edit_resp.request_focus();
            }

            if !filter_lc.is_empty() {
                ui.add_space(8.0);
                ui.label(FontRole::Caption.text(
                    format!("Найдено: {}", format_ru_tracks_count(filtered_indices.len())),
                    colors.text_muted,
                ));
            }
        });
        ui.add_space(14.0);
    }

    if all_favs_len == 0 {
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
    } else if filtered_indices.is_empty() {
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
        // Viewport-culled track table over cached filtered indices (ZERO per-frame cloning!)
        track_table_header_ext(ui, false, colors);

        let total = filtered_indices.len();
        let item_gap = ui.spacing().item_spacing.y;
        let row_stride = 54.0 + item_gap;
        let list_top = ui.cursor().top();
        let clip = ui.clip_rect();
        let rel_top = (clip.min.y - list_top).max(0.0);
        let rel_bot = (clip.max.y - list_top).max(0.0);
        let raw_start = (rel_top / row_stride).floor() as usize;
        let raw_end = (rel_bot / row_stride).ceil() as usize;
        let vis_start = raw_start.saturating_sub(2).min(total);
        let vis_end = (raw_end + 2).min(total);

        let mut triggered: Option<(usize, TrackRowAction)> = None;

        if vis_start >= vis_end {
            let total_h = (total as f32 * row_stride - item_gap).max(0.0);
            if total_h > 0.0 {
                ui.allocate_space(Vec2::new(1.0, total_h));
            }
        } else {
            if vis_start > 0 {
                let top_h = (vis_start as f32 * row_stride - item_gap).max(0.0);
                if top_h > 0.0 {
                    ui.allocate_space(Vec2::new(1.0, top_h));
                }
            }

            {
                let all_favs = state.cached_favorites();
                for row_idx in vis_start..vis_end {
                    let Some(&fav_idx) = filtered_indices.get(row_idx) else {
                        continue;
                    };
                    let Some(track) = all_favs.get(fav_idx) else {
                        continue;
                    };
                    let is_current = cur_id.as_deref() == Some(track.id.as_str());
                    let act = track_row(
                        ui,
                        row_idx,
                        track,
                        is_current,
                        is_playing,
                        true,
                        audio_level,
                        false,
                        images,
                        colors,
                    );
                    if act != TrackRowAction::None && triggered.is_none() {
                        triggered = Some((fav_idx, act));
                    }
                }
            }

            let remaining = total.saturating_sub(vis_end);
            if remaining > 0 {
                let bot_h = (remaining as f32 * row_stride - item_gap).max(0.0);
                if bot_h > 0.0 {
                    ui.allocate_space(Vec2::new(1.0, bot_h));
                }
            }
        }

        if let Some((fav_idx, act)) = triggered {
            let clicked_track = state.cached_favorites().get(fav_idx).cloned();
            if let Some(tr) = clicked_track {
                let is_current = cur_id.as_deref() == Some(tr.id.as_str());
                match act {
                    TrackRowAction::Play => {
                        if is_current && !is_wave_active {
                            state.toggle_play_pause(backend);
                        } else {
                            let queue: Vec<TrackItem> = {
                                let favs = state.cached_favorites();
                                filtered_indices
                                    .iter()
                                    .filter_map(|&i| favs.get(i).cloned())
                                    .collect()
                            };
                            state.is_wave_active = false;
                            state.play_track_in_queue(tr, Some(queue), false, backend);
                        }
                    }
                    TrackRowAction::ToggleFavorite => {
                        state.toggle_favorite(&tr, backend);
                    }
                    TrackRowAction::OpenArtist => {
                        state.navigate(
                            NavTab::Artist {
                                name: primary_artist(&tr.artist),
                                id: non_empty_id(tr.artist_id.as_deref()),
                            },
                            backend,
                        );
                    }
                    TrackRowAction::OpenAlbum => {
                        state.navigate(
                            NavTab::Album {
                                name: tr.album.clone(),
                                artist: Some(primary_artist(&tr.artist)),
                                id: None,
                            },
                            backend,
                        );
                    }
                    TrackRowAction::AddToPlaylist => {
                        state.open_overlay(ActiveOverlay::PlaylistPicker(tr));
                    }
                    TrackRowAction::Remove | TrackRowAction::None => {}
                }
            }
        }
    }
}
