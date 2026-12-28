use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::state::{AppState, NavTab};
use crate::ui::anim::paint_shimmer;
use crate::ui::icons::{draw_brand_icon, draw_icon, BrandIcon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::{accent_button, draw_cover_art};

fn format_thousands(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push(' ');
        }
        out.push(b as char);
    }
    out
}

fn plural_ru(n: u64, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    let m100 = n % 100;
    let m10 = n % 10;
    if (11..=14).contains(&m100) {
        many
    } else if m10 == 1 {
        one
    } else if (2..=4).contains(&m10) {
        few
    } else {
        many
    }
}

fn format_release_type(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "single" => "Сингл",
        "ep" | "mini-album" => "EP",
        "compilation" => "Сборник",
        _ => "Альбом",
    }
}

fn artist_pill_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    active: bool,
    colors: &AbyssColors,
) -> Response {
    let font = FontId::new(13.0, egui::FontFamily::Name("semibold".into()));
    let fg = if active {
        colors.accent
    } else {
        colors.text_primary
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), fg);
    let icon_w = if icon.is_some() { 20.0 } else { 0.0 };
    let desired = Vec2::new(galley.size().x + icon_w + 28.0, 36.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let ht = ui.ctx().animate_bool(resp.id, resp.hovered());

    let base_bg = if active {
        with_alpha(colors.accent, 30)
    } else {
        colors.bg_elevated
    };
    let bg = blend(base_bg, colors.bg_hover, ht * 0.55);
    let border = if active {
        with_alpha(colors.accent, 145)
    } else {
        blend(colors.border, colors.border_hover, ht)
    };

    ui.painter().rect_filled(rect, CornerRadius::same(18), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(18),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    let mut x = rect.left() + 14.0;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(Pos2::new(x + 7.0, rect.center().y), Vec2::splat(14.5));
        draw_icon(ui.painter(), ir, ic, fg);
        x += 20.0;
    }
    ui.painter().text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn show_artist_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    if state.artist_loading {
        let time = ui.ctx().input(|i| i.time);
        let (r, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 200.0), Sense::hover());
        paint_shimmer(ui.painter(), r, colors.bg_surface, time);
        ui.add_space(16.0);
        for _ in 0..5 {
            let (tr, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::hover());
            paint_shimmer(ui.painter(), tr, colors.bg_surface, time);
            ui.add_space(6.0);
        }
        return;
    }

    if let Some(ref err) = state.artist_error {
        ui.label(egui::RichText::new(err).color(colors.danger).size(15.0));
        return;
    }

    let Some(profile) = state.artist_profile.clone() else {
        return;
    };

    // Кнопка «← Назад» как на скрине 2 (ALBLAK 52)
    if ui
        .add(
            egui::Button::new(
                egui::RichText::new("←  Назад")
                    .size(12.5)
                    .color(colors.text_secondary),
            )
            .fill(colors.bg_elevated)
            .stroke(Stroke::new(1.0_f32, colors.border))
            .corner_radius(CornerRadius::same(10))
            .min_size(Vec2::new(88.0, 32.0)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        state.navigate(NavTab::Home, backend);
        return;
    }
    ui.add_space(12.0);

    // Adaptive banner colored from artist's cover art (чистая ровная шапка без жёстких кругов!)
    let dom = profile
        .cover_url
        .as_deref()
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    let (hdr_r, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 200.0), Sense::hover());
    let radius = CornerRadius::same(18);
    ui.painter()
        .rect_filled(hdr_r, radius, blend(colors.bg_surface, dom, 0.20));
    ui.painter().rect_stroke(
        hdr_r,
        radius,
        Stroke::new(1.0_f32, blend(colors.border, with_alpha(dom, 100), 0.28)),
        egui::StrokeKind::Inside,
    );

    let is_liked = state.is_artist_liked(&profile.name);

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(22.0)));
    hdr_ui.horizontal_centered(|ui| {
        let (cov_r, _) = ui.allocate_exact_size(Vec2::splat(144.0), Sense::hover());
        draw_cover_art(
            ui,
            cov_r,
            72,
            profile.cover_url.as_deref(),
            None,
            &profile.name,
            images,
            false,
            false,
            0.0,
            colors,
        );
        ui.painter().circle_stroke(
            cov_r.center(),
            72.0,
            Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 26)),
        );

        ui.add_space(22.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(
                egui::RichText::new("Исполнитель")
                    .font(FontId::new(12.5, egui::FontFamily::Name("medium".into())))
                    .color(colors.text_secondary),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&profile.name)
                        .font(FontId::new(34.0, egui::FontFamily::Name("bold".into())))
                        .color(colors.text_primary),
                )
                .truncate(),
            );

            let tr_cnt = if profile.tracks_count > 0 {
                profile.tracks_count
            } else {
                profile.all_tracks.len().max(profile.popular_tracks.len()) as u64
            };
            let tr_word = plural_ru(tr_cnt, "трек", "трека", "треков");
            let meta = if profile.monthly_listeners > 0 {
                format!(
                    "{} слушателей в месяц • {} {}",
                    format_thousands(profile.monthly_listeners),
                    tr_cnt,
                    tr_word
                )
            } else if profile.likes_count > 0 {
                format!(
                    "{} слушателей • {} {}",
                    format_thousands(profile.likes_count),
                    tr_cnt,
                    tr_word
                )
            } else {
                format!("{} {}", tr_cnt, tr_word)
            };
            ui.label(
                egui::RichText::new(meta)
                    .size(13.0)
                    .color(colors.text_secondary),
            );

            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                if accent_button(ui, "Слушать", Some(Icon::Play), colors)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    let queue = if !profile.popular_tracks.is_empty() {
                        profile.popular_tracks.clone()
                    } else {
                        profile.all_tracks.clone()
                    };
                    if let Some(first) = queue.first().cloned() {
                        state.is_wave_active = false;
                        state.play_track_in_queue(first, Some(queue), false, backend);
                    }
                }
                if artist_pill_button(ui, "Волна по артисту", Some(Icon::Wave), false, colors)
                    .clicked()
                {
                    state.start_artist_wave(
                        Some(profile.id.clone()),
                        profile.name.clone(),
                        backend,
                    );
                }
                // Круглая кнопка лайка артиста 36x36 (1-в-1 со скрином ALBLAK 52)
                let (hr, hresp) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                let hht = ui.ctx().animate_bool(hresp.id, hresp.hovered());
                ui.painter().circle_filled(
                    hr.center(),
                    18.0,
                    if is_liked {
                        with_alpha(colors.accent, 34)
                    } else {
                        blend(colors.bg_elevated, colors.bg_hover, hht * 0.5)
                    },
                );
                ui.painter().circle_stroke(
                    hr.center(),
                    18.0,
                    Stroke::new(
                        1.0_f32,
                        if is_liked {
                            with_alpha(colors.accent, 145)
                        } else {
                            blend(colors.border, colors.border_hover, hht)
                        },
                    ),
                );
                draw_icon(
                    ui.painter(),
                    hr.shrink(9.5),
                    if is_liked {
                        Icon::HeartFilled
                    } else {
                        Icon::Heart
                    },
                    if is_liked {
                        colors.accent
                    } else {
                        colors.text_secondary
                    },
                );
                if hresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if is_liked {
                        "Убрать из любимых исполнителей"
                    } else {
                        "Добавить в любимые исполнители"
                    })
                    .clicked()
                {
                    state.toggle_liked_artist(&profile.name, backend);
                }
            });
        });
    });

    // Вкладки площадок (Все / Яндекс Музыка / Spotify / SoundCloud) как в v2.1.2
    let all_src_tracks: Vec<_> = if !profile.all_tracks.is_empty() {
        profile.all_tracks.clone()
    } else {
        profile.popular_tracks.clone()
    };
    let is_ym = |t: &crate::backend::models::TrackItem| {
        t.origin_source.as_deref() == Some("yandex")
            || t.source_type == "yandex"
            || t.id.starts_with("ym-")
    };
    let is_sp = |t: &crate::backend::models::TrackItem| {
        t.origin_source.as_deref() == Some("spotify")
            || t.source_type == "spotify"
            || t.id.starts_with("sp-")
    };
    let is_sc = |t: &crate::backend::models::TrackItem| {
        t.origin_source.as_deref() == Some("soundcloud")
            || t.source_type == "soundcloud"
            || t.id.starts_with("sc-")
    };
    let cnt_all = all_src_tracks.len();
    let cnt_ym = all_src_tracks.iter().filter(|t| is_ym(t)).count();
    let cnt_sp = all_src_tracks.iter().filter(|t| is_sp(t)).count();
    let cnt_sc = all_src_tracks.iter().filter(|t| is_sc(t)).count();

    let tab_mem_id = egui::Id::new("artist_platform_tab")
        .with(&profile.id)
        .with(&profile.name);
    let mut active_plat: u8 = ui.ctx().data(|d| d.get_temp(tab_mem_id)).unwrap_or(0);
    // Reset to "Все" if active platform has 0 tracks for this artist
    if (active_plat == 1 && cnt_ym == 0)
        || (active_plat == 2 && cnt_sp == 0)
        || (active_plat == 3 && cnt_sc == 0)
        || active_plat > 3
    {
        active_plat = 0;
        ui.ctx().data_mut(|d| d.insert_temp(tab_mem_id, active_plat));
    }

    if cnt_all > 0 {
        ui.add_space(18.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
            for (idx, label, cnt, brand) in [
                (0u8, "Все", cnt_all, None),
                (1u8, "Яндекс Музыка", cnt_ym, Some(BrandIcon::YandexMusic)),
                (2u8, "Spotify", cnt_sp, Some(BrandIcon::Spotify)),
                (3u8, "SoundCloud", cnt_sc, Some(BrandIcon::SoundCloud)),
            ] {
                if idx != 0 && cnt == 0 {
                    continue;
                }
                let active = active_plat == idx;
                let text = format!("{}  {}", label, cnt);
                let font = FontId::new(12.5, egui::FontFamily::Name("semibold".into()));
                let g = ui
                    .painter()
                    .layout_no_wrap(text.clone(), font.clone(), colors.text_primary);
                let icon_w = 18.0;
                let (r, resp) = ui.allocate_exact_size(
                    Vec2::new(g.size().x + icon_w + 26.0, 32.0),
                    Sense::click(),
                );
                let ht = ui.ctx().animate_bool(resp.id, resp.hovered());
                let bg = if active {
                    colors.contrast_btn_bg
                } else {
                    blend(colors.bg_elevated, colors.bg_hover, ht * 0.5)
                };
                let fg = if active {
                    colors.contrast_btn_fg
                } else {
                    colors.text_secondary
                };
                ui.painter().rect_filled(r, CornerRadius::same(16), bg);
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(16),
                    Stroke::new(
                        1.0_f32,
                        if active {
                            colors.contrast_btn_bg
                        } else {
                            blend(colors.border, colors.border_hover, ht)
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                let icon_center = Pos2::new(r.left() + 18.0, r.center().y);
                match brand {
                    Some(BrandIcon::SoundCloud) => {
                        draw_brand_icon(
                            ui.painter(),
                            Rect::from_center_size(icon_center, Vec2::new(16.0, 10.0)),
                            BrandIcon::SoundCloud,
                        );
                    }
                    Some(b) => {
                        draw_brand_icon(
                            ui.painter(),
                            Rect::from_center_size(icon_center, Vec2::splat(13.5)),
                            b,
                        );
                    }
                    None => {
                        draw_icon(
                            ui.painter(),
                            Rect::from_center_size(icon_center, Vec2::splat(13.5)),
                            Icon::Globe,
                            fg,
                        );
                    }
                }
                ui.painter().text(
                    Pos2::new(r.left() + 31.0, r.center().y),
                    Align2::LEFT_CENTER,
                    text,
                    font,
                    fg,
                );
                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    active_plat = idx;
                    ui.ctx().data_mut(|d| d.insert_temp(tab_mem_id, active_plat));
                }
            }
        });

        let shown_tracks: Vec<_> = match active_plat {
            1 => all_src_tracks.iter().filter(|t| is_ym(t)).cloned().collect(),
            2 => all_src_tracks.iter().filter(|t| is_sp(t)).cloned().collect(),
            3 => all_src_tracks.iter().filter(|t| is_sc(t)).cloned().collect(),
            _ => all_src_tracks,
        };

        let tracks_exp_id = egui::Id::new("artist_show_all_tracks")
            .with(&profile.id)
            .with(&profile.name)
            .with(active_plat);
        let mut show_all_tracks: bool =
            ui.ctx().data(|d| d.get_temp(tracks_exp_id)).unwrap_or(false);

        ui.add_space(16.0);

        // 2-колоночный блок как на скрине ALBLAK 52: слева Популярные треки + Знакомое вам, справа Новый релиз
        let newest_release = profile
            .albums
            .iter()
            .max_by_key(|a| a.year.unwrap_or(0))
            .cloned();
        let avail_w = ui.available_width();
        let use_two_cols = newest_release.is_some() && avail_w >= 760.0;
        let right_col_w = if use_two_cols { 216.0 } else { 0.0 };
        let gap_w = if use_two_cols { 28.0 } else { 0.0 };
        let left_col_w = (avail_w - right_col_w - gap_w).max(320.0);

        let artist_lower = profile.name.to_lowercase();
        let known_tracks: Vec<_> = state
            .favorite_online
            .iter()
            .filter(|t| t.artist.to_lowercase().contains(&artist_lower))
            .cloned()
            .collect();

        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(left_col_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("Популярные треки")
                                .font(FontId::new(19.0, egui::FontFamily::Name("bold".into())))
                                .color(colors.text_primary),
                        );
                        if shown_tracks.len() > 5 {
                            ui.add_space(8.0);
                            let lbl = if show_all_tracks {
                                "Свернуть".to_string()
                            } else {
                                format!("Показать все ({})", shown_tracks.len())
                            };
                            if artist_pill_button(ui, &lbl, None, false, colors).clicked() {
                                show_all_tracks = !show_all_tracks;
                                ui.ctx()
                                    .data_mut(|d| d.insert_temp(tracks_exp_id, show_all_tracks));
                            }
                        }
                    });
                    ui.add_space(8.0);

                    let visible_slice = if !show_all_tracks && shown_tracks.len() > 5 {
                        &shown_tracks[..5]
                    } else {
                        &shown_tracks[..]
                    };
                    render_track_list(ui, visible_slice, false, None, state, backend, images, colors);

                    if !known_tracks.is_empty() {
                        ui.add_space(16.0);
                        let (kr, kresp) = ui.allocate_exact_size(
                            Vec2::new(250.0_f32.min(left_col_w), 64.0),
                            Sense::click(),
                        );
                        let kht = ui.ctx().animate_bool(kresp.id, kresp.hovered());
                        ui.painter().rect_filled(
                            kr,
                            CornerRadius::same(14),
                            blend(colors.bg_surface, colors.bg_elevated, kht),
                        );
                        ui.painter().rect_stroke(
                            kr,
                            CornerRadius::same(14),
                            Stroke::new(1.0_f32, blend(colors.border, colors.border_hover, kht)),
                            egui::StrokeKind::Inside,
                        );
                        let icon_box = Rect::from_min_size(
                            Pos2::new(kr.left() + 12.0, kr.center().y - 20.0),
                            Vec2::splat(40.0),
                        );
                        ui.painter()
                            .rect_filled(icon_box, CornerRadius::same(10), colors.accent);
                        draw_icon(
                            ui.painter(),
                            icon_box.shrink(10.0),
                            Icon::HeartFilled,
                            colors.accent_on,
                        );
                        ui.painter().text(
                            Pos2::new(icon_box.right() + 12.0, kr.center().y - 9.0),
                            Align2::LEFT_CENTER,
                            "Знакомое вам  ›",
                            FontId::new(13.5, egui::FontFamily::Name("semibold".into())),
                            colors.text_primary,
                        );
                        let kw = plural_ru(known_tracks.len() as u64, "трек", "трека", "треков");
                        ui.painter().text(
                            Pos2::new(icon_box.right() + 12.0, kr.center().y + 10.0),
                            Align2::LEFT_CENTER,
                            format!("{} {}", known_tracks.len(), kw),
                            FontId::proportional(11.5),
                            colors.text_muted,
                        );
                        if kresp
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            if let Some(first) = known_tracks.first().cloned() {
                                state.is_wave_active = false;
                                state.play_track_in_queue(
                                    first,
                                    Some(known_tracks.clone()),
                                    false,
                                    backend,
                                );
                            }
                        }
                    }
                },
            );

            if use_two_cols {
                if let Some(rel) = newest_release {
                    ui.add_space(gap_w);
                    ui.allocate_ui_with_layout(
                        Vec2::new(right_col_w, 0.0),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.label(
                                egui::RichText::new("Новый релиз")
                                    .font(FontId::new(19.0, egui::FontFamily::Name("bold".into())))
                                    .color(colors.text_primary),
                            );
                            ui.add_space(10.0);
                            let (cov_r, cov_resp) =
                                ui.allocate_exact_size(Vec2::splat(right_col_w), Sense::click());
                            draw_cover_art(
                                ui,
                                cov_r,
                                14,
                                rel.cover_url.as_deref(),
                                None,
                                &rel.title,
                                images,
                                false,
                                false,
                                0.0,
                                colors,
                            );
                            ui.add_space(8.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&rel.title)
                                        .font(FontId::new(14.0, egui::FontFamily::Name("semibold".into())))
                                        .color(colors.text_primary),
                                )
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&profile.name)
                                        .size(12.5)
                                        .color(colors.text_secondary),
                                )
                                .truncate(),
                            );
                            let rel_type = format_release_type(&rel.album_type);
                            let sub = match rel.year {
                                Some(y) => format!("{} • {}", y, rel_type),
                                None => rel_type.to_string(),
                            };
                            ui.label(
                                egui::RichText::new(sub)
                                    .size(11.5)
                                    .color(colors.text_muted),
                            );
                            if cov_resp
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                state.navigate(
                                    NavTab::Album {
                                        name: rel.title.clone(),
                                        artist: Some(profile.name.clone()),
                                        id: Some(rel.id.clone()),
                                    },
                                    backend,
                                );
                            }
                        },
                    );
                }
            }
        });
    }

    // Albums & Singles — clean responsive wrapping grid
    if !profile.albums.is_empty() {
        let albums_exp_id = egui::Id::new("artist_show_all_albums")
            .with(&profile.id)
            .with(&profile.name);
        let mut show_all_albums: bool =
            ui.ctx().data(|d| d.get_temp(albums_exp_id)).unwrap_or(false);

        ui.add_space(26.0);
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Альбомы и синглы")
                    .font(FontId::new(19.0, egui::FontFamily::Name("bold".into())))
                    .color(colors.text_primary),
            );
            if profile.albums.len() > 12 {
                ui.add_space(8.0);
                let lbl = if show_all_albums {
                    "Свернуть".to_string()
                } else {
                    format!("Показать все ({})", profile.albums.len())
                };
                if artist_pill_button(ui, &lbl, None, false, colors).clicked() {
                    show_all_albums = !show_all_albums;
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(albums_exp_id, show_all_albums));
                }
            }
        });
        ui.add_space(12.0);

        let album_limit = if show_all_albums {
            profile.albums.len()
        } else {
            profile.albums.len().min(12)
        };

        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
            for alb in profile.albums.iter().take(album_limit) {
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(156.0, 210.0), Sense::click());
                let ht = ui.ctx().animate_bool(resp.id, resp.hovered());
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same(14),
                    blend(colors.bg_surface, colors.bg_elevated, ht),
                );
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(14),
                    Stroke::new(1.0_f32, blend(colors.border, colors.border_hover, ht)),
                    egui::StrokeKind::Inside,
                );

                let cov = Rect::from_min_size(r.min + Vec2::new(10.0, 10.0), Vec2::splat(136.0));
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

                let clip = Rect::from_min_max(
                    Pos2::new(r.left() + 10.0, cov.bottom() + 8.0),
                    Pos2::new(r.right() - 10.0, r.bottom() - 8.0),
                );
                let p = ui.painter().with_clip_rect(clip);
                p.text(
                    Pos2::new(clip.left(), clip.top() + 10.0),
                    Align2::LEFT_CENTER,
                    &alb.title,
                    FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
                    colors.text_primary,
                );
                let rel_type = format_release_type(&alb.album_type);
                let sub = match alb.year {
                    Some(y) => format!("{} • {}", y, rel_type),
                    None => rel_type.to_string(),
                };
                p.text(
                    Pos2::new(clip.left(), clip.top() + 30.0),
                    Align2::LEFT_CENTER,
                    sub,
                    FontId::proportional(11.5),
                    colors.text_muted,
                );

                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.navigate(
                        NavTab::Album {
                            name: alb.title.clone(),
                            artist: Some(profile.name.clone()),
                            id: Some(alb.id.clone()),
                        },
                        backend,
                    );
                }
            }
        });
    }

    // Similar Artists — clean rounded cards with circular avatars matching artist_view.tsx
    if !profile.similar_artists.is_empty() {
        ui.add_space(26.0);
        ui.label(
            egui::RichText::new("Похожие исполнители")
                .font(FontId::new(19.0, egui::FontFamily::Name("bold".into())))
                .color(colors.text_primary),
        );
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(12.0, 12.0);
            for sim in profile.similar_artists.iter().take(12) {
                let (r, resp) =
                    ui.allocate_exact_size(Vec2::new(128.0, 152.0), Sense::click());
                let ht = ui.ctx().animate_bool(resp.id, resp.hovered());
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same(14),
                    blend(colors.bg_surface, colors.bg_elevated, ht),
                );
                ui.painter().rect_stroke(
                    r,
                    CornerRadius::same(14),
                    Stroke::new(1.0_f32, blend(colors.border, colors.border_hover, ht)),
                    egui::StrokeKind::Inside,
                );

                let av_r = Rect::from_center_size(
                    Pos2::new(r.center().x, r.top() + 56.0),
                    Vec2::splat(80.0),
                );
                draw_cover_art(
                    ui,
                    av_r,
                    40,
                    sim.cover_url.as_deref(),
                    None,
                    &sim.name,
                    images,
                    false,
                    false,
                    0.0,
                    colors,
                );
                ui.painter().circle_stroke(
                    av_r.center(),
                    40.0,
                    Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 20)),
                );

                let name_clip = Rect::from_min_max(
                    Pos2::new(r.left() + 8.0, av_r.bottom() + 8.0),
                    Pos2::new(r.right() - 8.0, r.bottom() - 8.0),
                );
                ui.painter().with_clip_rect(name_clip).text(
                    name_clip.center(),
                    Align2::CENTER_CENTER,
                    &sim.name,
                    FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
                    colors.text_primary,
                );

                if resp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    state.navigate(
                        NavTab::Artist {
                            name: sim.name.clone(),
                            id: Some(sim.id.clone()),
                        },
                        backend,
                    );
                }
            }
        });
    }
}
