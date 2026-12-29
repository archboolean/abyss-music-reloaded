use egui::{FontId, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::db::now_unix_ms;
use crate::backend::models::TrackItem;
use crate::backend::providers::AlbumDetails;
use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{AppState, NavTab};
use crate::ui::anim::paint_shimmer;
use crate::ui::design_system::{FontRole, RadiusToken};
use crate::ui::icons::{draw_brand_icon, BrandIcon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::AbyssColors;
use crate::ui::views::home::render_track_list;
use crate::ui::views::{
    action_pill_button, back_nav_button, format_release_eyebrow_ru, format_ru_tracks_count,
    format_total_duration_ru, paint_adaptive_banner, paint_skeleton_track_rows, shuffle_tracks,
};
use crate::ui::widgets::{accent_button, draw_cover_art};

/// Exact 1:1 Album View matching `src/components/album_view.tsx`
pub fn show_album_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    // «← Назад» button at top
    if back_nav_button(ui, "album_back", "Назад", colors).clicked() {
        state.go_back(backend);
        return;
    }
    ui.add_space(12.0);

    // Derive local fallback album tracks if remote details are still loading or offline
    let (nav_album_name, nav_artist_hint) = match &state.active_tab {
        NavTab::Album { name, artist, .. } => (name.clone(), artist.clone()),
        _ => (String::new(), None),
    };

    let local_fallback_tracks: Vec<TrackItem> = if nav_album_name.trim().is_empty() {
        Vec::new()
    } else {
        let target_lc = nav_album_name.trim().to_lowercase();
        let mut seen = std::collections::BTreeSet::new();
        let mut matched = Vec::new();
        for tr in state.tracks.iter().chain(state.favorite_online.iter()) {
            if tr.album.trim().to_lowercase() == target_lc && seen.insert(tr.id.clone()) {
                matched.push(tr.clone());
            }
        }
        matched
    };

    if state.album_loading && state.album_details.is_none() && local_fallback_tracks.is_empty() {
        let time = ui.ctx().input(|i| i.time);
        let (r, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
        paint_shimmer(ui.painter(), r, colors.bg_surface, time);
        ui.add_space(18.0);
        paint_skeleton_track_rows(ui, 6, colors);
        return;
    }

    let album: AlbumDetails = if let Some(ref d) = state.album_details {
        let mut cloned = d.clone();
        if cloned.tracks.is_empty() && !local_fallback_tracks.is_empty() {
            cloned.tracks = local_fallback_tracks;
        }
        if cloned.cover_url.is_none() {
            cloned.cover_url = cloned.tracks.iter().find_map(|t| t.cover_url.clone());
        }
        cloned
    } else if !local_fallback_tracks.is_empty() {
        let cov = local_fallback_tracks
            .iter()
            .find_map(|t| t.cover_url.clone());
        let art = nav_artist_hint.clone().unwrap_or_else(|| {
            local_fallback_tracks
                .first()
                .map(|t| t.artist.clone())
                .unwrap_or_else(|| "Неизвестный исполнитель".to_string())
        });
        let aid = local_fallback_tracks
            .iter()
            .find_map(|t| t.artist_id.clone());
        AlbumDetails {
            id: String::new(),
            title: nav_album_name.clone(),
            artist: art,
            artist_id: aid,
            year: None,
            release_date: None,
            album_type: "album".to_string(),
            cover_url: cov,
            source: "local".to_string(),
            tracks: local_fallback_tracks,
        }
    } else {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 26))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let msg = state
                        .album_error
                        .as_deref()
                        .unwrap_or("Альбом не найден или недоступен");
                    ui.label(FontRole::Card.text(msg, colors.danger));
                });
            });
        return;
    };

    // Pre-trigger cover upload so dominant color is extracted once decoded
    if let Some(ref url) = album.cover_url {
        let _ = images.get_or_load(ui.ctx(), url);
    }
    let banner_tint = album
        .cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    // 196px rounded banner tinted by cover dominant color
    let (hdr_r, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
    paint_adaptive_banner(ui, hdr_r, banner_tint, shaders, colors);

    let total_secs: u64 = album.tracks.iter().map(|t| t.duration_seconds).sum();
    let eyebrow = format_release_eyebrow_ru(&album.album_type, album.tracks.len());
    let is_album_playing = state.playback.is_playing
        && state
            .current_track
            .as_ref()
            .map(|cur| album.tracks.iter().any(|t| t.id == cur.id))
            .unwrap_or(false);

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(22.0)));
    hdr_ui.horizontal_centered(|ui| {
        // 148px rounded cover
        let (cov_r, _) = ui.allocate_exact_size(Vec2::splat(148.0), Sense::hover());
        draw_cover_art(
            ui,
            cov_r,
            14,
            album.cover_url.as_deref(),
            None,
            &album.title,
            images,
            false,
            false,
            0.0,
            colors,
        );

        ui.add_space(20.0);

        ui.vertical(|ui| {
            // Eyebrow (`АЛЬБОМ` / `СИНГЛ` / `EP`) + platform icon
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    egui::RichText::new(eyebrow)
                        .font(FontId::new(11.5, egui::FontFamily::Name("semibold".into())))
                        .color(colors.accent),
                );
                match album.source.as_str() {
                    "yandex" => {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                        draw_brand_icon(ui.painter(), ir, BrandIcon::YandexMusic);
                    }
                    "spotify" => {
                        let (ir, _) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                        draw_brand_icon(ui.painter(), ir, BrandIcon::Spotify);
                    }
                    "soundcloud" => {
                        let (ir, _) =
                            ui.allocate_exact_size(Vec2::new(18.0, 11.0), Sense::hover());
                        draw_brand_icon(ui.painter(), ir, BrandIcon::SoundCloud);
                    }
                    _ => {}
                }
            });

            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&album.title)
                        .font(FontId::new(28.0, egui::FontFamily::Name("bold".into())))
                        .color(colors.text_primary),
                )
                .truncate(),
            );

            ui.add_space(4.0);

            // Clickable artist name + `year • N треков • X ч Y мин`
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if !album.artist.trim().is_empty() {
                    let art_resp = ui.add(
                        egui::Label::new(
                            egui::RichText::new(&album.artist)
                                .font(FontId::new(
                                    13.5,
                                    egui::FontFamily::Name("semibold".into()),
                                ))
                                .color(colors.text_primary),
                        )
                        .sense(Sense::click()),
                    );
                    if art_resp.hovered() {
                        let r = art_resp.rect;
                        ui.painter().line_segment(
                            [
                                egui::Pos2::new(r.left(), r.bottom()),
                                egui::Pos2::new(r.right(), r.bottom()),
                            ],
                            Stroke::new(1.0_f32, colors.text_primary),
                        );
                    }
                    if art_resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        let primary = album
                            .artist
                            .split(&[',', ';'][..])
                            .next()
                            .unwrap_or(&album.artist)
                            .trim()
                            .to_string();
                        state.navigate(
                            NavTab::Artist {
                                name: primary,
                                id: album.artist_id.clone(),
                            },
                            backend,
                        );
                    }
                }

                let mut meta_parts = Vec::new();
                if let Some(yr) = album.year.filter(|&y| y > 0) {
                    meta_parts.push(yr.to_string());
                }
                if !album.tracks.is_empty() {
                    meta_parts.push(format_ru_tracks_count(album.tracks.len()));
                }
                if total_secs > 0 {
                    meta_parts.push(format_total_duration_ru(total_secs));
                }
                if !meta_parts.is_empty() {
                    let prefix = if album.artist.trim().is_empty() {
                        ""
                    } else {
                        "• "
                    };
                    ui.label(FontRole::Caption.text(
                        format!("{}{}", prefix, meta_parts.join(" • ")),
                        colors.text_secondary,
                    ));
                }
            });

            ui.add_space(12.0);

            // Action buttons: Слушать + Перемешать + Сохранить в плейлисты
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);

                let play_lbl = if is_album_playing {
                    "Пауза"
                } else {
                    "Слушать"
                };
                let play_ic = if is_album_playing {
                    Icon::Pause
                } else {
                    Icon::Play
                };
                if accent_button(ui, play_lbl, Some(play_ic), colors).clicked() {
                    if is_album_playing {
                        state.toggle_play_pause(backend);
                    } else if let Some(first) = album.tracks.first().cloned() {
                        state.is_wave_active = false;
                        state.play_track_in_queue(first, Some(album.tracks.clone()), false, backend);
                    }
                }

                if album.tracks.len() > 1
                    && action_pill_button(
                        ui,
                        "album_shuffle",
                        "Перемешать",
                        Some(Icon::Shuffle),
                        false,
                        colors,
                    )
                    .clicked()
                {
                    let shuffled = shuffle_tracks(&album.tracks);
                    if let Some(first) = shuffled.first().cloned() {
                        state.is_wave_active = false;
                        state.play_track_in_queue(first, Some(shuffled), false, backend);
                    }
                }

                if !album.tracks.is_empty()
                    && action_pill_button(
                        ui,
                        "album_save_pl",
                        "Сохранить в плейлисты",
                        Some(Icon::Plus),
                        false,
                        colors,
                    )
                    .clicked()
                {
                    let pid = format!("alb-pl-{}", now_unix_ms());
                    let pl_title = album.title.trim().to_string();
                    match backend.create_playlist(&pid, &pl_title) {
                        Ok(mut new_pl) => {
                            let mut track_ids = Vec::with_capacity(album.tracks.len());
                            for tr in &album.tracks {
                                if backend.add_track_to_playlist(&pid, tr).is_ok() {
                                    track_ids.push(tr.id.clone());
                                }
                            }
                            new_pl.track_ids = track_ids;
                            new_pl.cover_url = album.cover_url.clone();
                            state.playlists.insert(0, new_pl);
                            state
                                .playlist_tracks_cache
                                .insert(pid, album.tracks.clone());
                            state.push_toast(
                                ToastKind::Success,
                                format!("Альбом «{}» сохранён в плейлисты", pl_title),
                            );
                        }
                        Err(e) => state.push_toast(ToastKind::Error, e),
                    }
                }
            });
        });
    });

    ui.add_space(18.0);

    // Numbered album tracklist
    if state.album_loading && album.tracks.is_empty() {
        paint_skeleton_track_rows(ui, 6, colors);
    } else if album.tracks.is_empty() {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(Rect::ZERO.size().x as u8 + 14)
            .inner_margin(egui::Margin::symmetric(24, 26))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(FontRole::Body.text(
                        "Треки альбома не найдены. Откройте страницу исполнителя, чтобы посмотреть дискографию.",
                        colors.text_muted,
                    ));
                });
            });
    } else {
        render_track_list(
            ui,
            &album.tracks,
            false,
            None,
            state,
            backend,
            images,
            colors,
        );
    }
}
