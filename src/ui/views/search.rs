use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::providers::SearchArtistItem;
use crate::backend::Backend;
use crate::state::{ActiveOverlay, AppState, NavTab, SettingsTab};
use crate::ui::design_system::{
    BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, compute_accent_contrast, with_alpha, AbyssColors};
use crate::ui::views::home::{handle_track_row_action, render_track_list_actions};
use crate::ui::views::{
    format_ru_tracks_count, non_empty_id, paint_skeleton_track_rows,
    show_horizontal_source_filter_bar, split_artist_tokens,
};
use crate::ui::widgets::{accent_button, draw_cover_art, draw_track_cover_art};

#[derive(Clone)]
struct SearchDerivedArtistsCache {
    key: (String, String, usize, usize),
    artists: Arc<Vec<SearchArtistItem>>,
}

struct GenreMoodCard {
    title: &'static str,
    subtitle: &'static str,
    search_query: &'static str,
    accent: Color32,
    wave_genre: Option<&'static str>,
    wave_mood: Option<&'static str>,
}

const GENRE_MOOD_CARDS: &[GenreMoodCard] = &[
    GenreMoodCard {
        title: "Хип-хоп",
        subtitle: "Рэп, трэп и уличный бит",
        search_query: "Хип-хоп",
        accent: Color32::from_rgb(0xf4, 0x3f, 0x5e),
        wave_genre: Some("Хип-хоп"),
        wave_mood: None,
    },
    GenreMoodCard {
        title: "Поп",
        subtitle: "Главные хиты и чарты",
        search_query: "поп хиты",
        accent: Color32::from_rgb(0xec, 0x48, 0x99),
        wave_genre: None,
        wave_mood: None,
    },
    GenreMoodCard {
        title: "Рок",
        subtitle: "Гитары, панк и альтернатива",
        search_query: "Рок",
        accent: Color32::from_rgb(0xef, 0x44, 0x44),
        wave_genre: Some("Рок"),
        wave_mood: None,
    },
    GenreMoodCard {
        title: "Электроника",
        subtitle: "Хаус, техно и EDM",
        search_query: "Электроника",
        accent: Color32::from_rgb(0x06, 0xb6, 0xd4),
        wave_genre: Some("Электроника"),
        wave_mood: None,
    },
    GenreMoodCard {
        title: "Фонк",
        subtitle: "Дрифт-фонк и тяжёлый бас",
        search_query: "phonk",
        accent: Color32::from_rgb(0xa8, 0x55, 0xf7),
        wave_genre: None,
        wave_mood: None,
    },
    GenreMoodCard {
        title: "Инди",
        subtitle: "Атмосферный инди и синти-поп",
        search_query: "Инди",
        accent: Color32::from_rgb(0x10, 0xb9, 0x81),
        wave_genre: Some("Инди"),
        wave_mood: None,
    },
    GenreMoodCard {
        title: "Лоу-фай",
        subtitle: "Спокойные биты для фокуса",
        search_query: "Лоу-фай",
        accent: Color32::from_rgb(0x63, 0x66, 0xf1),
        wave_genre: Some("Лоу-фай"),
        wave_mood: None,
    },
    GenreMoodCard {
        title: "Акустика",
        subtitle: "Живой звук и гитара",
        search_query: "Акустика",
        accent: Color32::from_rgb(0xf5, 0x9e, 0x0b),
        wave_genre: Some("Акустика"),
        wave_mood: None,
    },
    GenreMoodCard {
        title: "Бодрое",
        subtitle: "Заряд энергии и драйв",
        search_query: "Бодрое",
        accent: Color32::from_rgb(0xf9, 0x73, 0x16),
        wave_genre: None,
        wave_mood: Some("Бодрое"),
    },
    GenreMoodCard {
        title: "Спокойное",
        subtitle: "Вечерний чилл и релакс",
        search_query: "Спокойное",
        accent: Color32::from_rgb(0x3b, 0x82, 0xf6),
        wave_genre: None,
        wave_mood: Some("Спокойное"),
    },
    GenreMoodCard {
        title: "Мрачное",
        subtitle: "Тёмная эстетика и андеграунд",
        search_query: "Мрачное",
        accent: Color32::from_rgb(0x8b, 0x5c, 0xf6),
        wave_genre: None,
        wave_mood: Some("Мрачное"),
    },
    GenreMoodCard {
        title: "Новинки",
        subtitle: "Свежие релизы этой недели",
        search_query: "новинки 2026",
        accent: Color32::from_rgb(0x22, 0xc5, 0x5e),
        wave_genre: None,
        wave_mood: None,
    },
];

