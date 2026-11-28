use api_client::ApiClientApp;
use api_client::types::{
    AuthKind, HttpMethod, RequestTab, ResponseState, ResponseTab, SidebarTab, SplitLayout,
    ThemePreference,
};
use gpui_kit::test::{TestEventExt, TestQueryExt, TestWindowExt};
use gpui_kit::{
    AppContext, Bounds, ElementId, Entity, TestAppContext, WindowBounds, WindowOptions, px, size,
};

fn open_test_app(
    cx: &mut TestAppContext,
    folder: Option<std::path::PathBuf>,
) -> (gpui_kit::AnyWindowHandle, Entity<ApiClientApp>) {
    cx.update(gpui_kit::init);
    let (handle, app) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Default::default(),
                    size(px(1240.), px(800.)),
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| ApiClientApp::new_in_folder(folder.clone(), true, window, cx)),
        )
        .expect("open test window")
    });
    (handle, app)
}

#[gpui_kit::test]
fn ui_request_tabs_auth_split_and_url_editing(cx: &mut TestAppContext) {
    let (handle, app) = open_test_app(cx, None);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);

        // Initial state
        assert!(window.try_find("title-open-folder").is_none());
        let state = app.read(cx);
        assert_eq!(state.method(), HttpMethod::Get);
        assert_eq!(state.active_tab(), RequestTab::Params);
        assert_eq!(state.split_layout(), SplitLayout::Horizontal);
        assert_eq!(state.auth_kind(), AuthKind::None);
        assert_eq!(state.param_row_count(), 1);
        assert_eq!(state.header_row_count(), 2);
        assert!(!state.is_dirty());
        assert!(state.sidebar_visible());
        assert!(matches!(state.response_state(), ResponseState::Idle));

        // Verify TitleBar and interactive title bar controls respond cleanly
        assert!(window.find("title-bar").visible());
        assert!(window.try_find("window-controls").is_some());

        // Toggle split layout between Horizontal and Vertical
        window.click("split-toggle", cx);
        assert_eq!(app.read(cx).split_layout(), SplitLayout::Vertical);
        window.click("split-toggle", cx);
        assert_eq!(app.read(cx).split_layout(), SplitLayout::Horizontal);

        // Verify default theme preference and switch Light -> Dark -> System via Settings dialog
        assert_eq!(app.read(cx).theme_preference(), ThemePreference::System);
        window.click("settings-btn", cx);
        assert!(window.find("settings-timeout-input").visible());
        window.within("settings-theme-mode").click(2usize, cx);
        assert_eq!(app.read(cx).theme_preference(), ThemePreference::Dark);
        window.within("settings-theme-mode").click(1usize, cx);
        assert_eq!(app.read(cx).theme_preference(), ThemePreference::Light);
        window.within("settings-theme-mode").click(0usize, cx);
        assert_eq!(app.read(cx).theme_preference(), ThemePreference::System);
        window.click("settings-follow-redirects", cx);
        assert!(!app.read(cx).request_options().follow_redirects);
        window.click("settings-done", cx);
        assert!(window.try_find("settings-timeout-input").is_none());

        // Add parameter row via button
        window.click("add-param", cx);
        assert_eq!(app.read(cx).param_row_count(), 2);
        assert!(app.read(cx).is_dirty());

        // Switch to Headers tab (index 1) and add header row
        window.within("request-tabs").click(1usize, cx);
        assert_eq!(app.read(cx).active_tab(), RequestTab::Headers);
        window.click("add-header", cx);
        assert_eq!(app.read(cx).header_row_count(), 3);

        // Switch to Auth tab (index 2) and select Bearer auth
        window.within("request-tabs").click(2usize, cx);
        assert_eq!(app.read(cx).active_tab(), RequestTab::Auth);
        window.within("auth-kind").click(1usize, cx);
        assert_eq!(app.read(cx).auth_kind(), AuthKind::Bearer);
        assert!(window.find("auth-bearer-input").visible());

        // Switch to Body tab (index 3)
        window.within("request-tabs").click(3usize, cx);
        assert_eq!(app.read(cx).active_tab(), RequestTab::Body);
        assert!(window.find("format-body").visible());

        // Edit URL input and verify New resets state cleanly
        window.click("url-input", cx);
        assert_eq!(window.find("url-input").focused(), Some(true));
        window.press("secondary-a", cx);
        window.input("https://example.com/items", cx);
        assert_eq!(
            app.read(cx).url_value(cx).as_ref(),
            "https://example.com/items"
        );

        window.click("new-request", cx);
        // Unsaved changes prompt: Cancel keeps dirty state, Discard resets cleanly.
        assert!(window.find("ok").visible());
        window.click("cancel", cx);
        assert_eq!(
            app.read(cx).url_value(cx).as_ref(),
            "https://example.com/items"
        );
        assert!(app.read(cx).is_dirty());

        window.click("new-request", cx);
        window.click("ok", cx);
        let reset = app.read(cx);
        assert_eq!(reset.url_value(cx).as_ref(), "");
        assert_eq!(reset.param_row_count(), 1);
        assert_eq!(reset.header_row_count(), 2);
        assert_eq!(reset.auth_kind(), AuthKind::None);
        assert!(!reset.is_dirty());
    })
    .unwrap();
}

