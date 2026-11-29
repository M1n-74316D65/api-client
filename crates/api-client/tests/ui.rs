use api_client::actions::{ACTION_CONTEXT, bind_app_keys};
use api_client::main_window_options;
use api_client::shell::WorkspaceShell;
use api_core::types::SavedRequest;
use api_git::diff_view::open_git_diff_sheet;
use api_theme::DEFAULT_ZOOM_FONT_PX;
use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, TestAppContext, WindowBounds, WindowDecorations, WindowOptions, px,
    size,
};
use std::path::Path;
use tempfile::tempdir;

fn open_test_shell(
    width: f32,
    height: f32,
    cx: &mut TestAppContext,
) -> (gpui_kit::AnyWindowHandle, gpui_kit::Entity<WorkspaceShell>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        bind_app_keys(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(width), px(height)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| WorkspaceShell::new(window, cx)),
        )
    })
    .expect("open test shell window")
}

#[test]
fn main_window_options_keep_cross_platform_window_controls() {
    let opts = main_window_options(None);
    assert_eq!(opts.window_min_size, Some(size(px(800.), px(540.))));
    assert_eq!(opts.window_decorations, Some(WindowDecorations::Client));
    assert_eq!(opts.app_id.as_deref(), Some("api-client"));
    assert!(opts.titlebar.is_some());
    assert!(opts.focus);
}

#[gpui_kit::test]
fn multi_tab_isolation_palette_env_diff_and_zoom_work_end_to_end(cx: &mut TestAppContext) {
    let dir = tempdir().expect("temp dir");
    std::fs::write(
        dir.path().join(".env.staging"),
        "API_HOST=https://staging.example.com\nAPI_TOKEN=secret\n",
    )
    .expect("write env");

    let (handle, shell) = open_test_shell(800., 540., cx);
    cx.run_until_parked();

    // 1. Multi-tab isolation: open two distinct requests in separate tabs and verify independence.
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        shell.update(cx, |s, cx| {
            let tab_a = SavedRequest::new("Users", "GET", "{{API_HOST}}/users");
            s.open_saved_request_tab(tab_a, Some(dir.path().join("users.json")), window, cx);
            let tab_b = SavedRequest::new("Orders", "POST", "https://orders.example.com/create");
            s.open_saved_request_tab(tab_b, Some(dir.path().join("orders.json")), window, cx);
            s.set_folder(Some(dir.path().to_path_buf()), window, cx);
            s.refresh_envs_sync(cx);
            s.set_active_env(Some("staging".to_string()), cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.read(|cx| {
        let s = shell.read(cx);
        assert!(s.tab_count() >= 3);
        assert_eq!(s.active_env(), Some("staging"));
        assert_eq!(s.env_profiles().len(), 1);
        assert_eq!(
            s.active_env_vars().get("API_HOST").map(String::as_str),
            Some("https://staging.example.com")
        );
        let active = s.active_session_for_app(cx).expect("active tab");
        assert_eq!(
            active.read(cx).url_value(cx).as_ref(),
            "https://orders.example.com/create"
        );
    });

    // Switch back to Tab A (index 1) and verify its URL is untouched.
    cx.update_window(handle, |_, window, cx| {
        shell.update(cx, |s, cx| s.switch_to_tab_index(1, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.read(|cx| {
        let s = shell.read(cx);
        let active = s.active_session_for_app(cx).expect("tab A");
        assert_eq!(active.read(cx).url_value(cx).as_ref(), "{{API_HOST}}/users");
    });

    // 2. Command palette shortcut Cmd/Ctrl+K opens dialog; Escape closes it.
    cx.update_window(handle, |_, window, cx| {
        window.click("url-input", cx);
        window.render_frame(cx);
        let _ = ACTION_CONTEXT;
        window.press("secondary-k", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(!window.has_active_dialog(cx));
    })
    .unwrap();

    // 3. UI Zoom actions clamp and reset cleanly even at 800x540 minimum viewport.
    cx.update_window(handle, |_, window, cx| {
        window.press("secondary-=", cx);
        window.press("secondary-=", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.read(|cx| {
        assert!((shell.read(cx).font_size_px() - (DEFAULT_ZOOM_FONT_PX + 2.0)).abs() < 0.01);
    });

    cx.update_window(handle, |_, window, cx| {
        window.click("status-zoom-reset", cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();

    cx.read(|cx| {
        assert!((shell.read(cx).font_size_px() - DEFAULT_ZOOM_FONT_PX).abs() < 0.01);
    });

    // 4. Opening a Git diff sheet inside the live shell window renders without clipping/panics.
    cx.update_window(handle, |_, window, cx| {
        open_git_diff_sheet(
            Path::new("users.json"),
            false,
            "diff --git a/users.json b/users.json\n--- a/users.json\n+++ b/users.json\n@@ -1 +1 @@\n-old\n+new\n",
            window,
            cx,
        );
        window.render_frame(cx);
        assert!(window.has_active_sheet(cx));
    })
    .unwrap();
}
