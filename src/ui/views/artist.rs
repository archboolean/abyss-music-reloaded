use std::collections::HashSet;
use std::sync::Arc;

use egui::{Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};

use crate::backend::models::TrackItem;
use crate::backend::providers::{ArtistAlbum, ArtistProfile, SimilarArtist};
use crate::backend::Backend;
use crate::state::{AppState, NavTab};
use crate::ui::anim::paint_shimmer;
use crate::ui::design_system::{
    BorderKind, FontRole, MotionPreset, MotionSpec, RadiusToken, ScrollKind,
};
use crate::ui::icons::{draw_brand_icon, draw_icon, BrandIcon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::home::{render_track_list, render_track_list_limited};
use crate::ui::views::{
    action_pill_button, back_nav_button, draw_chevron_right, format_number_spaced,
    format_release_eyebrow_ru, format_release_type_ru, format_ru_tracks_count,
    format_total_duration_ru, matches_artist_name, non_empty_id, paint_skeleton_track_rows,
    show_adaptive_hero_banner, shuffle_tracks, track_origin_key,
};
use crate::ui::widgets::{accent_button, draw_cover_art};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArtistSubPage {
    Overview,
    AllTracks,
    Albums,
    Similar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArtistPlatformFilter {
    All,
    Spotify,
    Yandex,
    SoundCloud,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AlbumFilter {
    All,
    AlbumsOnly,
    SinglesOnly,
}

#[derive(Clone)]
struct ArtistDerivedCache {
    key: (String, String, usize, usize, usize, usize, usize, usize, usize),
    all_tracks: Arc<Vec<TrackItem>>,
    spotify_tracks: Arc<Vec<TrackItem>>,
    yandex_tracks: Arc<Vec<TrackItem>>,
    soundcloud_tracks: Arc<Vec<TrackItem>>,
    sorted_albums: Arc<Vec<ArtistAlbum>>,
    spotify_albums: Arc<Vec<ArtistAlbum>>,
    yandex_albums: Arc<Vec<ArtistAlbum>>,
    soundcloud_albums: Arc<Vec<ArtistAlbum>>,
    similar_artists: Arc<Vec<SimilarArtist>>,
}

fn is_single_or_ep(raw_type: &str) -> bool {
    let norm = raw_type.trim().to_lowercase();
    matches!(
        norm.as_str(),
        "single" | "сингл" | "ep" | "mini-album" | "мини-альбом" | "single/ep"
    )
}

fn sort_albums_newest(albums: &[ArtistAlbum]) -> Vec<ArtistAlbum> {
    let mut out = albums.to_vec();
    let eff_year = |al: &ArtistAlbum| -> u64 {
        al.year.unwrap_or_else(|| {
            al.release_date
                .as_deref()
                .and_then(|d| d.split('-').next())
                .and_then(|y| y.parse::<u64>().ok())
                .unwrap_or(0)
        })
    };
    out.sort_by(|a, b| {
        eff_year(b)
            .cmp(&eff_year(a))
            .then_with(|| {
                let da = a.release_date.as_deref().unwrap_or("");
                let db = b.release_date.as_deref().unwrap_or("");
                db.cmp(da)
            })
    });
    out
}

fn collect_all_artist_tracks(profile: &ArtistProfile) -> Vec<TrackItem> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tr in profile
        .popular_tracks
        .iter()
        .chain(profile.all_tracks.iter())
    {
        if seen.insert(tr.id.clone()) {
            out.push(tr.clone());
        }
    }
    out
}

fn section_header_with_link(
    ui: &mut Ui,
    _id_salt: &str,
    title: &str,
    link_label: Option<&str>,
    colors: &AbyssColors,
) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(FontRole::Section.text(title, colors.text_primary));
        if let Some(lbl) = link_label {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let font = FontRole::Caption.font_id();
                let g = ui
                    .painter()
                    .layout_no_wrap(lbl.to_string(), font.clone(), colors.text_secondary);
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(g.size().x + 22.0, 26.0), Sense::click());
                let fg = if resp.hovered() {
                    colors.accent
                } else {
                    colors.text_secondary
                };
                ui.painter().text(
                    Pos2::new(r.left() + 2.0, r.center().y),
                    Align2::LEFT_CENTER,
                    lbl,
                    font,
                    fg,
                );
                draw_chevron_right(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(r.right() - 8.0, r.center().y),
                        Vec2::splat(13.0),
                    ),
                    fg,
                );
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    clicked = true;
                }
            });
        }
    });
    clicked
}