/// Exact 1:1 Search View matching `src/views/search_view.tsx` (NO duplicate search TextEdit!)
pub fn show_search_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    let trimmed_query = state.search_query.trim().to_string();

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

    // ── Empty query state: «Жанры и настроения» + «Недавно слушали» + hint ───
    if trimmed_query.is_empty() {
        ui.horizontal(|ui| {
            let (ic_r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
            draw_icon(ui.painter(), ic_r, Icon::Sparkles, colors.accent);
            ui.label(FontRole::Section.text(
                "Жанры и настроения",
                colors.text_primary,
            ));
        });
        ui.add_space(12.0);

        let avail_w = ui.available_width();
        let gap = 12.0;
        let cols = if avail_w >= 1120.0 {
            6
        } else if avail_w >= 920.0 {
            5
        } else if avail_w >= 720.0 {
            4
        } else if avail_w >= 520.0 {
            3
        } else {
            2
        };
        let card_w = ((avail_w - gap * (cols as f32 - 1.0) - 1.0) / cols as f32)
            .floor()
            .max(136.0);
        let card_h = 94.0;
        let title_font = FontId::new(15.5, egui::FontFamily::Name("bold".into()));
        let sub_font = FontId::proportional(11.5);

        let mut start_wave: Option<(Option<String>, Option<String>)> = None;
        let mut start_search: Option<String> = None;

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for card in GENRE_MOOD_CARDS {
                let has_wave = card.wave_genre.is_some() || card.wave_mood.is_some();
                let (base_rect, card_resp) =
                    ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                let is_card_hovered = card_resp.hovered() || ui.rect_contains_pointer(base_rect);
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("genre_card_h").with(card.title),
                    is_card_hovered,
                    MotionPreset::InteractivePress,
                );
                let rect = base_rect.translate(Vec2::new(0.0, -2.0 * ht));

                let blend_amt = if colors.is_light {
                    0.12 + 0.10 * ht
                } else {
                    0.22 + 0.12 * ht
                };
                let bg = blend(colors.bg_surface, card.accent, blend_amt);
                let border_col = blend(
                    with_alpha(card.accent, if colors.is_light { 75 } else { 64 }),
                    with_alpha(card.accent, 170),
                    ht,
                );

                ui.painter()
                    .rect_filled(rect, RadiusToken::Md.corner(), bg);
                ui.painter().rect_stroke(
                    rect,
                    RadiusToken::Md.corner(),
                    Stroke::new(1.0_f32, border_col),
                    egui::StrokeKind::Inside,
                );

                let clipped = ui.painter().with_clip_rect(rect);
                let glow_alpha_outer = (22.0 + 18.0 * ht) as u8;
                let glow_alpha_inner = (38.0 + 24.0 * ht) as u8;
                clipped.circle_filled(
                    Pos2::new(rect.right() - 40.0, rect.bottom() - 40.0),
                    36.0,
                    with_alpha(card.accent, glow_alpha_outer),
                );
                clipped.circle_filled(
                    Pos2::new(rect.right() - 24.0, rect.bottom() - 24.0),
                    20.0,
                    with_alpha(card.accent, glow_alpha_inner),
                );
                clipped.circle_stroke(
                    Pos2::new(rect.right() - 24.0, rect.bottom() - 24.0),
                    26.0,
                    Stroke::new(1.0_f32, with_alpha(card.accent, (48.0 + 36.0 * ht) as u8)),
                );

                let title_clip = Rect::from_min_max(
                    Pos2::new(rect.left() + 14.0, rect.top() + 10.0),
                    Pos2::new(rect.right() - 12.0, rect.top() + 36.0),
                );
                ui.painter().with_clip_rect(title_clip).text(
                    Pos2::new(title_clip.left(), rect.top() + 23.0),
                    Align2::LEFT_CENTER,
                    card.title,
                    title_font.clone(),
                    colors.text_primary,
                );

                let sub_clip = Rect::from_min_max(
                    Pos2::new(rect.left() + 14.0, rect.top() + 38.0),
                    Pos2::new(rect.right() - 46.0, rect.bottom() - 10.0),
                );
                let sub_galley = ui.painter().layout(
                    card.subtitle.to_string(),
                    sub_font.clone(),
                    colors.text_secondary,
                    sub_clip.width().max(40.0),
                );
                ui.painter().with_clip_rect(sub_clip).galley(
                    sub_clip.min,
                    sub_galley,
                    colors.text_secondary,
                );

                let btn_center = Pos2::new(rect.right() - 22.0, rect.bottom() - 22.0);
                let btn_r = Rect::from_center_size(btn_center, Vec2::splat(28.0));
                let btn_resp = ui.interact(
                    btn_r,
                    Id::new("genre_card_btn").with(card.title),
                    Sense::click(),
                );
                let bht = MotionSpec::animate_bool(
                    ui,
                    Id::new("genre_card_btn_h").with(card.title),
                    btn_resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                let btn_fill = blend(
                    with_alpha(card.accent, if has_wave { 215 } else { 175 }),
                    Color32::WHITE,
                    bht * 0.16,
                );
                ui.painter()
                    .circle_filled(btn_center, 14.0 * (1.0 + bht * 0.08), btn_fill);
                draw_icon(
                    ui.painter(),
                    btn_r.shrink(7.0),
                    if has_wave { Icon::Wave } else { Icon::Play },
                    compute_accent_contrast(card.accent),
                );

                let btn_tip = if has_wave {
                    format!("Запустить волну: {}", card.title)
                } else {
                    format!("Открыть подборку: {}", card.title)
                };
                if btn_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(btn_tip)
                    .clicked()
                {
                    if has_wave {
                        start_wave = Some((
                            card.wave_genre.map(str::to_string),
                            card.wave_mood.map(str::to_string),
                        ));
                    } else {
                        start_search = Some(card.search_query.to_string());
                    }
                } else if card_resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(format!("Искать: {}", card.title))
                    .clicked()
                {
                    start_search = Some(card.search_query.to_string());
                }
            }
        });

        if let Some((genre, mood)) = start_wave {
            state.start_genre_wave(genre, mood, backend);
        } else if let Some(query) = start_search {
            state.search_query = query;
            state.pending_search_query = None;
            state.trigger_search(backend);
        }

        ui.add_space(24.0);

        // 2. «Недавно слушали» quick section right below Genre grid (uses draw_track_cover_art)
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

            let cur_id = state.current_track.as_ref().map(|t| t.id.as_str());
            let is_playing = state.playback.is_playing;
            let audio_level = state.playback.audio_level;
            let mut clicked_recent_idx: Option<usize> = None;

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                for (idx, track) in state.recent_tracks.iter().take(6).enumerate() {
                    let is_cur = cur_id == Some(track.id.as_str());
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
                    draw_track_cover_art(
                        ui,
                        cov_r,
                        10,
                        track,
                        images,
                        is_cur && is_playing,
                        is_playing,
                        audio_level,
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
                        clicked_recent_idx = Some(idx);
                    }
                }
            });

            if let Some(idx) = clicked_recent_idx {
                if let Some(track) = state.recent_tracks.get(idx).cloned() {
                    let is_cur = state.current_track.as_ref().map(|t| t.id.as_str())
                        == Some(track.id.as_str());
                    if is_cur && !state.is_wave_active {
                        state.toggle_play_pause(backend);
                    } else {
                        let recent_queue: Vec<TrackItem> =
                            state.recent_tracks.iter().take(6).cloned().collect();
                        state.is_wave_active = false;
                        state.play_track_in_queue(track, Some(recent_queue), false, backend);
                    }
                }
            }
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

    // Cached derived artists per `(query, source, search_tracks.len(), search_artists.len())`
    let art_cache_id = Id::new("search_derived_artists_cache");
    let art_cache_key = (
        trimmed_query.clone(),
        state.search_source.clone(),
        state.search_tracks.len(),
        state.search_artists.len(),
    );
    let matched_artists: Arc<Vec<SearchArtistItem>> =
        match ui.ctx().data(|d| d.get_temp::<SearchDerivedArtistsCache>(art_cache_id)) {
            Some(c) if c.key == art_cache_key => Arc::clone(&c.artists),
            _ => {
                let list: Vec<SearchArtistItem> = if !state.search_artists.is_empty() {
                    state.search_artists.iter().take(8).cloned().collect()
                } else {
                    let q_lc = trimmed_query.to_lowercase();
                    let mut derived: BTreeMap<String, (String, Option<String>, Option<String>, u64)> =
                        BTreeMap::new();
                    for tr in &state.search_tracks {
                        for (part_idx, name) in split_artist_tokens(&tr.artist).into_iter().enumerate() {
                            if name.is_empty()
                                || name == "Неизвестный исполнитель"
                                || !name.to_lowercase().contains(&q_lc)
                            {
                                continue;
                            }
                            let key = name.to_lowercase();
                            // Only attach `tr.artist_id` to the primary (first) artist!
                            let candidate_id = if part_idx == 0 {
                                non_empty_id(tr.artist_id.as_deref())
                            } else {
                                None
                            };
                            let entry = derived.entry(key).or_insert_with(|| {
                                (name, candidate_id.clone(), tr.cover_url.clone(), 0)
                            });
                            entry.3 += 1;
                            if entry.1.is_none() && candidate_id.is_some() {
                                entry.1 = candidate_id;
                            }
                            if entry.2.is_none() && tr.cover_url.is_some() {
                                entry.2 = tr.cover_url.clone();
                            }
                        }
                    }
                    let mut rows: Vec<_> = derived.into_values().collect();
                    rows.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(&b.0)));
                    rows.into_iter()
                        .take(8)
                        .map(|(name, aid, cov, cnt)| SearchArtistItem {
                            id: aid.unwrap_or_default(),
                            name,
                            cover_url: cov,
                            tracks_count: cnt,
                        })
                        .collect()
                };
                let arc = Arc::new(list);
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        art_cache_id,
                        SearchDerivedArtistsCache {
                            key: art_cache_key,
                            artists: Arc::clone(&arc),
                        },
                    );
                });
                arc
            }
        };

    // ── Results: «Исполнители» row (up to 8 circular cards) ──────────────────
    if !matched_artists.is_empty() {
        ui.label(FontRole::Section.text("Исполнители", colors.text_primary));
        ui.add_space(10.0);

        let mut open_artist: Option<(String, Option<String>)> = None;
        ScrollKind::Horizontal
            .area("search_artists_row")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for (idx, art) in matched_artists.iter().enumerate() {
                        let (r, resp) =
                            ui.allocate_exact_size(Vec2::new(136.0, 174.0), Sense::click());
                        let ht = MotionSpec::animate_bool(
                            ui,
                            Id::new("srch_art").with((idx, &art.id, &art.name)),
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
                            open_artist =
                                Some((art.name.clone(), non_empty_id(Some(&art.id))));
                        }
                    }
                });
            });

        if let Some((name, id)) = open_artist {
            state.navigate(NavTab::Artist { name, id }, backend);
            return;
        }
        ui.add_space(20.0);
    }

    // ── Results: «Треки (N)» (full viewport-culled list, zero per-frame clone) ──
    if !state.search_tracks.is_empty() {
        let total = state.search_tracks.len();
        ui.label(FontRole::Section.text(
            format!("Треки ({})", total),
            colors.text_primary,
        ));
        ui.add_space(10.0);

        let cur_id = state.current_track.as_ref().map(|t| t.id.as_str());
        let action = render_track_list_actions(
            ui,
            &state.search_tracks,
            None,
            false,
            cur_id,
            state.playback.is_playing,
            state.playback.audio_level,
            &state.favorite_ids,
            images,
            colors,
        );
        if let Some((idx, act)) = action {
            if let Some(track) = state.search_tracks.get(idx).cloned() {
                handle_track_row_action(
                    act,
                    track,
                    |s| s.search_tracks.clone(),
                    None,
                    state,
                    backend,
                );
            }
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
