use std::collections::BTreeSet;

use egui::{FontId, Sense, Stroke, Ui, Vec2};

use crate::backend::db::now_unix_ms;
use crate::backend::models::{PlaylistItem, TrackItem};
use crate::backend::providers::AlbumDetails;
use crate::backend::Backend;
use crate::events::{BackendEvent, ToastKind};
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
    format_total_duration_ru, matches_artist_name, non_empty_id, paint_skeleton_track_rows,
    primary_artist, show_adaptive_hero_banner, shuffle_tracks,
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

    let (nav_album_name, nav_artist_hint) = match &state.active_tab {
        NavTab::Album { name, artist, .. } => (name.clone(), artist.clone()),
        _ => (String::new(), None),
    };

    // Only scan local library fallback when `state.album_details` is `None` or has empty tracks
    let need_local_fallback = state
        .album_details
        .as_ref()
        .map(|d| d.tracks.is_empty())
        .unwrap_or(true);

    let local_fallback_tracks: Vec<TrackItem> =
        if !need_local_fallback || nav_album_name.trim().is_empty() {
            Vec::new()
        } else {
            let target_lc = nav_album_name.trim().to_lowercase();
            let artist_hint = nav_artist_hint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            let mut seen = BTreeSet::new();
            let mut matched = Vec::new();
            for tr in state.tracks.iter().chain(state.favorite_online.iter()) {
                if tr.album.trim().to_lowercase() != target_lc {
                    continue;
                }
                if let Some(hint) = artist_hint {
                    if !matches_artist_name(&tr.artist, hint) {
                        continue;
                    }
                }
                if seen.insert(tr.id.clone()) {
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
            .find_map(|t| non_empty_id(t.artist_id.as_deref()));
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

    if let Some(ref url) = album.cover_url {
        let _ = images.get_or_load(ui.ctx(), url);
    }
    let banner_tint = album
        .cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    let total_secs: u64 = album.tracks.iter().map(|t| t.duration_seconds).sum();
    let eyebrow = format_release_eyebrow_ru(&album.album_type, album.tracks.len());
    let is_album_current = !state.is_wave_active
        && state
            .current_track
            .as_ref()
            .map(|cur| album.tracks.iter().any(|t| t.id == cur.id))
            .unwrap_or(false);
    let is_album_playing = is_album_current && state.playback.is_playing;

    let mut hero_play_clicked = false;
    let mut hero_shuffle_clicked = false;
    let mut hero_save_clicked = false;
    let mut open_artist_clicked = false;

    show_adaptive_hero_banner(
        ui,
        ("album_hero", &album.id, &album.title),
        196.0,
        banner_tint,
        shaders,
        colors,
        |ui| {
            let compact = ui.available_width() < 460.0;
            let cov_side = if compact { 104.0 } else { 148.0 };
            ui.horizontal_top(|ui| {
                let (cov_r, cov_resp) =
                    ui.allocate_exact_size(Vec2::splat(cov_side), Sense::click());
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
                if cov_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                    && !album.tracks.is_empty()
                {
                    hero_play_clicked = true;
                }

                ui.add_space(if compact { 14.0 } else { 20.0 });

                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            egui::RichText::new(eyebrow)
                                .font(FontId::new(
                                    11.5,
                                    egui::FontFamily::Name("semibold".into()),
                                ))
                                .color(colors.accent),
                        );
                        match album.source.as_str() {
                            "yandex" => {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                                draw_brand_icon(ui.painter(), ir, BrandIcon::YandexMusic);
                            }
                            "spotify" => {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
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
                                open_artist_clicked = true;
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

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);

                        if !album.tracks.is_empty() {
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
                            if accent_button(ui, play_lbl, Some(play_ic), colors)
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                hero_play_clicked = true;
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
                                hero_shuffle_clicked = true;
                            }

                            if action_pill_button(
                                ui,
                                "album_save_pl",
                                "Сохранить в плейлисты",
                                Some(Icon::Plus),
                                false,
                                colors,
                            )
                            .clicked()
                            {
                                hero_save_clicked = true;
                            }
                        }
                    });
                });
            });
        },
    );

    if open_artist_clicked {
        state.navigate(
            NavTab::Artist {
                name: primary_artist(&album.artist),
                id: non_empty_id(album.artist_id.as_deref()),
            },
            backend,
        );
        return;
    }

    if hero_play_clicked {
        if is_album_current {
            state.toggle_play_pause(backend);
        } else if let Some(first) = album.tracks.first().cloned() {
            state.is_wave_active = false;
            state.play_track_in_queue(first, Some(album.tracks.clone()), false, backend);
        }
    } else if hero_shuffle_clicked {
        let shuffled = shuffle_tracks(&album.tracks);
        if let Some(first) = shuffled.first().cloned() {
            state.is_wave_active = false;
            state.play_track_in_queue(first, Some(shuffled), false, backend);
        }
    } else if hero_save_clicked {
        let pid = format!("alb-pl-{}", now_unix_ms());
        let pl_title = album.title.trim().to_string();
        let tracks_bg = album.tracks.clone();
        let new_pl = PlaylistItem {
            id: pid.clone(),
            name: pl_title.clone(),
            cover_url: album.cover_url.clone(),
            track_ids: tracks_bg.iter().map(|t| t.id.clone()).collect(),
        };
        state.playlists.insert(0, new_pl);
        state
            .playlist_tracks_cache
            .insert(pid.clone(), tracks_bg.clone());

        let backend_bg = backend.clone();
        std::thread::spawn(move || match backend_bg.create_playlist(&pid, &pl_title) {
            Ok(_) => {
                for tr in &tracks_bg {
                    let _ = backend_bg.add_track_to_playlist(&pid, tr);
                }
                backend_bg.bus.send(BackendEvent::Toast {
                    kind: ToastKind::Success,
                    message: format!("Альбом «{}» сохранён в плейлисты", pl_title),
                });
            }
            Err(e) => {
                backend_bg.bus.send(BackendEvent::Toast {
                    kind: ToastKind::Error,
                    message: e,
                });
            }
        });
    }

    ui.add_space(18.0);

    // Numbered album tracklist
    if state.album_loading && album.tracks.is_empty() {
        paint_skeleton_track_rows(ui, 6, colors);
    } else if album.tracks.is_empty() {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Md.corner())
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
