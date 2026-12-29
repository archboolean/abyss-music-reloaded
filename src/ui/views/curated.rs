use egui::{Color32, CornerRadius, FontId, Sense, Stroke, Ui, Vec2};

use crate::backend::db::now_unix_ms;
use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::AppState;
use crate::ui::design_system::{FontRole, RadiusToken};
use crate::ui::icons::Icon;
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::{with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::views::{
    action_pill_button, back_nav_button, format_ru_tracks_count, format_total_duration_ru,
    paint_adaptive_banner, shuffle_tracks,
};
use crate::ui::widgets::{accent_button, draw_cover_art};

fn parse_hex_color(hex_str: &str) -> Option<Color32> {
    let clean = hex_str.trim().trim_start_matches('#');
    if clean.len() == 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
        let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
        let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
        Some(Color32::from_rgb(r, g, b))
    } else {
        None
    }
}

/// Exact 1:1 Curated Playlist View matching `src/views/curated_playlist_view.tsx`
pub fn show_curated_view(
    ui: &mut Ui,
    curated_id: &str,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    // «← Назад» button
    if back_nav_button(ui, ("curated_back", curated_id), "Назад", colors).clicked() {
        state.go_back(backend);
        return;
    }
    ui.add_space(12.0);

    let playlist = if curated_id == "daily-mix" {
        state.daily_mix.clone()
    } else if let Some(p) = state.curated_playlists.iter().find(|p| p.id == curated_id) {
        p.clone()
    } else {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 26))
            .show(ui, |ui| {
                ui.label(FontRole::Body.text("Подборка не найдена", colors.text_muted));
            });
        return;
    };

    // Ensure bundled or remote cover texture is loaded so dominant color is available
    if let Some(ref url) = playlist.cover_url {
        let _ = images.get_or_load(ui.ctx(), url);
    } else {
        let _ = images.get_bundled_cover(ui.ctx(), &playlist.cover_key);
    }

    let bundled_dom_key = format!("bundled:cover:{}", playlist.cover_key);
    let banner_tint = playlist
        .cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .or_else(|| images.dominant_color(&bundled_dom_key))
        .or_else(|| parse_hex_color(&playlist.accent_hex))
        .unwrap_or(colors.accent);

    // 196px adaptive banner
    let (hdr_r, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
    paint_adaptive_banner(ui, hdr_r, banner_tint, shaders, colors);

    let total_secs: u64 = playlist.tracks.iter().map(|t| t.duration_seconds).sum();
    let is_curated_playing = state.playback.is_playing
        && state
            .current_track
            .as_ref()
            .map(|cur| playlist.tracks.iter().any(|t| t.id == cur.id))
            .unwrap_or(false);

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(22.0)));
    hdr_ui.horizontal_centered(|ui| {
        // 148px rounded cover
        let (cov_r, _) = ui.allocate_exact_size(Vec2::splat(148.0), Sense::hover());
        draw_cover_art(
            ui,
            cov_r,
            14,
            playlist.cover_url.as_deref(),
            Some(&playlist.cover_key),
            &playlist.title,
            images,
            false,
            false,
            0.0,
            colors,
        );

        ui.add_space(20.0);

        ui.vertical(|ui| {
            // Badge pill
            egui::Frame::NONE
                .fill(with_alpha(banner_tint, 38))
                .stroke(Stroke::new(1.0_f32, with_alpha(banner_tint, 110)))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(10, 3))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(&playlist.badge)
                            .font(FontId::new(10.5, egui::FontFamily::Name("semibold".into())))
                            .color(colors.text_primary),
                    );
                });

            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&playlist.title)
                        .font(FontId::new(28.0, egui::FontFamily::Name("bold".into())))
                        .color(colors.text_primary),
                )
                .truncate(),
            );

            if !playlist.description.trim().is_empty() {
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(FontRole::Caption.text(
                        &playlist.description,
                        colors.text_secondary,
                    ))
                    .wrap(),
                );
            }

            ui.add_space(4.0);
            let mut meta = format_ru_tracks_count(playlist.tracks.len());
            if total_secs > 0 {
                meta.push_str(" • ");
                meta.push_str(&format_total_duration_ru(total_secs));
            }
            if !playlist.subtitle.trim().is_empty() {
                meta.push_str(" • ");
                meta.push_str(&playlist.subtitle);
            }
            ui.label(FontRole::Caption.text(meta, colors.text_muted));

            ui.add_space(10.0);

            // Action buttons: Слушать + Перемешать + В мою коллекцию (+ Обновить микс for daily-mix)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);

                if !playlist.tracks.is_empty() {
                    let play_lbl = if is_curated_playing {
                        "Пауза"
                    } else {
                        "Слушать"
                    };
                    let play_ic = if is_curated_playing {
                        Icon::Pause
                    } else {
                        Icon::Play
                    };
                    if accent_button(ui, play_lbl, Some(play_ic), colors).clicked() {
                        if is_curated_playing {
                            state.toggle_play_pause(backend);
                        } else if let Some(first) = playlist.tracks.first().cloned() {
                            state.is_wave_active = false;
                            state.play_track_in_queue(
                                first,
                                Some(playlist.tracks.clone()),
                                false,
                                backend,
                            );
                        }
                    }

                    if playlist.tracks.len() > 1
                        && action_pill_button(
                            ui,
                            ("curated_shuffle", curated_id),
                            "Перемешать",
                            Some(Icon::Shuffle),
                            false,
                            colors,
                        )
                        .clicked()
                    {
                        let shuffled = shuffle_tracks(&playlist.tracks);
                        if let Some(first) = shuffled.first().cloned() {
                            state.is_wave_active = false;
                            state.play_track_in_queue(first, Some(shuffled), false, backend);
                        }
                    }
                }

                if action_pill_button(
                    ui,
                    ("curated_save", curated_id),
                    "В мою коллекцию",
                    Some(Icon::Plus),
                    false,
                    colors,
                )
                .clicked()
                {
                    let pid = format!("cur-pl-{}", now_unix_ms());
                    match backend.create_playlist(&pid, &playlist.title) {
                        Ok(mut new_pl) => {
                            let mut track_ids = Vec::with_capacity(playlist.tracks.len());
                            for tr in &playlist.tracks {
                                if backend.add_track_to_playlist(&pid, tr).is_ok() {
                                    track_ids.push(tr.id.clone());
                                }
                            }
                            new_pl.track_ids = track_ids;
                            new_pl.cover_url = playlist.cover_url.clone().or_else(|| {
                                playlist.tracks.iter().find_map(|t| t.cover_url.clone())
                            });
                            state.playlists.insert(0, new_pl);
                            state
                                .playlist_tracks_cache
                                .insert(pid, playlist.tracks.clone());
                            state.push_toast(
                                ToastKind::Success,
                                format!("Подборка «{}» сохранена в вашу коллекцию", playlist.title),
                            );
                        }
                        Err(e) => state.push_toast(ToastKind::Error, e),
                    }
                }

                if (curated_id == "daily-mix" || playlist.is_daily)
                    && action_pill_button(
                        ui,
                        "curated_refresh_daily",
                        "Обновить микс",
                        Some(Icon::RefreshCw),
                        false,
                        colors,
                    )
                    .clicked()
                {
                    state.rebuild_daily_mix(true, backend);
                }
            });
        });
    });

    ui.add_space(18.0);
    render_track_list(
        ui,
        &playlist.tracks,
        false,
        None,
        state,
        backend,
        images,
        colors,
    );
}
