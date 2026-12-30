pub mod command_palette;
pub mod equalizer;
pub mod import_modal;
pub mod now_playing;
pub mod playlist_picker;
pub mod queue_drawer;
pub mod room_panel;
pub mod settings;
pub mod wave_modal;

use crate::backend::Backend;
use crate::state::AppState;
use crate::ui::images::ImageCache;
use crate::ui::shaders::SharedShaders;
use crate::ui::theme::AbyssColors;

pub fn show_all_overlays(
    ctx: &egui::Context,
    state: &mut AppState,
    backend: &Backend,
    images: &mut ImageCache,
    shaders: &SharedShaders,
    colors: &AbyssColors,
) {
    room_panel::show_room_panel(ctx, state, backend, images, shaders, colors);
    now_playing::show_now_playing_overlay(ctx, state, backend, images, shaders, colors);
    queue_drawer::show_queue_drawer(ctx, state, backend, images, shaders, colors);
    equalizer::show_equalizer_modal(ctx, state, backend, shaders, colors);
    wave_modal::show_wave_modal(ctx, state, backend, shaders, colors);
    settings::show_settings_modal(ctx, state, backend, images, shaders, colors);
    import_modal::show_import_modal(ctx, state, backend, shaders, colors);
    command_palette::show_command_palette(ctx, state, backend, shaders, colors);
    playlist_picker::show_playlist_picker(ctx, state, backend, shaders, colors);
}