fn render_album_card(
    ui: &mut Ui,
    alb: &ArtistAlbum,
    card_w: f32,
    images: &mut ImageCache,
    colors: &AbyssColors,
) -> bool {
    let cov_side = (card_w - 20.0).max(96.0);
    let card_h = cov_side + 66.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
    let ht = MotionSpec::animate_bool(
        ui,
        Id::new("art_alb_card").with(&alb.id).with(&alb.title),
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

    let cov = Rect::from_min_size(r.min + Vec2::new(10.0, 10.0), Vec2::splat(cov_side));
    draw_cover_art(
        ui,
        cov,
        10,
        alb.cover_url.as_deref(),
        None,
        &alb.title,
        images,
        false,
        false,
        0.0,
        colors,
    );

    let type_lbl = format_release_type_ru(&alb.album_type, 0);
    if ht > 0.1 || is_single_or_ep(&alb.album_type) {
        let badge_font = FontId::new(10.0, egui::FontFamily::Name("semibold".into()));
        let bg_g = ui
            .painter()
            .layout_no_wrap(type_lbl.to_string(), badge_font.clone(), Color32::WHITE);
        let br = Rect::from_min_size(
            Pos2::new(cov.left() + 6.0, cov.bottom() - 22.0),
            Vec2::new(bg_g.size().x + 12.0, 17.0),
        );
        ui.painter().rect_filled(
            br,
            CornerRadius::same(6),
            Color32::from_rgba_unmultiplied(12, 12, 18, 200),
        );
        ui.painter().text(
            br.center(),
            Align2::CENTER_CENTER,
            type_lbl,
            badge_font,
            Color32::WHITE,
        );
    }

    let clip = Rect::from_min_max(
        Pos2::new(r.left() + 10.0, cov.bottom() + 8.0),
        Pos2::new(r.right() - 10.0, r.bottom() - 8.0),
    );
    let p = ui.painter().with_clip_rect(clip);
    p.text(
        Pos2::new(clip.left(), clip.top() + 10.0),
        Align2::LEFT_CENTER,
        &alb.title,
        FontRole::Card.font_id(),
        colors.text_primary,
    );
    let sub = match alb.year.filter(|&y| y > 0) {
        Some(y) => format!("{} • {}", y, type_lbl),
        None => type_lbl.to_string(),
    };
    p.text(
        Pos2::new(clip.left(), clip.top() + 30.0),
        Align2::LEFT_CENTER,
        sub,
        FontRole::Micro.font_id(),
        colors.text_muted,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn render_similar_artist_card(
    ui: &mut Ui,
    sim: &SimilarArtist,
    card_w: f32,
    images: &mut ImageCache,
    colors: &AbyssColors,
) -> bool {
    let av_side = (card_w - 28.0).clamp(72.0, 108.0);
    let card_h = av_side + 54.0;
    let (r, resp) = ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
    let ht = MotionSpec::animate_bool(
        ui,
        Id::new("art_sim_card").with(&sim.id).with(&sim.name),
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

    let av_r = Rect::from_center_size(
        Pos2::new(r.center().x, r.top() + 12.0 + av_side * 0.5),
        Vec2::splat(av_side),
    );
    draw_cover_art(
        ui,
        av_r,
        (av_side * 0.5) as u8,
        sim.cover_url.as_deref(),
        None,
        &sim.name,
        images,
        false,
        false,
        0.0,
        colors,
    );

    let clip = Rect::from_min_max(
        Pos2::new(r.left() + 8.0, av_r.bottom() + 6.0),
        Pos2::new(r.right() - 8.0, r.bottom() - 6.0),
    );
    ui.painter().with_clip_rect(clip).text(
        Pos2::new(clip.center().x, clip.center().y),
        Align2::CENTER_CENTER,
        &sim.name,
        FontRole::Card.font_id(),
        colors.text_primary,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Exact 1:1 Artist View matching `src/components/artist_view.tsx` with subpages & «Новый релиз»
pub fn show_artist_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let subpage_id = Id::new("artist_active_subpage");
    let subpage_owner_id = Id::new("artist_subpage_owner");
    let alb_filter_id = Id::new("artist_album_filter");
    let plat_filter_id = Id::new("artist_platform_filter");

    let cur_artist_key = match &state.active_tab {
        NavTab::Artist { name, id } => format!("{}:{}", id.as_deref().unwrap_or(""), name),
        _ => String::new(),
    };

    let last_owner: String = ui
        .ctx()
        .data(|d| d.get_temp::<String>(subpage_owner_id))
        .unwrap_or_default();
    if last_owner != cur_artist_key {
        ui.ctx().data_mut(|d| {
            d.insert_temp(subpage_owner_id, cur_artist_key.clone());
            d.insert_temp(subpage_id, ArtistSubPage::Overview);
            d.insert_temp(alb_filter_id, AlbumFilter::All);
            d.insert_temp(plat_filter_id, ArtistPlatformFilter::All);
        });
    }

    let mut subpage: ArtistSubPage = ui
        .ctx()
        .data(|d| d.get_temp::<ArtistSubPage>(subpage_id))
        .unwrap_or(ArtistSubPage::Overview);
    let mut platform_filter: ArtistPlatformFilter = ui
        .ctx()
        .data(|d| d.get_temp::<ArtistPlatformFilter>(plat_filter_id))
        .unwrap_or(ArtistPlatformFilter::All);

    // Top «← Назад» button: returns to Artist Overview when inside a subpage, otherwise navigates back
    let back_label = if subpage == ArtistSubPage::Overview {
        "Назад"
    } else {
        "К обзору артиста"
    };
    if back_nav_button(ui, "artist_back", back_label, colors).clicked() {
        if subpage != ArtistSubPage::Overview {
            ui.ctx()
                .data_mut(|d| d.insert_temp(subpage_id, ArtistSubPage::Overview));
        } else {
            state.go_back(backend);
        }
        return;
    }
    ui.add_space(12.0);

    if state.artist_loading && state.artist_profile.is_none() {
        let time = ui.ctx().input(|i| i.time);
        let (r, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
        paint_shimmer(ui.painter(), r, colors.bg_surface, time);
        ui.add_space(18.0);
        paint_skeleton_track_rows(ui, 6, colors);
        return;
    }

    if let Some(ref err) = state.artist_error {
        egui::Frame::NONE
            .fill(colors.bg_surface)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(RadiusToken::Lg.corner())
            .inner_margin(egui::Margin::symmetric(24, 26))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(FontRole::Card.text(err, colors.danger));
                });
            });
        return;
    }

    let (
        profile_id,
        profile_name,
        profile_cover_url,
        profile_genres,
        monthly_listeners,
        tracks_count,
        albums_count,
        user_listen_sec,
        derived,
    ) = {
        let Some(profile) = state.artist_profile.as_ref() else {
            return;
        };
        let cache_id = Id::new("artist_derived_cache");
        let cache_key = (
            profile.id.clone(),
            profile.name.clone(),
            profile.popular_tracks.len(),
            profile.all_tracks.len(),
            profile.albums.len(),
            profile.similar_artists.len(),
            profile.platform_catalogs.spotify.tracks.len(),
            profile.platform_catalogs.yandex.tracks.len(),
            profile.platform_catalogs.soundcloud.tracks.len(),
        );
        let derived = match ui.ctx().data(|d| d.get_temp::<ArtistDerivedCache>(cache_id)) {
            Some(c) if c.key == cache_key => c,
            _ => {
                let all_tr = collect_all_artist_tracks(profile);
                let sp_tr = if !profile.platform_catalogs.spotify.tracks.is_empty() {
                    profile.platform_catalogs.spotify.tracks.clone()
                } else {
                    all_tr
                        .iter()
                        .filter(|t| track_origin_key(t) == "spotify")
                        .cloned()
                        .collect()
                };
                let ym_tr = if !profile.platform_catalogs.yandex.tracks.is_empty() {
                    profile.platform_catalogs.yandex.tracks.clone()
                } else {
                    all_tr
                        .iter()
                        .filter(|t| track_origin_key(t) == "yandex")
                        .cloned()
                        .collect()
                };
                let sc_tr = if !profile.platform_catalogs.soundcloud.tracks.is_empty() {
                    profile.platform_catalogs.soundcloud.tracks.clone()
                } else {
                    all_tr
                        .iter()
                        .filter(|t| track_origin_key(t) == "soundcloud")
                        .cloned()
                        .collect()
                };

                let sorted_alb = sort_albums_newest(&profile.albums);
                let sp_alb = if !profile.platform_catalogs.spotify.albums.is_empty() {
                    sort_albums_newest(&profile.platform_catalogs.spotify.albums)
                } else {
                    sorted_alb
                        .iter()
                        .filter(|a| !a.id.chars().all(|c| c.is_ascii_digit()))
                        .cloned()
                        .collect()
                };
                let ym_alb = if !profile.platform_catalogs.yandex.albums.is_empty() {
                    sort_albums_newest(&profile.platform_catalogs.yandex.albums)
                } else {
                    sorted_alb
                        .iter()
                        .filter(|a| !a.id.is_empty() && a.id.chars().all(|c| c.is_ascii_digit()))
                        .cloned()
                        .collect()
                };
                let sc_alb = sort_albums_newest(&profile.platform_catalogs.soundcloud.albums);

                let built = ArtistDerivedCache {
                    key: cache_key,
                    all_tracks: Arc::new(all_tr),
                    spotify_tracks: Arc::new(sp_tr),
                    yandex_tracks: Arc::new(ym_tr),
                    soundcloud_tracks: Arc::new(sc_tr),
                    sorted_albums: Arc::new(sorted_alb),
                    spotify_albums: Arc::new(sp_alb),
                    yandex_albums: Arc::new(ym_alb),
                    soundcloud_albums: Arc::new(sc_alb),
                    similar_artists: Arc::new(profile.similar_artists.clone()),
                };
                ui.ctx().data_mut(|d| {
                    d.insert_temp(cache_id, built.clone());
                });
                built
            }
        };
        (
            profile.id.clone(),
            profile.name.clone(),
            profile.cover_url.clone(),
            profile.genres.iter().take(3).cloned().collect::<Vec<_>>(),
            profile.monthly_listeners,
            profile.tracks_count,
            profile.albums_count,
            profile.listening_sec,
            derived,
        )
    };

    // Если активная вкладка площадки пуста (например, перешли к артисту без SC) — возвращаемся в «Все»
    let active_plat_count = match platform_filter {
        ArtistPlatformFilter::All => derived.all_tracks.len(),
        ArtistPlatformFilter::Spotify => derived.spotify_tracks.len(),
        ArtistPlatformFilter::Yandex => derived.yandex_tracks.len(),
        ArtistPlatformFilter::SoundCloud => derived.soundcloud_tracks.len(),
    };
    if platform_filter != ArtistPlatformFilter::All && active_plat_count == 0 {
        platform_filter = ArtistPlatformFilter::All;
        ui.ctx()
            .data_mut(|d| d.insert_temp(plat_filter_id, platform_filter));
    }

    let all_tracks: Arc<Vec<TrackItem>> = match platform_filter {
        ArtistPlatformFilter::All => Arc::clone(&derived.all_tracks),
        ArtistPlatformFilter::Spotify => Arc::clone(&derived.spotify_tracks),
        ArtistPlatformFilter::Yandex => Arc::clone(&derived.yandex_tracks),
        ArtistPlatformFilter::SoundCloud => Arc::clone(&derived.soundcloud_tracks),
    };
    let sorted_albums: Arc<Vec<ArtistAlbum>> = match platform_filter {
        ArtistPlatformFilter::All => Arc::clone(&derived.sorted_albums),
        ArtistPlatformFilter::Spotify => Arc::clone(&derived.spotify_albums),
        ArtistPlatformFilter::Yandex => Arc::clone(&derived.yandex_albums),
        ArtistPlatformFilter::SoundCloud => Arc::clone(&derived.soundcloud_albums),
    };
    let similar_artists = Arc::clone(&derived.similar_artists);

    // Pre-trigger artist cover upload so dominant color extracts smoothly
    if let Some(ref url) = profile_cover_url {
        let _ = images.get_or_load(ui.ctx(), url);
    }
    let dom = profile_cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    let is_artist_current = !state.is_wave_active
        && state
            .current_track
            .as_ref()
            .map(|cur| {
                all_tracks.iter().any(|t| t.id == cur.id)
                    || matches_artist_name(&cur.artist, &profile_name)
            })
            .unwrap_or(false);
    let is_artist_playing = is_artist_current && state.playback.is_playing;

    let mut hero_play_clicked = false;
    let mut hero_shuffle_clicked = false;
    let mut hero_wave_clicked = false;

    // ── Adaptive Hero Banner (dynamic height) ───────────────────────────────
    show_adaptive_hero_banner(
        ui,
        ("artist_hero", &profile_id, &profile_name),
        196.0,
        dom,
        shaders,
        colors,
        |ui| {
            let compact = ui.available_width() < 460.0;
            let av_side = if compact { 104.0 } else { 148.0 };
            ui.horizontal_top(|ui| {
                let (cov_r, _) = ui.allocate_exact_size(Vec2::splat(av_side), Sense::hover());
                draw_cover_art(
                    ui,
                    cov_r,
                    (av_side * 0.5) as u8,
                    profile_cover_url.as_deref(),
                    None,
                    &profile_name,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );

                ui.add_space(if compact { 14.0 } else { 20.0 });

                ui.vertical(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            egui::RichText::new("ИСПОЛНИТЕЛЬ")
                                .font(FontId::new(
                                    11.5,
                                    egui::FontFamily::Name("semibold".into()),
                                ))
                                .color(colors.accent),
                        );
                        for g in &profile_genres {
                            if !g.trim().is_empty() {
                                ui.label(
                                    FontRole::Micro.text(format!("• {}", g), colors.text_secondary),
                                );
                            }
                        }
                    });

                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(&profile_name)
                                .font(FontId::new(29.0, egui::FontFamily::Name("bold".into())))
                                .color(colors.text_primary),
                        )
                        .truncate(),
                    );

                    ui.add_space(4.0);
                    let mut meta_parts: Vec<String> = Vec::new();
                    if monthly_listeners > 0 {
                        meta_parts.push(format!(
                            "{} слушателей в месяц",
                            format_number_spaced(monthly_listeners)
                        ));
                    }
                    if tracks_count > 0 {
                        meta_parts.push(format_ru_tracks_count(tracks_count as usize));
                    } else if !all_tracks.is_empty() {
                        meta_parts.push(format_ru_tracks_count(all_tracks.len()));
                    }
                    if albums_count > 0 {
                        meta_parts.push(format!("{} релизов", albums_count));
                    } else if !sorted_albums.is_empty() {
                        meta_parts.push(format!("{} релизов", sorted_albums.len()));
                    }
                    if user_listen_sec >= 60 {
                        meta_parts.push(format!(
                            "Вы слушали: {}",
                            format_total_duration_ru(user_listen_sec)
                        ));
                    }
                    if !meta_parts.is_empty()
                        || !derived.spotify_tracks.is_empty()
                        || !derived.yandex_tracks.is_empty()
                        || !derived.soundcloud_tracks.is_empty()
                    {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if !meta_parts.is_empty() {
                                ui.label(FontRole::Caption.text(
                                    meta_parts.join(" • "),
                                    colors.text_secondary,
                                ));
                            }
                            let mut brands: Vec<BrandIcon> = Vec::with_capacity(3);
                            if !derived.spotify_tracks.is_empty() {
                                brands.push(BrandIcon::Spotify);
                            }
                            if !derived.yandex_tracks.is_empty() {
                                brands.push(BrandIcon::YandexMusic);
                            }
                            if !derived.soundcloud_tracks.is_empty() {
                                brands.push(BrandIcon::SoundCloud);
                            }
                            if !brands.is_empty() {
                                if !meta_parts.is_empty() {
                                    ui.label(FontRole::Caption.text("•", colors.text_muted));
                                }
                                for brand in brands {
                                    let sz = if brand == BrandIcon::SoundCloud {
                                        Vec2::new(18.0, 11.0)
                                    } else {
                                        Vec2::splat(13.5)
                                    };
                                    let (ir, _) = ui.allocate_exact_size(
                                        Vec2::new(sz.x, 16.0),
                                        Sense::hover(),
                                    );
                                    draw_brand_icon(
                                        ui.painter(),
                                        Rect::from_center_size(ir.center(), sz),
                                        brand,
                                    );
                                }
                            }
                        });
                    }

                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(10.0, 8.0);

                        if !all_tracks.is_empty() {
                            let play_lbl = if is_artist_playing {
                                "Пауза"
                            } else {
                                "Популярное"
                            };
                            let play_ic = if is_artist_playing {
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

                            if all_tracks.len() > 1
                                && action_pill_button(
                                    ui,
                                    "artist_shuffle",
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

                        if action_pill_button(
                            ui,
                            "artist_wave",
                            "Волна по артисту",
                            Some(Icon::Wave),
                            false,
                            colors,
                        )
                        .clicked()
                        {
                            hero_wave_clicked = true;
                        }
                    });
                });
            });
        },
    );

    if hero_play_clicked {
        if is_artist_current {
            state.toggle_play_pause(backend);
        } else if let Some(first) = all_tracks.first().cloned() {
            state.is_wave_active = false;
            state.play_track_in_queue(first, Some((*all_tracks).clone()), false, backend);
        }
    } else if hero_shuffle_clicked {
        let shuffled = shuffle_tracks(&all_tracks);
        if let Some(first) = shuffled.first().cloned() {
            state.is_wave_active = false;
            state.play_track_in_queue(first, Some(shuffled), false, backend);
        }
    } else if hero_wave_clicked {
        state.start_artist_wave(non_empty_id(Some(&profile_id)), profile_name.clone(), backend);
    }

    ui.add_space(16.0);

    // ── Platform Split Bar (Все / Spotify / Яндекс Музыка / SoundCloud) ─────
    if !derived.all_tracks.is_empty() {
        let mut platform_tabs: Vec<(ArtistPlatformFilter, &str, usize)> = vec![(
            ArtistPlatformFilter::All,
            "Все",
            derived.all_tracks.len(),
        )];
        if !derived.spotify_tracks.is_empty() {
            platform_tabs.push((
                ArtistPlatformFilter::Spotify,
                "Spotify",
                derived.spotify_tracks.len(),
            ));
        }
        if !derived.yandex_tracks.is_empty() {
            platform_tabs.push((
                ArtistPlatformFilter::Yandex,
                "Яндекс Музыка",
                derived.yandex_tracks.len(),
            ));
        }
        if !derived.soundcloud_tracks.is_empty() {
            platform_tabs.push((
                ArtistPlatformFilter::SoundCloud,
                "SoundCloud",
                derived.soundcloud_tracks.len(),
            ));
        }

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            for (plat_kind, label, count) in &platform_tabs {
                let active = platform_filter == *plat_kind;
                let font = FontId::new(12.5, egui::FontFamily::Name("semibold".into()));
                let count_str = count.to_string();
                let count_font = FontId::new(11.5, egui::FontFamily::Name("semibold".into()));

                let lbl_g = ui
                    .painter()
                    .layout_no_wrap((*label).to_string(), font.clone(), Color32::WHITE);
                let cnt_g = ui
                    .painter()
                    .layout_no_wrap(count_str.clone(), count_font.clone(), Color32::WHITE);
                let icon_w = if *plat_kind == ArtistPlatformFilter::SoundCloud {
                    19.0
                } else {
                    14.0
                };
                let pill_w = 13.0 + icon_w + 7.0 + lbl_g.size().x + 7.0 + cnt_g.size().x + 13.0;
                let (r, resp) = ui.allocate_exact_size(Vec2::new(pill_w, 32.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("art_plat_pill").with(*label),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );

                let (bg, fg, border_col) = if active {
                    match plat_kind {
                        ArtistPlatformFilter::All => (
                            colors.contrast_btn_bg,
                            colors.contrast_btn_fg,
                            Color32::TRANSPARENT,
                        ),
                        ArtistPlatformFilter::Spotify => (
                            blend(
                                colors.bg_base,
                                Color32::from_rgb(29, 185, 84),
                                if colors.is_light { 0.16 } else { 0.22 },
                            ),
                            if colors.is_light {
                                Color32::from_rgb(16, 128, 56)
                            } else {
                                Color32::from_rgb(74, 222, 128)
                            },
                            Color32::from_rgb(29, 185, 84),
                        ),
                        ArtistPlatformFilter::Yandex => (
                            blend(
                                colors.bg_base,
                                Color32::from_rgb(255, 204, 0),
                                if colors.is_light { 0.18 } else { 0.20 },
                            ),
                            if colors.is_light {
                                Color32::from_rgb(156, 108, 0)
                            } else {
                                Color32::from_rgb(255, 216, 77)
                            },
                            Color32::from_rgb(235, 180, 0),
                        ),
                        ArtistPlatformFilter::SoundCloud => (
                            blend(
                                colors.bg_base,
                                Color32::from_rgb(255, 85, 0),
                                if colors.is_light { 0.16 } else { 0.22 },
                            ),
                            if colors.is_light {
                                Color32::from_rgb(194, 65, 12)
                            } else {
                                Color32::from_rgb(251, 146, 60)
                            },
                            Color32::from_rgb(255, 85, 0),
                        ),
                    }
                } else {
                    (
                        blend(colors.bg_surface, colors.bg_elevated, ht),
                        if resp.hovered() {
                            colors.text_primary
                        } else {
                            colors.text_secondary
                        },
                        blend(colors.border, colors.border_hover, ht),
                    )
                };

                ui.painter().rect_filled(r, CornerRadius::same(16), bg);
                if border_col != Color32::TRANSPARENT {
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(16),
                        Stroke::new(1.0_f32, border_col),
                        egui::StrokeKind::Inside,
                    );
                }

                let mut x = r.left() + 13.0;
                match plat_kind {
                    ArtistPlatformFilter::All => {
                        let ir = Rect::from_center_size(
                            Pos2::new(x + icon_w * 0.5, r.center().y),
                            Vec2::splat(14.0),
                        );
                        draw_icon(ui.painter(), ir, Icon::Globe, fg);
                    }
                    ArtistPlatformFilter::Spotify => {
                        let ir = Rect::from_center_size(
                            Pos2::new(x + icon_w * 0.5, r.center().y),
                            Vec2::splat(14.0),
                        );
                        draw_brand_icon(ui.painter(), ir, BrandIcon::Spotify);
                    }
                    ArtistPlatformFilter::Yandex => {
                        let ir = Rect::from_center_size(
                            Pos2::new(x + icon_w * 0.5, r.center().y),
                            Vec2::splat(14.0),
                        );
                        draw_brand_icon(ui.painter(), ir, BrandIcon::YandexMusic);
                    }
                    ArtistPlatformFilter::SoundCloud => {
                        let ir = Rect::from_center_size(
                            Pos2::new(x + icon_w * 0.5, r.center().y),
                            Vec2::new(18.5, 11.0),
                        );
                        draw_brand_icon(ui.painter(), ir, BrandIcon::SoundCloud);
                    }
                }
                x += icon_w + 7.0;

                ui.painter().text(
                    Pos2::new(x, r.center().y),
                    Align2::LEFT_CENTER,
                    *label,
                    font,
                    fg,
                );
                x += lbl_g.size().x + 7.0;

                let cnt_col = blend(fg, bg, 0.30);
                ui.painter().text(
                    Pos2::new(x, r.center().y),
                    Align2::LEFT_CENTER,
                    count_str,
                    count_font,
                    cnt_col,
                );

                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    platform_filter = *plat_kind;
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(plat_filter_id, platform_filter));
                }
            }
        });
        ui.add_space(12.0);
    }

    if subpage == ArtistSubPage::Albums && sorted_albums.is_empty() {
        subpage = ArtistSubPage::Overview;
        ui.ctx().data_mut(|d| d.insert_temp(subpage_id, subpage));
    }

    // ── Subpage Segmented Tabs (Обзор / Треки / Альбомы / Похожие) ──────────
    let mut tabs: Vec<(ArtistSubPage, String)> =
        vec![(ArtistSubPage::Overview, "Обзор".to_string())];
    if !all_tracks.is_empty() {
        tabs.push((
            ArtistSubPage::AllTracks,
            format!("Треки ({})", all_tracks.len()),
        ));
    }
    if !sorted_albums.is_empty() {
        tabs.push((
            ArtistSubPage::Albums,
            format!("Релизы ({})", sorted_albums.len()),
        ));
    }
    if !similar_artists.is_empty() {
        tabs.push((
            ArtistSubPage::Similar,
            format!("Похожие ({})", similar_artists.len()),
        ));
    }

    if tabs.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            for (tab_kind, label) in &tabs {
                let active = subpage == *tab_kind;
                let font = FontId::new(13.0, egui::FontFamily::Name("semibold".into()));
                let g = ui
                    .painter()
                    .layout_no_wrap(label.clone(), font.clone(), Color32::WHITE);
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(g.size().x + 26.0, 32.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("art_sub_tab").with(label),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                let bg = if active {
                    colors.accent
                } else {
                    blend(colors.bg_surface, colors.bg_elevated, ht)
                };
                let fg = if active {
                    colors.accent_on
                } else if resp.hovered() {
                    colors.text_primary
                } else {
                    colors.text_secondary
                };
                ui.painter().rect_filled(r, CornerRadius::same(16), bg);
                if !active {
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(16),
                        BorderKind::Glow.stroke(colors, ht),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font, fg);
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    subpage = *tab_kind;
                    ui.ctx().data_mut(|d| d.insert_temp(subpage_id, subpage));
                }
            }
        });
        ui.add_space(18.0);
    }

    let mut open_album: Option<ArtistAlbum> = None;
    let mut open_similar: Option<SimilarArtist> = None;

    match subpage {
        ArtistSubPage::Overview => {
            // 1. «Новый релиз» Featured Highlight Card
            if let Some(latest) = sorted_albums.first() {
                ui.label(FontRole::Section.text("Новый релиз", colors.text_primary));
                ui.add_space(10.0);

                let card_w = ui.available_width().min(540.0);
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(card_w, 104.0), Sense::click());
                let ht = MotionSpec::animate_bool(
                    ui,
                    Id::new("art_latest_rel").with(&latest.id),
                    resp.hovered(),
                    MotionPreset::InteractivePress,
                );
                ui.painter().rect_filled(
                    r,
                    RadiusToken::Lg.corner(),
                    blend(colors.bg_surface, colors.bg_elevated, ht),
                );
                ui.painter().rect_stroke(
                    r,
                    RadiusToken::Lg.corner(),
                    Stroke::new(
                        1.0_f32,
                        blend(with_alpha(colors.accent, 80), colors.accent, ht * 0.7),
                    ),
                    egui::StrokeKind::Inside,
                );

                let cov_r = Rect::from_min_size(r.min + Vec2::new(12.0, 12.0), Vec2::splat(80.0));
                draw_cover_art(
                    ui,
                    cov_r,
                    10,
                    latest.cover_url.as_deref(),
                    None,
                    &latest.title,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );

                let clip = Rect::from_min_max(
                    Pos2::new(cov_r.right() + 16.0, r.top() + 12.0),
                    Pos2::new(r.right() - 42.0, r.bottom() - 12.0),
                );
                let p = ui.painter().with_clip_rect(clip);

                let kind_eyebrow = format_release_eyebrow_ru(&latest.album_type, 0);
                p.text(
                    Pos2::new(clip.left(), clip.top() + 10.0),
                    Align2::LEFT_CENTER,
                    format!("НОВЫЙ РЕЛИЗ • {}", kind_eyebrow),
                    FontId::new(10.5, egui::FontFamily::Name("extrabold".into())),
                    colors.accent,
                );
                p.text(
                    Pos2::new(clip.left(), clip.top() + 36.0),
                    Align2::LEFT_CENTER,
                    &latest.title,
                    FontId::new(17.5, egui::FontFamily::Name("bold".into())),
                    colors.text_primary,
                );
                let date_str = latest
                    .release_date
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| s.chars().take(10).collect::<String>())
                    .or_else(|| latest.year.filter(|&y| y > 0).map(|y| y.to_string()))
                    .unwrap_or_else(|| format_release_type_ru(&latest.album_type, 0).to_string());
                p.text(
                    Pos2::new(clip.left(), clip.top() + 62.0),
                    Align2::LEFT_CENTER,
                    format!("{} • {}", profile_name, date_str),
                    FontRole::Caption.font_id(),
                    colors.text_secondary,
                );

                draw_chevron_right(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(r.right() - 22.0, r.center().y),
                        Vec2::splat(18.0),
                    ),
                    if resp.hovered() {
                        colors.accent
                    } else {
                        colors.text_muted
                    },
                );

                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    open_album = Some(latest.clone());
                }

                ui.add_space(22.0);
            }

            // 2. Popular Tracks (displays 5 visually, queues ALL `all_tracks` on click!)
            if !all_tracks.is_empty() {
                let link = if all_tracks.len() > 5 {
                    Some("Все треки")
                } else {
                    None
                };
                if section_header_with_link(ui, "art_pop_hdr", "Популярные треки", link, colors) {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(subpage_id, ArtistSubPage::AllTracks));
                }
                ui.add_space(8.0);
                render_track_list_limited(
                    ui,
                    &all_tracks,
                    Some(5),
                    false,
                    None,
                    state,
                    backend,
                    images,
                    colors,
                );
            }

            // 3. Albums & Singles horizontal strip
            if !sorted_albums.is_empty() {
                ui.add_space(24.0);
                let link = if sorted_albums.len() > 4 {
                    Some("Все релизы")
                } else {
                    None
                };
                if section_header_with_link(ui, "art_alb_hdr", "Альбомы и синглы", link, colors) {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(subpage_id, ArtistSubPage::Albums));
                }
                ui.add_space(10.0);
                ScrollKind::Horizontal
                    .area("artist_albums_scroll")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            for alb in sorted_albums.iter().take(18) {
                                if render_album_card(ui, alb, 160.0, images, colors) {
                                    open_album = Some(alb.clone());
                                }
                            }
                        });
                    });
            }

            // 4. Similar Artists horizontal strip
            if !similar_artists.is_empty() {
                ui.add_space(24.0);
                let link = if similar_artists.len() > 5 {
                    Some("Смотреть всех")
                } else {
                    None
                };
                if section_header_with_link(
                    ui,
                    "art_sim_hdr",
                    "Похожие исполнители",
                    link,
                    colors,
                ) {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(subpage_id, ArtistSubPage::Similar));
                }
                ui.add_space(10.0);
                ScrollKind::Horizontal
                    .area("artist_similar_scroll")
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            for sim in similar_artists.iter().take(12) {
                                if render_similar_artist_card(ui, sim, 134.0, images, colors) {
                                    open_similar = Some(sim.clone());
                                }
                            }
                        });
                    });
            }
        }

        ArtistSubPage::AllTracks => {
            ui.label(FontRole::Section.text(
                format!("Все треки • {}", format_ru_tracks_count(all_tracks.len())),
                colors.text_primary,
            ));
            ui.add_space(10.0);
            render_track_list(ui, &all_tracks, false, None, state, backend, images, colors);
        }

        ArtistSubPage::Albums => {
            let mut filter: AlbumFilter = ui
                .ctx()
                .data(|d| d.get_temp::<AlbumFilter>(alb_filter_id))
                .unwrap_or(AlbumFilter::All);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                for (kind, lbl) in [
                    (AlbumFilter::All, "Все релизы"),
                    (AlbumFilter::AlbumsOnly, "Альбомы"),
                    (AlbumFilter::SinglesOnly, "Синглы и EP"),
                ] {
                    let active = filter == kind;
                    let font = FontRole::Caption.font_id();
                    let g = ui
                        .painter()
                        .layout_no_wrap(lbl.to_string(), font.clone(), Color32::WHITE);
                    let (r, resp) =
                        ui.allocate_exact_size(Vec2::new(g.size().x + 22.0, 28.0), Sense::click());
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::same(14),
                        if active {
                            colors.contrast_btn_bg
                        } else {
                            colors.bg_surface
                        },
                    );
                    if !active {
                        ui.painter().rect_stroke(
                            r,
                            CornerRadius::same(14),
                            Stroke::new(1.0_f32, colors.border),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        lbl,
                        font,
                        if active {
                            colors.contrast_btn_fg
                        } else {
                            colors.text_secondary
                        },
                    );
                    if resp
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        filter = kind;
                        ui.ctx().data_mut(|d| d.insert_temp(alb_filter_id, filter));
                    }
                }
            });
            ui.add_space(14.0);

            let filtered: Vec<&ArtistAlbum> = sorted_albums
                .iter()
                .filter(|a| match filter {
                    AlbumFilter::All => true,
                    AlbumFilter::AlbumsOnly => !is_single_or_ep(&a.album_type),
                    AlbumFilter::SinglesOnly => is_single_or_ep(&a.album_type),
                })
                .collect();

            if filtered.is_empty() {
                ui.label(FontRole::Caption.text(
                    "В этой категории релизов пока нет",
                    colors.text_muted,
                ));
            } else {
                let avail_w = ui.available_width().max(260.0);
                let gap = 12.0;
                let cols = ((avail_w + gap) / 172.0).floor().max(2.0) as usize;
                let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(132.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::splat(gap);
                    for alb in filtered {
                        if render_album_card(ui, alb, card_w, images, colors) {
                            open_album = Some(alb.clone());
                        }
                    }
                });
            }
        }

        ArtistSubPage::Similar => {
            ui.label(FontRole::Section.text(
                format!("Похожие исполнители ({})", similar_artists.len()),
                colors.text_primary,
            ));
            ui.add_space(12.0);

            let avail_w = ui.available_width().max(260.0);
            let gap = 12.0;
            let cols = ((avail_w + gap) / 148.0).floor().max(2.0) as usize;
            let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(118.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                for sim in similar_artists.iter() {
                    if render_similar_artist_card(ui, sim, card_w, images, colors) {
                        open_similar = Some(sim.clone());
                    }
                }
            });
        }
    }

    if let Some(alb) = open_album {
        state.navigate(
            NavTab::Album {
                name: alb.title,
                artist: Some(profile_name),
                id: non_empty_id(Some(&alb.id)),
            },
            backend,
        );
    } else if let Some(sim) = open_similar {
        state.navigate(
            NavTab::Artist {
                name: sim.name,
                id: non_empty_id(Some(&sim.id)),
            },
            backend,
        );
    }
}