#[gpui_kit::test]
fn ui_sidebar_toggle_and_git_empty_state(cx: &mut TestAppContext) {
    let (handle, app) = open_test_app(cx, None);

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("open-folder").visible());

        window.click("sidebar-toggle", cx);
        assert!(!app.read(cx).sidebar_visible());
        assert!(window.try_find("open-folder").is_none());

        // Clicking Git status bar button re-opens sidebar on Git tab
        window.click("status-git-btn", cx);
        assert!(app.read(cx).sidebar_visible());
        assert_eq!(app.read(cx).sidebar_tab(), SidebarTab::Git);
        assert!(window.find("open-folder").visible());
        assert!(window.try_find("git-commit").is_none());
        assert!(window.try_find("git-refresh").is_none());

        // Switch back to Requests tab and load a Quick Start sample request
        window.within("sidebar-tabs").click(0usize, cx);
        assert_eq!(app.read(cx).sidebar_tab(), SidebarTab::Files);
        window.click("quick-start-1", cx);
        let sample = app.read(cx);
        assert_eq!(sample.method(), HttpMethod::Post);
        assert_eq!(sample.url_value(cx).as_ref(), "https://httpbin.org/post");
        assert!(!sample.is_dirty());
    })
    .unwrap();
}

#[gpui_kit::test]
fn ui_workspace_filter_load_request_and_git_commit(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().expect("temp dir");
    let mut opts = git2::RepositoryInitOptions::new();
    opts.initial_head("main");
    let repo = git2::Repository::init_opts(dir.path(), &opts).expect("init repo");
    {
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "UI Test").unwrap();
        cfg.set_str("user.email", "ui@example.com").unwrap();
    }

    let req_path = dir.path().join("create-item.json");
    let legacy_json = r#"{
        "name": "Create Item",
        "method": "POST",
        "url": "https://httpbin.org/post",
        "headers": {
            "X-Custom": "abc"
        },
        "body": "{\"hello\":true}"
    }"#;
    std::fs::write(&req_path, legacy_json).expect("write request");

    let second_path = dir.path().join("get-health.json");
    let second_json = r#"{
        "name": "Health Check",
        "method": "GET",
        "url": "https://httpbin.org/get"
    }"#;
    std::fs::write(&second_path, second_json).expect("write second request");

    let (handle, app) = open_test_app(cx, Some(dir.path().to_path_buf()));

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(app.read(cx).visible_request_count(cx), 2);

        // Filter sidebar requests live
        window.click("sidebar-filter", cx);
        window.input("Health", cx);
    })
    .unwrap();

    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(app.read(cx).visible_request_count(cx), 1);

        // Filter to non-existent request and clear via empty-state button
        window.press("secondary-a", cx);
        window.input("zzzz", cx);
    })
    .unwrap();

    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(app.read(cx).visible_request_count(cx), 0);
        window.click("clear-sidebar-filter", cx);
    })
    .unwrap();

    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(app.read(cx).visible_request_count(cx), 2);

        // Load saved request by clicking its sidebar row button
        let row_id = format!("request-row-{}", req_path.display());
        window.click(ElementId::Name(row_id.into()), cx);

        let state = app.read(cx);
        assert_eq!(state.method(), HttpMethod::Post);
        assert_eq!(state.url_value(cx).as_ref(), "https://httpbin.org/post");
        assert_eq!(state.selected_path(), Some(req_path.as_path()));
        assert!(!state.is_dirty());

        // Switch to Git tab and verify negative case: Commit disabled before staging
        window.click("status-git-btn", cx);
        assert!(window.find("git-refresh").visible());
        assert_eq!(window.find("git-commit").disabled(), Some(true));

        // Stage both files
        window.click("git-stage-all", cx);
    })
    .unwrap();

    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("git-unstage-all").visible());
        assert_eq!(window.find("git-commit").disabled(), Some(true));

        // Enter commit message
        let msg_bounds = window.find_by_label("Commit message").bounds();
        window.pointer_down(msg_bounds.center(), gpui_kit::MouseButton::Left, cx);
        window.pointer_up(msg_bounds.center(), gpui_kit::MouseButton::Left, cx);
        window.input("Add sample requests", cx);
    })
    .unwrap();

    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("git-commit").disabled(), None);
        window.click("git-commit", cx);
    })
    .unwrap();

    cx.run_until_parked();

    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("git-stage-all").is_none());
        assert!(window.try_find("git-unstage-all").is_none());
        let repo_after = git2::Repository::open(dir.path()).unwrap();
        let head_commit = repo_after.head().unwrap().peel_to_commit().unwrap();
        assert_eq!(head_commit.message(), Ok("Add sample requests"));
    })
    .unwrap();
}

