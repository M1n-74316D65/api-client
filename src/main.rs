use api_client::app::{
    ApiClientApp, CancelRequest, CloseWindow, CopyAsCurl, FormatBody, NewRequest, OpenFolder, Quit,
    SaveRequest, SendRequest, ToggleSidebar, ToggleSplitLayout, ToggleTheme, main_window_options,
};
use api_client::config::AppConfig;
use api_client::theme::apply_theme_preference;
use api_client::types::ThemePreference;
use gpui_kit::*;

fn open_main_window(cx: &mut App) {
    let options = main_window_options(Some(WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(1240.), px(800.)),
        cx,
    ))));
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| ApiClientApp::new(window, cx))
    })
    .expect("Failed to open main window");
}

fn main() {
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_main_window(cx);
        }
        cx.activate(true);
    });
    app.run(|cx| {
        gpui_kit::init(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());

        let config = AppConfig::load();
        let initial_pref = ThemePreference::from_config(config.theme_mode.as_deref());
        apply_theme_preference(initial_pref, None, cx);

        // Bind platform-native shortcuts so Kbd displays ⌘ on macOS and Ctrl elsewhere.
        #[cfg(target_os = "macos")]
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-enter", SendRequest, Some("ApiClient")),
            KeyBinding::new("escape", CancelRequest, Some("ApiClient")),
            KeyBinding::new("cmd-s", SaveRequest, Some("ApiClient")),
            KeyBinding::new("cmd-n", NewRequest, Some("ApiClient")),
            KeyBinding::new("cmd-o", OpenFolder, Some("ApiClient")),
            KeyBinding::new("cmd-b", ToggleSidebar, Some("ApiClient")),
            KeyBinding::new("cmd-\\", ToggleSplitLayout, Some("ApiClient")),
            KeyBinding::new("cmd-shift-t", ToggleTheme, Some("ApiClient")),
            KeyBinding::new("cmd-shift-f", FormatBody, Some("ApiClient")),
            KeyBinding::new("cmd-shift-c", CopyAsCurl, Some("ApiClient")),
            KeyBinding::new("cmd-w", CloseWindow, Some("ApiClient")),
        ]);

        #[cfg(not(target_os = "macos"))]
        cx.bind_keys([
            KeyBinding::new("ctrl-enter", SendRequest, Some("ApiClient")),
            KeyBinding::new("escape", CancelRequest, Some("ApiClient")),
            KeyBinding::new("ctrl-s", SaveRequest, Some("ApiClient")),
            KeyBinding::new("ctrl-n", NewRequest, Some("ApiClient")),
            KeyBinding::new("ctrl-o", OpenFolder, Some("ApiClient")),
            KeyBinding::new("ctrl-b", ToggleSidebar, Some("ApiClient")),
            KeyBinding::new("ctrl-\\", ToggleSplitLayout, Some("ApiClient")),
            KeyBinding::new("ctrl-shift-t", ToggleTheme, Some("ApiClient")),
            KeyBinding::new("ctrl-shift-f", FormatBody, Some("ApiClient")),
            KeyBinding::new("ctrl-shift-c", CopyAsCurl, Some("ApiClient")),
            KeyBinding::new("ctrl-w", CloseWindow, Some("ApiClient")),
        ]);

        #[cfg(target_os = "macos")]
        cx.set_menus([
            Menu {
                name: "API Client".into(),
                items: vec![
                    MenuItem::action("New Request", NewRequest),
                    MenuItem::action("Open Folder…", OpenFolder),
                    MenuItem::action("Save Request", SaveRequest),
                    MenuItem::separator(),
                    MenuItem::action("Close Window", CloseWindow),
                    MenuItem::action("Quit API Client", Quit),
                ],
                disabled: false,
            },
            Menu {
                name: "Request".into(),
                items: vec![
                    MenuItem::action("Send Request", SendRequest),
                    MenuItem::action("Cancel Request", CancelRequest),
                    MenuItem::separator(),
                    MenuItem::action("Format JSON Body", FormatBody),
                    MenuItem::action("Copy as cURL", CopyAsCurl),
                ],
                disabled: false,
            },
            Menu {
                name: "View".into(),
                items: vec![
                    MenuItem::action("Toggle Sidebar", ToggleSidebar),
                    MenuItem::action("Toggle Split Orientation", ToggleSplitLayout),
                    MenuItem::action("Toggle Theme", ToggleTheme),
                ],
                disabled: false,
            },
        ]);

        open_main_window(cx);
        cx.activate(true);
    });
}
