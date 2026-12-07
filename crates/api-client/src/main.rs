#[cfg(target_os = "macos")]
use api_client::actions::{
    CancelRequest, CloseTab, CloseWindow, CopyAsCurl, FocusUrl, FormatBody, ImportCurl, NewTab,
    OpenCommandPalette, OpenFolder, OpenSettings, ResetZoom, SaveRequest, SendRequest,
    ToggleSidebar, ToggleSplitLayout, ToggleTheme, ZoomIn, ZoomOut,
};
use api_client::actions::{Quit, bind_app_keys};
use api_client::main_window_options;
use api_client::services::AppServices;
use api_client::shell::WorkspaceShell;
use api_core::types::ThemePreference;
use api_theme::apply_theme_preference;
#[cfg(target_os = "macos")]
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::{App, AppContext as _, Bounds, WindowBounds, px, size};
#[cfg(target_os = "macos")]
use gpui_kit::{Menu, MenuItem, OsAction};

fn open_main_window(cx: &mut App) {
    let options = main_window_options(Some(WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(1240.), px(800.)),
        cx,
    ))));
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| WorkspaceShell::new(window, cx))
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

        let services = AppServices::load_default();
        let initial_pref = match services.config.theme_mode.as_deref() {
            Some("light") => ThemePreference::Light,
            Some("dark") => ThemePreference::Dark,
            _ => ThemePreference::System,
        };
        cx.set_global(services);
        apply_theme_preference(initial_pref, None, cx);

        // Register keybindings before menus so macOS displays resolved shortcuts.
        bind_app_keys(cx);

        #[cfg(target_os = "macos")]
        cx.set_menus([
            Menu {
                name: "API Client".into(),
                items: vec![
                    MenuItem::action("Settings…", OpenSettings),
                    MenuItem::separator(),
                    MenuItem::action("Quit API Client", Quit),
                ],
                disabled: false,
            },
            Menu {
                name: "File".into(),
                items: vec![
                    MenuItem::action("New Request Tab", NewTab),
                    MenuItem::action("Open Folder…", OpenFolder),
                    MenuItem::action("Import cURL…", ImportCurl),
                    MenuItem::action("Save Request", SaveRequest),
                    MenuItem::separator(),
                    MenuItem::action("Close Tab", CloseTab),
                    MenuItem::action("Close Window", CloseWindow),
                ],
                disabled: false,
            },
            Menu {
                name: "Edit".into(),
                items: vec![
                    MenuItem::os_action("Undo", Undo, OsAction::Undo),
                    MenuItem::os_action("Redo", Redo, OsAction::Redo),
                    MenuItem::separator(),
                    MenuItem::os_action("Cut", Cut, OsAction::Cut),
                    MenuItem::os_action("Copy", Copy, OsAction::Copy),
                    MenuItem::os_action("Paste", Paste, OsAction::Paste),
                    MenuItem::separator(),
                    MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
                ],
                disabled: false,
            },
            Menu {
                name: "Request".into(),
                items: vec![
                    MenuItem::action("Send Request", SendRequest),
                    MenuItem::action("Cancel Request", CancelRequest),
                    MenuItem::separator(),
                    MenuItem::action("Focus URL Bar", FocusUrl),
                    MenuItem::action("Format JSON Body", FormatBody),
                    MenuItem::action("Copy as cURL", CopyAsCurl),
                ],
                disabled: false,
            },
            Menu {
                name: "View".into(),
                items: vec![
                    MenuItem::action("Command Palette…", OpenCommandPalette),
                    MenuItem::separator(),
                    MenuItem::action("Toggle Sidebar", ToggleSidebar),
                    MenuItem::action("Toggle Split Orientation", ToggleSplitLayout),
                    MenuItem::action("Toggle Theme", ToggleTheme),
                    MenuItem::separator(),
                    MenuItem::action("Zoom In", ZoomIn),
                    MenuItem::action("Zoom Out", ZoomOut),
                    MenuItem::action("Actual Size", ResetZoom),
                ],
                disabled: false,
            },
        ]);

        open_main_window(cx);
        cx.activate(true);
    });
}
