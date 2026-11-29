use gpui_kit::{Action, App, KeyBinding, actions};

pub const ACTION_CONTEXT: &str = "ApiClient";

actions!(
    api_client,
    [
        SendRequest,
        CancelRequest,
        SaveRequest,
        NewTab,
        CloseTab,
        CloseWindow,
        OpenFolder,
        ToggleSidebar,
        ToggleSplitLayout,
        ToggleTheme,
        OpenCommandPalette,
        OpenSettings,
        FocusUrl,
        FormatBody,
        CopyAsCurl,
        ImportCurl,
        ZoomIn,
        ZoomOut,
        ResetZoom,
        SwitchTab1,
        SwitchTab2,
        SwitchTab3,
        SwitchTab4,
        SwitchTab5,
        SwitchTab6,
        SwitchTab7,
        SwitchTab8,
        SwitchTab9,
        Quit,
    ]
);

#[cfg(target_os = "macos")]
macro_rules! mod_key {
    ($k:literal) => {
        concat!("cmd-", $k)
    };
}

#[cfg(not(target_os = "macos"))]
macro_rules! mod_key {
    ($k:literal) => {
        concat!("ctrl-", $k)
    };
}

/// Register all application keybindings. Must run BEFORE `cx.set_menus(...)` on macOS
/// so menu items display their resolved shortcut hints automatically.
pub fn bind_app_keys(cx: &mut App) {
    let ctx = Some(ACTION_CONTEXT);
    cx.bind_keys([
        #[cfg(target_os = "macos")]
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new(mod_key!("enter"), SendRequest, ctx),
        KeyBinding::new("escape", CancelRequest, ctx),
        KeyBinding::new(mod_key!("s"), SaveRequest, ctx),
        KeyBinding::new(mod_key!("n"), NewTab, ctx),
        KeyBinding::new(mod_key!("t"), NewTab, ctx),
        KeyBinding::new(mod_key!("w"), CloseTab, ctx),
        KeyBinding::new(mod_key!("shift-w"), CloseWindow, ctx),
        KeyBinding::new(mod_key!("o"), OpenFolder, ctx),
        KeyBinding::new(mod_key!("b"), ToggleSidebar, ctx),
        KeyBinding::new(mod_key!("\\"), ToggleSplitLayout, ctx),
        KeyBinding::new(mod_key!("shift-t"), ToggleTheme, ctx),
        KeyBinding::new(mod_key!("k"), OpenCommandPalette, ctx),
        KeyBinding::new(mod_key!(","), OpenSettings, ctx),
        KeyBinding::new(mod_key!("l"), FocusUrl, ctx),
        KeyBinding::new(mod_key!("shift-f"), FormatBody, ctx),
        KeyBinding::new(mod_key!("shift-c"), CopyAsCurl, ctx),
        KeyBinding::new(mod_key!("i"), ImportCurl, ctx),
        KeyBinding::new(mod_key!("="), ZoomIn, ctx),
        KeyBinding::new(mod_key!("+"), ZoomIn, ctx),
        KeyBinding::new(mod_key!("-"), ZoomOut, ctx),
        KeyBinding::new(mod_key!("0"), ResetZoom, ctx),
        KeyBinding::new(mod_key!("1"), SwitchTab1, ctx),
        KeyBinding::new(mod_key!("2"), SwitchTab2, ctx),
        KeyBinding::new(mod_key!("3"), SwitchTab3, ctx),
        KeyBinding::new(mod_key!("4"), SwitchTab4, ctx),
        KeyBinding::new(mod_key!("5"), SwitchTab5, ctx),
        KeyBinding::new(mod_key!("6"), SwitchTab6, ctx),
        KeyBinding::new(mod_key!("7"), SwitchTab7, ctx),
        KeyBinding::new(mod_key!("8"), SwitchTab8, ctx),
        KeyBinding::new(mod_key!("9"), SwitchTab9, ctx),
    ]);
}

/// Shortcut hints passed to `RequestSession` for tooltips and button `Kbd` badges.
pub fn session_shortcut_hints() -> Vec<(&'static dyn Action, &'static str)> {
    vec![
        (&SendRequest, ACTION_CONTEXT),
        (&SaveRequest, ACTION_CONTEXT),
        (&FormatBody, ACTION_CONTEXT),
        (&CopyAsCurl, ACTION_CONTEXT),
        (&FocusUrl, ACTION_CONTEXT),
    ]
}
