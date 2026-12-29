pub mod album;
pub mod artist;
pub mod curated;
pub mod favorites;
pub mod home;
pub mod library;
pub mod playlist;
pub mod search;
pub mod stats;

use egui::Ui;

use crate::backend::Backend;
use crate::state::{AppState, NavTab};
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::AbyssColors;

pub fn show_active_view(
    ui: &mut Ui,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    let tab = state.active_tab.clone();
    match tab {
        NavTab::Home => home::show_home_view(ui, state, backend, images, shaders, colors),
        NavTab::Search => search::show_search_view(ui, state, backend, images, colors),
        NavTab::Favorites => favorites::show_favorites_view(ui, state, backend, images, shaders, colors),
        NavTab::Library => library::show_library_view(ui, state, backend, images, colors),
        NavTab::Stats => stats::show_stats_view(ui, state, backend, images, shaders, colors),
        NavTab::Playlist(pid) => {
            playlist::show_playlist_view(ui, &pid, state, backend, images, colors)
        }
        NavTab::Curated(cid) => {
            curated::show_curated_view(ui, &cid, state, backend, images, colors)
        }
        NavTab::Artist { .. } => artist::show_artist_view(ui, state, backend, images, colors),
        NavTab::Album { .. } => album::show_album_view(ui, state, backend, images, colors),
    }
}