#[gpui_kit::test]
fn ui_send_request_renders_response_tabs_and_pretty_toggle(cx: &mut TestAppContext) {
    let (handle, app) = open_test_app(cx, None);

    cx.update_window(handle, |_, window, cx| {
        let raw_bytes = br#"{"ok":true,"count":42}"#.to_vec();
        let resp = api_client::request::HttpResponse {
            status_code: 200,
            status_reason: "OK".to_string(),
            headers: vec![
                ("content-type".to_string(), "application/json".to_string()),
                ("x-trace-id".to_string(), "abc-123".to_string()),
            ],
            size_bytes: raw_bytes.len(),
            raw_bytes,
            truncated: false,
        };
        app.update(cx, |this, cx| {
            this.apply_http_response(resp, 12, window, cx);
        });
        window.render_frame(cx);

        assert!(matches!(
            app.read(cx).response_state(),
            ResponseState::Loaded(_)
        ));
        assert!(window.find("toggle-pretty").visible());
        assert!(window.find("copy-response").visible());
        assert!(window.find("save-response").visible());

        // Toggle Pretty -> Raw and switch to Headers tab (index 1)
        window.click("toggle-pretty", cx);
        window.within("response-tabs").click(1usize, cx);
        assert_eq!(app.read(cx).response_tab(), ResponseTab::Headers);
        assert!(window.try_find("toggle-pretty").is_none());
    })
    .unwrap();
}

#[test]
fn main_window_options_configures_cross_platform_controls() {
    let options = api_client::app::main_window_options(None);
    let titlebar = options.titlebar.as_ref().expect("titlebar options");
    assert_eq!(titlebar.title.as_deref(), Some("API Client"));
    assert!(titlebar.appears_transparent);
    assert!(titlebar.traffic_light_position.is_some());
    assert!(options.app_owns_titlebar_drag);
    assert_eq!(
        options.window_decorations,
        Some(gpui_kit::WindowDecorations::Client)
    );
    assert_eq!(options.app_id.as_deref(), Some("api-client"));
    assert!(options.is_resizable);
    assert!(options.is_minimizable);
    assert!(options.is_movable);
    assert!(options.window_min_size.is_some());
}
