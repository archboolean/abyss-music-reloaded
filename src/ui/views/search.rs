use std::collections::BTreeMap;

use egui::{Align2, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::providers::SearchArtistItem;
use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab, SettingsTab};
use crate::ui::design_system::{
    BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::views::{
    format_ru_tracks_count, paint_skeleton_track_rows, show_horizontal_source_filter_bar,
    show_load_more_button, INITIAL_RENDER_LIMIT,
};
use crate::ui::widgets::{accent_button, draw_cover_art};

/// Exact 1:1 Search View matching `src/views/search_view.tsx` (NO duplicate search TextEdit!)
pub fn show_search_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    let trimmed_query = state.search_query.trim().to_string();

    // Pagination state keyed by `(query, source)` so new queries start at 40
    let sig_id = Id::new("search_pag_sig");
    let lim_id = Id::new("search_pag_limit");
    let cur_sig = (trimmed_query.clone(), state.search_source.clone());
    let mut render_limit = ui.ctx().data_mut(|d| {
        let prev = d.get_temp::<(String, String)>(sig_id);
        if prev.as_ref() != Some(&cur_sig) {
            d.insert_temp(sig_id, cur_sig.clone());
            d.insert_temp(lim_id, INITIAL_RENDER_LIMIT);
            INITIAL_RENDER_LIMIT
        } else {
            d.get_temp::<usize>(lim_id).unwrap_or(INITIAL_RENDER_LIMIT)
        }
    });

    ui.add_space(4.0);

    // Header: `"Результаты: «{query}»"` or `"Поиск музыки"` when empty
    ui.horizontal_wrapped(|ui| {
        let heading = if trimmed_query.is_empty() {
            "Поиск музыки".to_string()
        } else {
            format!("Результаты: «{}»", trimmed_query)
        };
        ui.label(
            egui::RichText::new(heading)
                .font(FontId::new(24.0, egui::FontFamily::Name("bold".into())))
                .color(colors.text_primary),
        );
        if state.is_searching {
            ui.add_space(8.0);
            let status_txt = match state.search_source.as_str() {
                "spotify" => "ищем в Spotify...",
                "soundcloud" => "ищем в SoundCloud...",
                "yandex" => "ищем в Яндекс Музыке...",
                _ => "ищем по всем площадкам...",
            };
            ui.label(FontRole::Body.text(status_txt, colors.text_muted));
        }
    });

    ui.add_space(10.0);

    // 4 SourceFilterBar pills (`Все источники`, `Яндекс Музыка`, `Spotify`, `SoundCloud`)
    if let Some(new_src) = show_horizontal_source_filter_bar(
        ui,
        "search_src_bar",
        &state.search_source,
        "Все источники",
        colors,
    ) {
        state.search_source = new_src;
        if !trimmed_query.is_empty() {
            state.trigger_search(backend);
        }
    }

    ui.add_space(18.0);

    // ── Empty query state: up to 6 recent quick cards + helpful hint ─────────
    if trimmed_query.is_empty() {
        if !state.recent_tracks.is_empty() {
            ui.horizontal(|ui| {
                let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                draw_icon(ui.painter(), ic_r, Icon::Clock, colors.accent);
                ui.label(FontRole::Section.text(
                    "Недавно слушали",
                    colors.text_primary,
                ));
            });
            ui.add_space(10.0);

            let recent: Vec<_> = state.recent_tracks.iter().take(6).cloned().collect();
            let avail_w = ui.available_width();
            let cols = if avail_w > 920.0 {
                3
            } else if avail_w > 560.0 {
                2
            } else {
                1
            };
            let gap = 12.0;
            let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(180.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                for track in &recent {
                    let is_cur = state.current_track.as_ref().map(|t| t.id.as_str())
                        == Some(track.id.as_str());
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(card_w, 64.0), Sense::click());
                    let ht = MotionSpec::animate_bool(
                        ui,
                        Id::new("search_recent").with(&track.id),
                        resp.hovered(),
                        MotionPreset::InteractivePress,
                    );
                    ui.painter().rect_filled(
                        rect,
                        RadiusToken::Md.corner(),
                        blend(colors.bg_surface, colors.bg_elevated, ht),
                    );
                    ui.painter().rect_stroke(
                        rect,
                        RadiusToken::Md.corner(),
                        if is_cur {
                            Stroke::new(1.2_f32, colors.accent)
                        } else {
                            BorderKind::Glow.stroke(colors, ht)
                        },
                        egui::StrokeKind::Inside,
                    );

                    let cov_r =
                        Rect::from_min_size(rect.min + Vec2::new(7.0, 7.0), Vec2::splat(50.0));
                    draw_cover_art(
                        ui,
                        cov_r,
                        10,
                        track.cover_url.as_deref(),
                        None,
                        &track.title,
                        images,
                        is_cur && state.playback.is_playing,
                        state.playback.is_playing,
                        state.playback.audio_level,
                        colors,
                    );
                    let clip = Rect::from_min_max(
                        Pos2::new(cov_r.right() + 12.0, rect.top() + 8.0),
                        Pos2::new(rect.right() - 12.0, rect.bottom() - 8.0),
                    );
                    let p = ui.painter().with_clip_rect(clip);
                    p.text(
                        Pos2::new(clip.left(), rect.top() + 22.0),
                        Align2::LEFT_CENTER,
                        &track.title,
                        FontRole::Card.font_id(),
                        if is_cur {
                            colors.accent
                        } else {
                            colors.text_primary
                        },
                    );
                    p.text(
                        Pos2::new(clip.left(), rect.top() + 42.0),
                        Align2::LEFT_CENTER,
                        &track.artist,
                        FontRole::Caption.font_id(),
                        colors.text_secondary,
                    );

                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        if is_cur {
                            state.toggle_play_pause(backend);
                        } else {
                            state.is_wave_active = false;
                            state.play_track_in_queue(
                                track.clone(),
                                Some(recent.clone()),
                                false,
                                backend,
                            );
                        }
                    }
                }
            });
            ui.add_space(22.0);
        }

        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 28))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                    draw_icon(ui.painter(), ic_r, Icon::Search, colors.text_muted);
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new("Введите запрос в верхней строке поиска")
                            .font(FontId::new(16.0, egui::FontFamily::Name("semibold".into())))
                            .color(colors.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(FontRole::Caption.text(
                        "Находите треки, альбомы и артистов в Яндекс Музыке, Spotify и SoundCloud (Ctrl + K — быстрый переход)",
                        colors.text_muted,
                    ));
                    if !state.yandex_authorized {
                        ui.add_space(10.0);
                        ui.label(FontRole::Caption.text(
                            "Подключите Яндекс ID в настройках, чтобы включить полный каталог Яндекс Музыки",
                            colors.text_secondary,
                        ));
                        ui.add_space(10.0);
                        if accent_button(ui, "Войти через Яндекс ID", Some(Icon::LogIn), colors)
                            .clicked()
                        {
                            state.settings_tab = SettingsTab::Account;
                            state.open_overlay(ActiveOverlay::Settings);
                        }
                    }
                });
            });
        return;
    }

    // ── Searching shimmer skeleton (6 rows) ──────────────────────────────────
    if state.is_searching && state.search_tracks.is_empty() && state.search_artists.is_empty() {
        paint_skeleton_track_rows(ui, 6, colors);
        return;
    }

    // Build up to 8 matched artists (`search_artists`, or derived deterministically from `search_tracks`)
    let matched_artists: Vec<SearchArtistItem> = if !state.search_artists.is_empty() {
        state.search_artists.iter().take(8).cloned().collect()
    } else {
        let q_lc = trimmed_query.to_lowercase();
        let mut derived: BTreeMap<String, (String, Option<String>, Option<String>, u64)> =
            BTreeMap::new();
        for tr in &state.search_tracks {
            for part in tr.artist.split(&[',', ';'][..]) {
                let name = part.trim();
                if name.is_empty()
                    || name == "Неизвестный исполнитель"
                    || !name.to_lowercase().contains(&q_lc)
                {
                    continue;
                }
                let key = name.to_lowercase();
                let entry = derived.entry(key).or_insert_with(|| {
                    (
                        name.to_string(),
                        tr.artist_id.clone(),
                        tr.cover_url.clone(),
                        0,
                    )
                });
                entry.3 += 1;
                if entry.2.is_none() && tr.cover_url.is_some() {
                    entry.2 = tr.cover_url.clone();
                }
            }
        }
        let mut list: Vec<_> = derived.into_values().collect();
        list.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(&b.0)));
        list.into_iter()
            .take(8)
            .map(|(name, aid, cov, cnt)| SearchArtistItem {
                id: aid.unwrap_or_default(),
                name,
                cover_url: cov,
                tracks_count: cnt,
            })
            .collect()
    };

    // ── Results: «Исполнители» row (up to 8 circular cards) ──────────────────
    if !matched_artists.is_empty() {
        ui.label(FontRole::Section.text("Исполнители", colors.text_primary));
        ui.add_space(10.0);

        ScrollKind::Horizontal
            .area("search_artists_row")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for art in &matched_artists {
                        let (r, resp) =
                            ui.allocate_exact_size(Vec2::new(136.0, 174.0), Sense::click());
                        let ht = MotionSpec::animate_bool(
                            ui,
                            Id::new("srch_art").with(&art.name),
                            resp.hovered(),
                            MotionPreset::InteractivePress,
                        );
                        ui.painter().rect_filled(
                            r,
                            RadiusToken::Md.corner(),
                            blend(colors.bg_surface, colors.bg_elevated, ht),
                        );
                        ui.painter().rect_stroke(
                            r,
                            RadiusToken::Md.corner(),
                            BorderKind::Glow.stroke(colors, ht),
                            egui::StrokeKind::Inside,
                        );
                        let cov =
                            Rect::from_min_size(r.min + Vec2::new(17.0, 13.0), Vec2::splat(102.0));
                        draw_cover_art(
                            ui,
                            cov,
                            51,
                            art.cover_url.as_deref(),
                            None,
                            &art.name,
                            images,
                            false,
                            false,
                            0.0,
                            colors,
                        );
                        let clip = Rect::from_min_max(
                            Pos2::new(r.left() + 8.0, cov.bottom() + 8.0),
                            Pos2::new(r.right() - 8.0, r.bottom() - 6.0),
                        );
                        let p = ui.painter().with_clip_rect(clip);
                        p.text(
                            Pos2::new(clip.center().x, clip.top() + 10.0),
                            Align2::CENTER_CENTER,
                            &art.name,
                            FontRole::Card.font_id(),
                            colors.text_primary,
                        );
                        let sub = if art.tracks_count > 0 {
                            format_ru_tracks_count(art.tracks_count as usize)
                        } else {
                            "Исполнитель".to_string()
                        };
                        p.text(
                            Pos2::new(clip.center().x, clip.top() + 28.0),
                            Align2::CENTER_CENTER,
                            sub,
                            FontRole::Micro.font_id(),
                            colors.text_muted,
                        );
                        if resp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            let id_opt = if art.id.trim().is_empty() {
                                None
                            } else {
                                Some(art.id.clone())
                            };
                            state.navigate(
                                NavTab::Artist {
                                    name: art.name.clone(),
                                    id: id_opt,
                                },
                                backend,
                            );
                        }
                    }
                });
            });
        ui.add_space(20.0);
    }

    // ── Results: «Треки (N)» with `+40` pagination ───────────────────────────
    if !state.search_tracks.is_empty() {
        let total = state.search_tracks.len();
        ui.label(FontRole::Section.text(
            format!("Треки ({})", total),
            colors.text_primary,
        ));
        ui.add_space(10.0);

        let limit = render_limit.min(total);
        let visible: Vec<_> = state.search_tracks[..limit].to_vec();
        render_track_list(ui, &visible, false, None, state, backend, images, colors);

        let remaining = total.saturating_sub(limit);
        if show_load_more_button(ui, remaining, colors) {
            render_limit += 40;
            ui.ctx().data_mut(|d| d.insert_temp(lim_id, render_limit));
        }
    } else if matched_artists.is_empty() && !state.is_searching {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 28))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                    draw_icon(ui.painter(), ic_r, Icon::Search, colors.text_muted);
                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new("Ничего не найдено")
                            .font(FontId::new(16.0, egui::FontFamily::Name("semibold".into())))
                            .color(colors.text_primary),
                    );
                    ui.add_space(4.0);
                    let msg = if state.search_source == "yandex" && !state.yandex_authorized {
                        "Войдите через Яндекс ID в настройках, чтобы искать в Яндекс Музыке, или переключитесь на Spotify / SoundCloud."
                    } else {
                        "Попробуйте другой запрос или переключите площадку выше (Яндекс Музыка, Spotify, SoundCloud)."
                    };
                    ui.label(FontRole::Caption.text(msg, colors.text_muted));
                    if state.search_source == "yandex" && !state.yandex_authorized {
                        ui.add_space(12.0);
                        if accent_button(ui, "Войти через Яндекс ID", Some(Icon::LogIn), colors)
                            .clicked()
                        {
                            state.settings_tab = SettingsTab::Account;
                            state.open_overlay(ActiveOverlay::Settings);
                        }
                    }
                });
            });
    }
}
