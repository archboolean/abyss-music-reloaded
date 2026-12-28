use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

use crate::backend::Backend;
use crate::events::ToastKind;
use crate::state::{AppState, NavTab};
use crate::ui::design_system::FontRole;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::images::ImageCache;
use crate::ui::theme::{blend, with_alpha, AbyssColors};
use crate::ui::views::home::render_track_list;
use crate::ui::widgets::{accent_button, draw_cover_art};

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

fn playlist_pill_button(
    ui: &mut Ui,
    label: &str,
    icon: Option<Icon>,
    fg_color: Color32,
    border_tint: Option<Color32>,
    colors: &AbyssColors,
) -> Response {
    let font = FontId::new(12.5, egui::FontFamily::Name("semibold".into()));
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), fg_color);
    let icon_w = if icon.is_some() { 18.0 } else { 0.0 };
    let desired = Vec2::new(galley.size().x + icon_w + 26.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let ht = ui.ctx().animate_bool(resp.id, resp.hovered());
    let bg = blend(colors.bg_elevated, colors.bg_hover, ht * 0.65);
    let border = border_tint.unwrap_or_else(|| blend(colors.border, colors.border_hover, ht));

    ui.painter().rect_filled(rect, CornerRadius::same(17), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(17),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    let mut x = rect.left() + 13.0;
    if let Some(ic) = icon {
        let ir = Rect::from_center_size(Pos2::new(x + 6.5, rect.center().y), Vec2::splat(13.5));
        draw_icon(ui.painter(), ir, ic, fg_color);
        x += 18.0;
    }
    ui.painter().text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg_color,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn show_playlist_view(
    ui: &mut Ui,
    playlist_id: &str,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    colors: &AbyssColors,
) {
    let Some(playlist) = state.playlists.iter().find(|p| p.id == playlist_id).cloned() else {
        ui.label(FontRole::Body.text("Плейлист не найден", colors.text_muted));
        return;
    };
    let tracks = state
        .playlist_tracks_cache
        .get(playlist_id)
        .cloned()
        .unwrap_or_default();

    let cover_url = playlist
        .cover_url
        .as_deref()
        .filter(|u| !u.trim().is_empty())
        .or_else(|| {
            tracks
                .iter()
                .find_map(|t| t.cover_url.as_deref().filter(|u| !u.trim().is_empty()))
        });

    let dom = cover_url
        .and_then(|u| images.dominant_color(u))
        .unwrap_or(colors.accent);

    // Rounded header banner card matching favorites.rs & old Tauri app
    let (hdr_r, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 196.0), Sense::hover());
    let radius = CornerRadius::same(18);
    ui.painter()
        .rect_filled(hdr_r, radius, blend(colors.bg_surface, dom, 0.20));
    {
        let p = ui.painter().with_clip_rect(hdr_r.shrink(2.0));
        p.circle_filled(
            Pos2::new(hdr_r.left() + 140.0, hdr_r.center().y),
            88.0,
            with_alpha(dom, 34),
        );
        p.circle_filled(
            Pos2::new(hdr_r.right() - 120.0, hdr_r.center().y + 10.0),
            76.0,
            with_alpha(colors.accent2, 22),
        );
    }
    ui.painter().rect_stroke(
        hdr_r,
        radius,
        Stroke::new(1.0_f32, blend(colors.border, with_alpha(dom, 95), 0.30)),
        egui::StrokeKind::Inside,
    );

    let total_secs: u64 = tracks.iter().map(|t| t.duration_seconds).sum();
    let n = tracks.len();
    let meta = format!(
        "{} {} • {}",
        n,
        plural_tracks(n),
        format_total_duration(total_secs)
    );

    let mut hdr_ui = ui.new_child(egui::UiBuilder::new().max_rect(hdr_r.shrink(22.0)));
    hdr_ui.horizontal_centered(|ui| {
        // 138x138 rounded cover art on the left (or styled gradient + music icon tile)
        let (tile_r, tile_resp) = ui.allocate_exact_size(Vec2::splat(138.0), Sense::click());
        if let Some(cov) = cover_url {
            draw_cover_art(
                ui,
                tile_r,
                16,
                Some(cov),
                None,
                &playlist.name,
                images,
                false,
                false,
                0.0,
                colors,
            );
            ui.painter().rect_stroke(
                tile_r,
                CornerRadius::same(16),
                Stroke::new(1.0_f32, with_alpha(Color32::WHITE, 20)),
                egui::StrokeKind::Inside,
            );
        } else {
            ui.painter().rect_filled(
                tile_r,
                CornerRadius::same(16),
                blend(colors.bg_base, colors.accent, 0.24),
            );
            ui.painter().rect_stroke(
                tile_r,
                CornerRadius::same(16),
                Stroke::new(1.0_f32, blend(colors.border, colors.accent, 0.35)),
                egui::StrokeKind::Inside,
            );
            draw_icon(
                ui.painter(),
                tile_r.shrink(44.0),
                Icon::Music,
                colors.text_primary,
            );
        }
        if tile_resp
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            if let Some(first) = tracks.first().cloned() {
                state.is_wave_active = false;
                state.play_track_in_queue(first, Some(tracks.clone()), false, backend);
            }
        }

        ui.add_space(22.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(FontRole::Eyebrow.text("Плейлист", colors.accent));

            let is_renaming = state.renaming_playlist_id.as_deref() == Some(playlist_id);
            if is_renaming {
                ui.horizontal(|ui| {
                    let resp = ui.add_sized(
                        Vec2::new(260.0, 34.0),
                        egui::TextEdit::singleline(&mut state.renaming_playlist_name)
                            .font(FontId::new(20.0, egui::FontFamily::Name("bold".into()))),
                    );
                    if playlist_pill_button(
                        ui,
                        "Сохранить",
                        Some(Icon::Check),
                        colors.accent,
                        Some(with_alpha(colors.accent, 130)),
                        colors,
                    )
                    .clicked()
                        || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        let new_name = state.renaming_playlist_name.trim().to_string();
                        if !new_name.is_empty()
                            && backend.rename_playlist(playlist_id, &new_name).is_ok()
                        {
                            if let Some(p) =
                                state.playlists.iter_mut().find(|p| p.id == playlist_id)
                            {
                                p.name = new_name;
                            }
                        }
                        state.renaming_playlist_id = None;
                    }
                    if playlist_pill_button(ui, "Отмена", None, colors.text_secondary, None, colors)
                        .clicked()
                    {
                        state.renaming_playlist_id = None;
                    }
                });
            } else {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&playlist.name)
                            .font(FontId::new(28.0, egui::FontFamily::Name("bold".into())))
                            .color(colors.text_primary),
                    )
                    .truncate(),
                );
            }

            ui.label(FontRole::Caption.text(meta, colors.text_secondary));
            ui.add_space(8.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                if accent_button(ui, "Слушать", Some(Icon::Play), colors)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    if let Some(first) = tracks.first().cloned() {
                        state.is_wave_active = false;
                        state.play_track_in_queue(first, Some(tracks.clone()), false, backend);
                    }
                }
                if playlist_pill_button(
                    ui,
                    "Скачать оффлайн",
                    Some(Icon::Download),
                    colors.text_primary,
                    None,
                    colors,
                )
                .clicked()
                {
                    for t in tracks.iter().take(30) {
                        backend.prefetch_track_async(t.audio_url.clone());
                    }
                    state.push_toast(ToastKind::Info, "Кэширование плейлиста запущено");
                }
                if playlist_pill_button(
                    ui,
                    "Экспорт .m3u8",
                    Some(Icon::Share),
                    colors.text_primary,
                    None,
                    colors,
                )
                .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(format!("{}.m3u8", playlist.name))
                        .add_filter("M3U8 Playlist", &["m3u8", "m3u"])
                        .save_file()
                    {
                        match backend.export_playlist_m3u(playlist_id, &path.to_string_lossy()) {
                            Ok(exported) => state.push_toast(
                                ToastKind::Success,
                                format!("Экспортировано {} треков в M3U8", exported),
                            ),
                            Err(e) => state.push_toast(ToastKind::Error, e),
                        }
                    }
                }
                if !is_renaming
                    && playlist_pill_button(
                        ui,
                        "Переименовать",
                        None,
                        colors.text_primary,
                        None,
                        colors,
                    )
                    .clicked()
                {
                    state.renaming_playlist_id = Some(playlist_id.to_string());
                    state.renaming_playlist_name = playlist.name.clone();
                }
                if playlist_pill_button(
                    ui,
                    "Удалить",
                    Some(Icon::Trash),
                    colors.danger,
                    Some(with_alpha(colors.danger, 95)),
                    colors,
                )
                .clicked()
                {
                    if backend.delete_playlist(playlist_id).is_ok() {
                        state.playlists.retain(|p| p.id != playlist_id);
                        state.navigate(NavTab::Home, backend);
                        state.push_toast(ToastKind::Info, "Плейлист удалён");
                    }
                }
            });
        });
    });

    ui.add_space(18.0);

    if tracks.is_empty() {
        ui.add_space(20.0);
        ui.label(FontRole::Body.text(
            "В этом плейлисте пока нет треков. Нажмите «+» на любом треке, чтобы добавить его сюда.",
            colors.text_muted,
        ));
    } else {
        render_track_list(ui, &tracks, true, Some(playlist_id), state, backend, images, colors);
    }
}
