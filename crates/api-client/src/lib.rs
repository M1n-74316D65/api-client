pub mod actions;
pub mod services;
pub mod shell;

use gpui_kit::component::TitleBar;
use gpui_kit::{TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, px, size};

/// Shared window options configuring native and client-side window controls
/// across macOS, Windows, and Linux.
pub fn main_window_options(bounds: Option<WindowBounds>) -> WindowOptions {
    WindowOptions {
        window_bounds: bounds,
        window_min_size: Some(size(px(800.), px(540.))),
        titlebar: Some(TitlebarOptions {
            title: Some("API Client".into()),
            ..TitleBar::title_bar_options()
        }),
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some("api-client".into()),
        focus: true,
        ..TitleBar::window_options()
    }
}
