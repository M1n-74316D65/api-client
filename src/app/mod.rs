mod request_pane;
mod response_pane;
mod settings_dialog;
mod sidebar;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::input::{EditorState, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{
    IconName, IndexPath, Sizable as _, TitleBar, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::components::git_panel::{GitPanel, GitPanelEvent};
use crate::config::AppConfig;
use crate::git::{GitFileChange, GitService};
use crate::request::{self, RequestOptions};
use crate::types::{
    AuthKind, FileEntry, HttpMethod, KeyValueRow, RequestTab, ResponseData, ResponseState,
    ResponseTab, SavedAuth, SavedKeyValue, SavedRequest, SidebarTab, SplitLayout, ThemePreference,
};
use crate::workspace;

const MAX_RESPONSE_DISPLAY_BYTES: usize = 200_000;

pub(super) const QUICK_START_REQUESTS: [(&str, HttpMethod, &str, &str); 3] = [
    ("Get JSON", HttpMethod::Get, "https://httpbin.org/get", ""),
    (
        "Create Item",
        HttpMethod::Post,
        "https://httpbin.org/post",
        "{\n  \"name\": \"sample\",\n  \"active\": true\n}",
    ),
    (
        "GitHub Zen",
        HttpMethod::Get,
        "https://api.github.com/zen",
        "",
    ),
];

// Keyboard actions scoped to the `ApiClient` key context.
actions!(
    api_client,
    [
        SendRequest,
        CancelRequest,
        SaveRequest,
        NewRequest,
        OpenFolder,
        ToggleSidebar,
        ToggleSplitLayout,
        ToggleTheme,
        CloseWindow,
        Quit,
        FormatBody,
        CopyAsCurl
    ]
);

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

/// Root application view owning request state, workspace files, Git integration, and layout.
pub struct ApiClientApp {
    focus_handle: FocusHandle,
    method: HttpMethod,
    method_select: Entity<SelectState<SearchableVec<SharedString>>>,
    name_input: Entity<InputState>,
    url_input: Entity<InputState>,
    body_input: Entity<EditorState>,
    response_viewer: Entity<EditorState>,
    // Auth state
    auth_kind: AuthKind,
    auth_bearer_input: Entity<InputState>,
    auth_basic_user_input: Entity<InputState>,
    auth_basic_pass_input: Entity<InputState>,
    auth_apikey_header_input: Entity<InputState>,
    auth_apikey_value_input: Entity<InputState>,
    // Params & headers
    params: Vec<KeyValueRow>,
    headers: Vec<KeyValueRow>,
    kv_subscriptions: Vec<(u64, Subscription)>,
    next_row_id: u64,
    // Layout & request/response state
    active_tab: RequestTab,
    response_tab: ResponseTab,
    split_layout: SplitLayout,
    theme_preference: ThemePreference,
    response_pretty: bool,
    response_state: ResponseState,
    request_options: RequestOptions,
    is_dirty: bool,
    suppress_dirty: bool,
    request_revision: u64,
    active_request_task: Option<Task<()>>,
    // Sidebar & workspace state
    sidebar_visible: bool,
    sidebar_tab: SidebarTab,
    sidebar_filter: Entity<InputState>,
    current_folder: Option<PathBuf>,
    folder_revision: u64,
    saved_requests: Vec<FileEntry>,
    selected_path: Option<PathBuf>,
    rename_input: Entity<InputState>,
    renaming_path: Option<PathBuf>,
    // Git state (operations execute on the background executor)
    has_git_repo: bool,
    git_revision: u64,
    git_panel: Entity<GitPanel>,
    current_branch: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl ApiClientApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let config = AppConfig::load();
        let current_folder = config.last_opened_folder.clone().filter(|p| p.is_dir());
        let split_layout = SplitLayout::from_config(config.split_layout.as_deref());
        let theme_preference = ThemePreference::from_config(config.theme_mode.as_deref());
        let request_options = RequestOptions {
            timeout_secs: config.timeout_secs.unwrap_or(30).clamp(1, 300),
            follow_redirects: config.follow_redirects.unwrap_or(true),
            allow_insecure_tls: config.allow_insecure_tls.unwrap_or(false),
        };
        Self::new_in_folder_with_config(
            current_folder,
            config.sidebar_visible.unwrap_or(true),
            split_layout,
            theme_preference,
            request_options,
            window,
            cx,
        )
    }

    pub fn new_in_folder(
        current_folder: Option<PathBuf>,
        sidebar_visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_in_folder_with_config(
            current_folder,
            sidebar_visible,
            SplitLayout::Horizontal,
            ThemePreference::System,
            RequestOptions::default(),
            window,
            cx,
        )
    }

    fn new_in_folder_with_config(
        current_folder: Option<PathBuf>,
        sidebar_visible: bool,
        split_layout: SplitLayout,
        theme_preference: ThemePreference,
        request_options: RequestOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(false);

        let method_items = SearchableVec::new(
            HttpMethod::ALL
                .iter()
                .map(|m| SharedString::from(m.as_str()))
                .collect::<Vec<_>>(),
        );
        let method_select =
            cx.new(|cx| SelectState::new(method_items, Some(IndexPath::default()), window, cx));

        let name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Request name")
                .default_value("New Request")
        });

        let url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://api.example.com/resource")
                .default_value("https://httpbin.org/get")
        });

        let rename_input = cx.new(|cx| InputState::new(window, cx).placeholder("Request name"));
        let sidebar_filter =
            cx.new(|cx| InputState::new(window, cx).placeholder("Filter requests…"));

        let body_input = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .auto_close(true)
                .smart_indent(true)
                .soft_wrap(true)
                .placeholder("Enter request body (JSON, text, etc.)")
        });

        let response_viewer = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language("json")
                .soft_wrap(true);
            state.set_readonly(true, cx);
            state
        });

        let auth_bearer_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Paste bearer token…")
        });
        let auth_basic_user_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Username"));
        let auth_basic_pass_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("Password")
        });
        let auth_apikey_header_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Header name")
                .default_value("X-API-Key")
        });
        let auth_apikey_value_input = cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder("API key value")
        });

        let saved_requests = current_folder
            .as_deref()
            .map(workspace::scan_folder)
            .unwrap_or_default();

        let (has_git_repo, current_branch, initial_changes) = match current_folder.as_deref() {
            Some(folder) => match GitService::new(folder) {
                Ok(service) => (
                    true,
                    service.get_current_branch().ok(),
                    service.get_status().unwrap_or_default(),
                ),
                Err(_) => (false, None, Vec::new()),
            },
            None => (false, None, Vec::new()),
        };

        let git_panel = cx.new(|cx| GitPanel::new(window, cx));
        if has_git_repo {
            let branch = current_branch.clone();
            git_panel.update(cx, |panel, cx| {
                panel.set_repo_state(true, branch, initial_changes, cx);
            });
        }

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &url_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.send_request(window, cx),
                InputEvent::Change => this.mark_dirty(cx),
                _ => {}
            },
        ));

        for dirty_input in [
            &name_input,
            &auth_bearer_input,
            &auth_basic_user_input,
            &auth_basic_pass_input,
            &auth_apikey_header_input,
            &auth_apikey_value_input,
        ] {
            subscriptions.push(
                cx.subscribe(dirty_input, |this, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.mark_dirty(cx);
                    }
                }),
            );
        }

        subscriptions.push(
            cx.subscribe(&body_input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.mark_dirty(cx);
                }
            }),
        );

        subscriptions.push(
            cx.subscribe(&sidebar_filter, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        );

        subscriptions.push(cx.subscribe_in(
            &rename_input,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.confirm_renaming(window, cx);
                }
            },
        ));

        subscriptions.push(cx.subscribe(
            &method_select,
            |this, _, event: &SelectEvent<SearchableVec<SharedString>>, cx| {
                if let SelectEvent::Confirm(Some(value)) = event {
                    this.method = HttpMethod::from_str_lossy(value.as_ref());
                    this.mark_dirty(cx);
                }
            },
        ));

        subscriptions.push(cx.subscribe_in(
            &git_panel,
            window,
            |this, _, event: &GitPanelEvent, window, cx| {
                this.handle_git_event(event, window, cx);
            },
        ));

        let app_weak = cx.weak_entity();
        subscriptions.push(window.observe_window_appearance(move |window, cx| {
            let _ = app_weak.update(cx, |this, cx| {
                if this.theme_preference == ThemePreference::System {
                    crate::theme::apply_theme_preference(ThemePreference::System, Some(window), cx);
                    cx.notify();
                }
            });
        }));

        let mut app = Self {
            focus_handle,
            method: HttpMethod::Get,
            method_select,
            name_input,
            url_input,
            body_input,
            response_viewer,
            auth_kind: AuthKind::None,
            auth_bearer_input,
            auth_basic_user_input,
            auth_basic_pass_input,
            auth_apikey_header_input,
            auth_apikey_value_input,
            params: Vec::new(),
            headers: Vec::new(),
            kv_subscriptions: Vec::new(),
            next_row_id: 1,
            active_tab: RequestTab::Params,
            response_tab: ResponseTab::Body,
            split_layout,
            theme_preference,
            response_pretty: true,
            response_state: ResponseState::Idle,
            request_options,
            is_dirty: false,
            suppress_dirty: false,
            request_revision: 0,
            active_request_task: None,
            sidebar_visible,
            sidebar_tab: SidebarTab::Files,
            sidebar_filter,
            current_folder,
            folder_revision: 0,
            saved_requests,
            selected_path: None,
            rename_input,
            renaming_path: None,
            has_git_repo,
            git_revision: 0,
            git_panel,
            current_branch,
            _subscriptions: subscriptions,
        };

        app.suppress_dirty = true;
        app.push_param_row("", "", true, window, cx);
        app.push_header_row("Content-Type", "application/json", true, window, cx);
        app.push_header_row("", "", true, window, cx);
        app.suppress_dirty = false;
        app
    }

    pub fn method(&self) -> HttpMethod {
        self.method
    }

    pub fn active_tab(&self) -> RequestTab {
        self.active_tab
    }

    pub fn response_tab(&self) -> ResponseTab {
        self.response_tab
    }

    pub fn split_layout(&self) -> SplitLayout {
        self.split_layout
    }

    pub fn theme_preference(&self) -> ThemePreference {
        self.theme_preference
    }

    pub fn auth_kind(&self) -> AuthKind {
        self.auth_kind
    }

    pub fn is_dirty(&self) -> bool {
        self.is_dirty
    }

    pub fn sidebar_visible(&self) -> bool {
        self.sidebar_visible
    }

    pub fn sidebar_tab(&self) -> SidebarTab {
        self.sidebar_tab
    }

    pub fn param_row_count(&self) -> usize {
        self.params.len()
    }

    pub fn header_row_count(&self) -> usize {
        self.headers.len()
    }

    pub fn url_value(&self, cx: &App) -> SharedString {
        self.url_input.read(cx).value()
    }

    pub fn response_state(&self) -> &ResponseState {
        &self.response_state
    }

    pub fn selected_path(&self) -> Option<&Path> {
        self.selected_path.as_deref()
    }

    pub fn visible_request_count(&self, cx: &App) -> usize {
        self.filtered_requests(cx).len()
    }

    pub fn request_options(&self) -> RequestOptions {
        self.request_options
    }

    fn mark_dirty(&mut self, cx: &mut Context<Self>) {
        if !self.suppress_dirty {
            self.is_dirty = true;
            cx.notify();
        }
    }

    fn filtered_requests(&self, cx: &App) -> Vec<FileEntry> {
        let query = self.sidebar_filter.read(cx).value();
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return self.saved_requests.clone();
        }
        self.saved_requests
            .iter()
            .filter(|entry| {
                let name_match = entry.name.to_ascii_lowercase().contains(&needle);
                let dir_match = entry
                    .relative_dir
                    .as_deref()
                    .is_some_and(|d| d.to_ascii_lowercase().contains(&needle));
                let method_match = entry
                    .method
                    .map(|m| m.as_str().to_ascii_lowercase().contains(&needle))
                    .unwrap_or(false);
                name_match || dir_match || method_match
            })
            .cloned()
            .collect()
    }

    fn alloc_kv_row(
        &mut self,
        key: &str,
        value: &str,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> KeyValueRow {
        let id = self.next_row_id;
        self.next_row_id += 1;

        let key_owned = key.to_string();
        let value_owned = value.to_string();

        let key_input = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder("Key");
            if key_owned.is_empty() {
                state
            } else {
                state.default_value(key_owned)
            }
        });

        let value_input = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder("Value");
            if value_owned.is_empty() {
                state
            } else {
                state.default_value(value_owned)
            }
        });

        let key_sub = cx.subscribe(&key_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.mark_dirty(cx);
                cx.notify();
            }
        });
        let val_sub = cx.subscribe(&value_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.mark_dirty(cx);
            }
        });
        self.kv_subscriptions.push((id, key_sub));
        self.kv_subscriptions.push((id, val_sub));

        KeyValueRow {
            id,
            key: key_input,
            value: value_input,
            enabled,
        }
    }

    fn push_param_row(
        &mut self,
        key: &str,
        value: &str,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = self.alloc_kv_row(key, value, enabled, window, cx);
        self.params.push(row);
    }

    fn push_header_row(
        &mut self,
        key: &str,
        value: &str,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = self.alloc_kv_row(key, value, enabled, window, cx);
        self.headers.push(row);
    }

    fn remove_kv_row(&mut self, is_param: bool, row_id: u64, cx: &mut Context<Self>) {
        let list = if is_param {
            &mut self.params
        } else {
            &mut self.headers
        };
        if list.len() <= 1 {
            return;
        }
        list.retain(|row| row.id != row_id);
        self.kv_subscriptions.retain(|(id, _)| *id != row_id);
        self.mark_dirty(cx);
        cx.notify();
    }

    fn toggle_kv_row(
        &mut self,
        is_param: bool,
        row_id: u64,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let list = if is_param {
            &mut self.params
        } else {
            &mut self.headers
        };
        if let Some(row) = list.iter_mut().find(|r| r.id == row_id) {
            row.enabled = enabled;
            self.mark_dirty(cx);
            cx.notify();
        }
    }

    fn collect_kv_saved(rows: &[KeyValueRow], cx: &App) -> Vec<SavedKeyValue> {
        rows.iter()
            .filter_map(|row| {
                let key = row.key.read(cx).value().to_string();
                let value = row.value.read(cx).value().to_string();
                if key.trim().is_empty() && value.trim().is_empty() {
                    None
                } else {
                    Some(SavedKeyValue {
                        key,
                        value,
                        enabled: row.enabled,
                    })
                }
            })
            .collect()
    }

    fn enabled_kv_pairs(rows: &[KeyValueRow], cx: &App) -> Vec<(String, String)> {
        rows.iter()
            .filter(|row| row.enabled)
            .map(|row| {
                (
                    row.key.read(cx).value().to_string(),
                    row.value.read(cx).value().to_string(),
                )
            })
            .filter(|(k, _)| !k.trim().is_empty())
            .collect()
    }

    fn current_saved_auth(&self, cx: &App) -> SavedAuth {
        match self.auth_kind {
            AuthKind::None => SavedAuth::None,
            AuthKind::Bearer => SavedAuth::Bearer {
                token: self.auth_bearer_input.read(cx).value().to_string(),
            },
            AuthKind::Basic => SavedAuth::Basic {
                username: self.auth_basic_user_input.read(cx).value().to_string(),
                password: self.auth_basic_pass_input.read(cx).value().to_string(),
            },
            AuthKind::ApiKey => SavedAuth::ApiKey {
                header_name: self.auth_apikey_header_input.read(cx).value().to_string(),
                value: self.auth_apikey_value_input.read(cx).value().to_string(),
            },
        }
    }

    fn apply_saved_auth(&mut self, auth: &SavedAuth, window: &mut Window, cx: &mut Context<Self>) {
        self.auth_kind = auth.kind();
        let (bearer, user, pass, apikey_header, apikey_val) = match auth {
            SavedAuth::None => ("", "", "", "X-API-Key", ""),
            SavedAuth::Bearer { token } => (token.as_str(), "", "", "X-API-Key", ""),
            SavedAuth::Basic { username, password } => {
                ("", username.as_str(), password.as_str(), "X-API-Key", "")
            }
            SavedAuth::ApiKey { header_name, value } => {
                let h = if header_name.trim().is_empty() {
                    "X-API-Key"
                } else {
                    header_name.as_str()
                };
                ("", "", "", h, value.as_str())
            }
        };

        self.auth_bearer_input
            .update(cx, |s, cx| s.set_value(bearer, window, cx));
        self.auth_basic_user_input
            .update(cx, |s, cx| s.set_value(user, window, cx));
        self.auth_basic_pass_input
            .update(cx, |s, cx| s.set_value(pass, window, cx));
        self.auth_apikey_header_input
            .update(cx, |s, cx| s.set_value(apikey_header, window, cx));
        self.auth_apikey_value_input
            .update(cx, |s, cx| s.set_value(apikey_val, window, cx));
    }

    fn resolve_request_inputs(&self, cx: &App) -> (String, Vec<(String, String)>, String) {
        let vars = self
            .current_folder
            .as_deref()
            .map(workspace::load_dotenv_file)
            .unwrap_or_default();

        let base_url =
            workspace::interpolate_env_vars(self.url_input.read(cx).value().as_ref(), &vars);
        let params: Vec<(String, String)> = Self::enabled_kv_pairs(&self.params, cx)
            .into_iter()
            .map(|(k, v)| {
                (
                    workspace::interpolate_env_vars(&k, &vars),
                    workspace::interpolate_env_vars(&v, &vars),
                )
            })
            .collect();
        let url = workspace::build_url_with_params(&base_url, &params);

        let mut headers: Vec<(String, String)> = Self::enabled_kv_pairs(&self.headers, cx)
            .into_iter()
            .map(|(k, v)| {
                (
                    workspace::interpolate_env_vars(&k, &vars),
                    workspace::interpolate_env_vars(&v, &vars),
                )
            })
            .collect();

        let interpolated_auth = match self.current_saved_auth(cx) {
            SavedAuth::None => SavedAuth::None,
            SavedAuth::Bearer { token } => SavedAuth::Bearer {
                token: workspace::interpolate_env_vars(&token, &vars),
            },
            SavedAuth::Basic { username, password } => SavedAuth::Basic {
                username: workspace::interpolate_env_vars(&username, &vars),
                password: workspace::interpolate_env_vars(&password, &vars),
            },
            SavedAuth::ApiKey { header_name, value } => SavedAuth::ApiKey {
                header_name: workspace::interpolate_env_vars(&header_name, &vars),
                value: workspace::interpolate_env_vars(&value, &vars),
            },
        };
        workspace::apply_auth_headers(&interpolated_auth, &mut headers);

        let body =
            workspace::interpolate_env_vars(self.body_input.read(cx).value().as_ref(), &vars);
        (url, headers, body)
    }

    pub(super) fn persist_config(&self, cx: &App) {
        let _ = cx;
        let config = AppConfig {
            last_opened_folder: self.current_folder.clone(),
            theme_mode: Some(self.theme_preference.as_config().to_string()),
            sidebar_visible: Some(self.sidebar_visible),
            split_layout: Some(self.split_layout.as_config().to_string()),
            timeout_secs: Some(self.request_options.timeout_secs),
            follow_redirects: Some(self.request_options.follow_redirects),
            allow_insecure_tls: Some(self.request_options.allow_insecure_tls),
        };
        config.save();
    }

    fn reload_folder(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.current_folder.clone() else {
            self.saved_requests.clear();
            cx.notify();
            return;
        };

        self.folder_revision += 1;
        let revision = self.folder_revision;
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let entries = bg
                .spawn(async move { workspace::scan_folder(&folder) })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.folder_revision != revision {
                    return;
                }
                app.saved_requests = entries;
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_git_status(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.current_folder.clone() else {
            self.has_git_repo = false;
            self.current_branch = None;
            self.git_panel.update(cx, |panel, cx| {
                panel.set_repo_state(false, None, Vec::new(), cx);
            });
            cx.notify();
            return;
        };

        self.git_revision += 1;
        let revision = self.git_revision;
        let bg = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let state: Option<(Option<String>, Vec<GitFileChange>)> = bg
                .spawn(async move {
                    let service = GitService::new(&folder).ok()?;
                    let branch = service.get_current_branch().ok();
                    let changes = service.get_status().unwrap_or_default();
                    Some((branch, changes))
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.git_revision != revision {
                    return;
                }
                match state {
                    Some((branch, changes)) => {
                        app.has_git_repo = true;
                        app.current_branch = branch.clone();
                        app.git_panel.update(cx, |panel, cx| {
                            panel.set_repo_state(true, branch, changes, cx);
                        });
                    }
                    None => {
                        app.has_git_repo = false;
                        app.current_branch = None;
                        app.git_panel.update(cx, |panel, cx| {
                            panel.set_repo_state(false, None, Vec::new(), cx);
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn handle_git_event(
        &mut self,
        event: &GitPanelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self.current_folder.clone() else {
            return;
        };
        if !self.has_git_repo {
            return;
        }

        let action = match event {
            GitPanelEvent::StageFile(p) => GitBgOp::StageFile(p.clone()),
            GitPanelEvent::UnstageFile(p) => GitBgOp::UnstageFile(p.clone()),
            GitPanelEvent::StageAll => GitBgOp::StageAll,
            GitPanelEvent::UnstageAll => GitBgOp::UnstageAll,
            GitPanelEvent::Refresh => GitBgOp::Refresh,
            GitPanelEvent::Commit(msg) => GitBgOp::Commit(msg.clone()),
        };

        self.git_revision += 1;
        let revision = self.git_revision;
        let is_commit = matches!(action, GitBgOp::Commit(_));
        let bg = cx.background_executor().clone();

        cx.spawn_in(window, async move |this, cx| {
            let outcome: anyhow::Result<Option<(Option<String>, Vec<GitFileChange>)>> = bg
                .spawn(async move {
                    let service = match GitService::new(&folder) {
                        Ok(s) => s,
                        Err(_) => return Ok(None),
                    };
                    match action {
                        GitBgOp::StageFile(path) => service.stage_file(&path)?,
                        GitBgOp::UnstageFile(path) => service.unstage_file(&path)?,
                        GitBgOp::StageAll => service.stage_all()?,
                        GitBgOp::UnstageAll => service.unstage_all()?,
                        GitBgOp::Refresh => {}
                        GitBgOp::Commit(message) => service.commit(&message)?,
                    }
                    let branch = service.get_current_branch().ok();
                    let changes = service.get_status().unwrap_or_default();
                    Ok(Some((branch, changes)))
                })
                .await;

            let _ = this.update_in(cx, |app, window, cx| {
                if app.git_revision != revision {
                    return;
                }
                match outcome {
                    Ok(Some((branch, changes))) => {
                        if is_commit {
                            app.git_panel.update(cx, |panel, cx| {
                                panel.clear_commit_message(window, cx);
                            });
                        }
                        app.has_git_repo = true;
                        app.current_branch = branch.clone();
                        app.git_panel.update(cx, |panel, cx| {
                            panel.set_repo_state(true, branch, changes, cx);
                        });
                    }
                    Ok(None) => {
                        app.has_git_repo = false;
                        app.current_branch = None;
                        app.git_panel.update(cx, |panel, cx| {
                            panel.set_repo_state(false, None, Vec::new(), cx);
                        });
                    }
                    Err(err) => {
                        if is_commit {
                            app.git_panel.update(cx, |panel, cx| {
                                panel.set_committing(false, cx);
                            });
                        }
                        window.push_notification(
                            Notification::error(format!("Git operation failed: {err}"))
                                .title("Git error"),
                            cx,
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_folder(&mut self, save_after_open: bool, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let folder = rfd::AsyncFileDialog::new()
                .set_title("Open Requests Folder")
                .pick_folder()
                .await;

            if let Some(path) = folder.map(|f| f.path().to_path_buf()) {
                let _ = this.update_in(cx, |app, window, cx| {
                    app.current_folder = Some(path);
                    app.selected_path = None;
                    app.renaming_path = None;
                    app.reload_folder(cx);
                    app.refresh_git_status(cx);
                    app.persist_config(cx);
                    if save_after_open {
                        app.save_request(window, cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn confirm_discard_or_run(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if !self.is_dirty {
            action(self, window, cx);
            return;
        }

        type DeferredAction =
            Box<dyn FnOnce(&mut ApiClientApp, &mut Window, &mut Context<ApiClientApp>)>;
        let app_entity = cx.entity();
        let pending: Rc<RefCell<Option<DeferredAction>>> =
            Rc::new(RefCell::new(Some(Box::new(action))));

        window.open_alert_dialog(cx, move |alert, _, _| {
            let app_entity = app_entity.clone();
            let pending = pending.clone();
            alert
                .confirm()
                .title("Discard unsaved changes?")
                .description("Your edits to the current request will be lost.")
                .ok_text("Discard")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    if let Some(run) = pending.borrow_mut().take() {
                        app_entity.update(cx, |this, cx| {
                            run(this, window, cx);
                        });
                    }
                    true
                })
        });
    }

    fn apply_request_draft(
        &mut self,
        req: &SavedRequest,
        selected_path: Option<PathBuf>,
        focus_url: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_request(cx);
        self.renaming_path = None;
        self.suppress_dirty = true;

        let method = HttpMethod::from_str_lossy(&req.method);
        self.method = method;
        self.method_select.update(cx, |select, cx| {
            select.set_selected_index(Some(IndexPath::new(method.index())), window, cx);
        });
        self.name_input.update(cx, |state, cx| {
            state.set_value(&req.name, window, cx);
        });
        self.url_input.update(cx, |state, cx| {
            state.set_value(&req.url, window, cx);
        });
        self.body_input.update(cx, |state, cx| {
            state.set_value(&req.body, window, cx);
        });
        self.response_viewer.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.set_highlighter("json", cx);
        });
        self.apply_saved_auth(&req.auth, window, cx);

        self.params.clear();
        self.headers.clear();
        self.kv_subscriptions.clear();

        for param in &req.params {
            self.push_param_row(&param.key, &param.value, param.enabled, window, cx);
        }
        self.push_param_row("", "", true, window, cx);

        for header in &req.headers {
            self.push_header_row(&header.key, &header.value, header.enabled, window, cx);
        }
        self.push_header_row("", "", true, window, cx);

        self.selected_path = selected_path;
        self.response_state = ResponseState::Idle;
        self.is_dirty = false;
        self.suppress_dirty = false;
        if focus_url {
            self.url_input.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn new_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_discard_or_run(window, cx, |this, window, cx| {
            let draft = SavedRequest {
                name: "New Request".to_string(),
                method: HttpMethod::Get.as_str().to_string(),
                url: String::new(),
                params: Vec::new(),
                headers: vec![SavedKeyValue {
                    key: "Content-Type".to_string(),
                    value: "application/json".to_string(),
                    enabled: true,
                }],
                auth: SavedAuth::None,
                body: String::new(),
            };
            this.apply_request_draft(&draft, None, true, window, cx);
        });
    }

    fn load_quick_start(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((name, method, url, body)) = QUICK_START_REQUESTS.get(index).copied() else {
            return;
        };
        self.confirm_discard_or_run(window, cx, move |this, window, cx| {
            let default_header = if body.is_empty() {
                SavedKeyValue {
                    key: "Accept".to_string(),
                    value: "application/json".to_string(),
                    enabled: true,
                }
            } else {
                SavedKeyValue {
                    key: "Content-Type".to_string(),
                    value: "application/json".to_string(),
                    enabled: true,
                }
            };
            let draft = SavedRequest {
                name: name.to_string(),
                method: method.as_str().to_string(),
                url: url.to_string(),
                params: Vec::new(),
                headers: vec![default_header],
                auth: SavedAuth::None,
                body: body.to_string(),
            };
            this.apply_request_draft(&draft, None, false, window, cx);
        });
    }

    fn load_request(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_discard_or_run(window, cx, move |this, window, cx| {
            let mut req = match workspace::load_saved_request(&path) {
                Ok(req) => req,
                Err(err) => {
                    window.push_notification(
                        Notification::error(format!("Couldn't load request: {err}"))
                            .title("Load failed"),
                        cx,
                    );
                    return;
                }
            };

            if req.name.trim().is_empty() {
                req.name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Untitled")
                    .to_string();
            }
            this.apply_request_draft(&req, Some(path), false, window, cx);
        });
    }

    fn save_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.current_folder.clone() else {
            window.push_notification(
                Notification::info("Choose a folder to store your request files.")
                    .title("No folder open"),
                cx,
            );
            self.open_folder(true, window, cx);
            return;
        };

        let raw_name = self.name_input.read(cx).value().to_string();
        let name = if raw_name.trim().is_empty() {
            let fallback = format!("New Request {}", self.saved_requests.len() + 1);
            self.suppress_dirty = true;
            self.name_input.update(cx, |state, cx| {
                state.set_value(&fallback, window, cx);
            });
            self.suppress_dirty = false;
            fallback
        } else {
            raw_name.trim().to_string()
        };

        let saved = SavedRequest {
            name,
            method: self.method.as_str().to_string(),
            url: self.url_input.read(cx).value().to_string(),
            params: Self::collect_kv_saved(&self.params, cx),
            headers: Self::collect_kv_saved(&self.headers, cx),
            auth: self.current_saved_auth(cx),
            body: self.body_input.read(cx).value().to_string(),
        };

        match workspace::save_request_file(&folder, self.selected_path.as_deref(), &saved) {
            Ok(path) => {
                self.selected_path = Some(path);
                self.is_dirty = false;
                if self.has_git_repo && saved.auth.has_literal_secret() {
                    window.push_notification(
                        Notification::warning(
                            "Literal auth credentials were saved inside a Git workspace. Use {{VAR}} placeholders with an untracked .env file before committing.",
                        )
                        .title("Credentials saved in workspace"),
                        cx,
                    );
                }
                self.reload_folder(cx);
                self.refresh_git_status(cx);
            }
            Err(err) => {
                window.push_notification(
                    Notification::error(format!("Couldn't save request: {err}"))
                        .title("Save failed"),
                    cx,
                );
            }
        }
    }

    fn duplicate_current_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.current_folder.clone() else {
            self.save_request(window, cx);
            return;
        };

        let current_name = self.name_input.read(cx).value().to_string();
        let copy_name = if current_name.trim().is_empty() {
            "Request Copy".to_string()
        } else {
            format!("{} Copy", current_name.trim())
        };

        self.suppress_dirty = true;
        self.name_input.update(cx, |state, cx| {
            state.set_value(&copy_name, window, cx);
        });
        self.suppress_dirty = false;

        let saved = SavedRequest {
            name: copy_name,
            method: self.method.as_str().to_string(),
            url: self.url_input.read(cx).value().to_string(),
            params: Self::collect_kv_saved(&self.params, cx),
            headers: Self::collect_kv_saved(&self.headers, cx),
            auth: self.current_saved_auth(cx),
            body: self.body_input.read(cx).value().to_string(),
        };

        match workspace::save_request_file(&folder, None, &saved) {
            Ok(path) => {
                self.selected_path = Some(path);
                self.is_dirty = false;
                self.reload_folder(cx);
                self.refresh_git_status(cx);
            }
            Err(err) => {
                window.push_notification(
                    Notification::error(format!("Couldn't duplicate request: {err}"))
                        .title("Duplicate failed"),
                    cx,
                );
            }
        }
    }

    fn confirm_delete_request(
        &mut self,
        entry: &FileEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let app_entity = cx.entity();
        let path = entry.path.clone();
        let name = entry.name.clone();

        window.open_alert_dialog(cx, move |alert, _, _| {
            let app_entity = app_entity.clone();
            let path = path.clone();
            alert
                .confirm()
                .title(format!("Delete \"{name}\"?"))
                .description("This permanently removes the request file from disk.")
                .ok_text("Delete")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    app_entity.update(cx, |this, cx| {
                        this.delete_request_by_path(&path, window, cx);
                    });
                    true
                })
        });
    }

    fn delete_request_by_path(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(err) = workspace::delete_request_file(path) {
            window.push_notification(
                Notification::error(format!("Couldn't delete request: {err}"))
                    .title("Delete failed"),
                cx,
            );
            return;
        }

        if self.selected_path.as_deref() == Some(path) {
            self.selected_path = None;
        }
        if self.renaming_path.as_deref() == Some(path) {
            self.renaming_path = None;
        }

        self.reload_folder(cx);
        self.refresh_git_status(cx);
    }

    fn start_renaming(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) {
        self.renaming_path = Some(entry.path.clone());
        let current_name = entry.name.clone();
        self.rename_input.update(cx, |state, cx| {
            state.set_value(&current_name, window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    fn cancel_renaming(&mut self, cx: &mut Context<Self>) {
        self.renaming_path = None;
        cx.notify();
    }

    fn confirm_renaming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old_path) = self.renaming_path.clone() else {
            return;
        };
        let new_name = self.rename_input.read(cx).value().to_string();

        match workspace::rename_request_file(&old_path, &new_name) {
            Ok(new_path) => {
                if self.selected_path.as_deref() == Some(old_path.as_path()) {
                    self.selected_path = Some(new_path);
                    self.suppress_dirty = true;
                    self.name_input.update(cx, |state, cx| {
                        state.set_value(new_name.trim(), window, cx);
                    });
                    self.suppress_dirty = false;
                }
                self.renaming_path = None;
                self.reload_folder(cx);
                self.refresh_git_status(cx);
            }
            Err(err) => {
                window.push_notification(
                    Notification::error(format!("Couldn't rename request: {err}"))
                        .title("Rename failed"),
                    cx,
                );
            }
        }
    }

    /// Populate response state and viewer widgets from a completed `HttpResponse`.
    pub fn apply_http_response(
        &mut self,
        resp: request::HttpResponse,
        elapsed_ms: u128,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let content_type = resp
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .map(|(_, v)| v.clone());

        let is_large = resp.truncated || resp.raw_bytes.len() > MAX_RESPONSE_DISPLAY_BYTES;

        let (raw_body, formatted_body, is_json) = if is_large {
            (None, None, false)
        } else {
            let text = String::from_utf8_lossy(&resp.raw_bytes).into_owned();
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                let pretty = serde_json::to_string_pretty(&json).ok();
                let ok = pretty.is_some();
                (Some(text), pretty, ok)
            } else {
                (Some(text), None, false)
            }
        };

        let response_data = ResponseData {
            status_code: resp.status_code,
            status_reason: resp.status_reason,
            elapsed_ms,
            size_bytes: resp.size_bytes,
            headers: resp.headers,
            content_type,
            raw_bytes: resp.raw_bytes,
            raw_body,
            formatted_body,
            is_json,
            is_large,
            truncated: resp.truncated,
        };
        let lang = response_data.editor_language();

        if !is_large {
            let displayed = response_data.display_body(self.response_pretty).to_string();
            self.response_viewer.update(cx, |state, cx| {
                state.set_value(&displayed, window, cx);
                state.set_highlighter(lang, cx);
            });
        }

        self.response_state = ResponseState::Loaded(response_data);
        cx.notify();
    }

    fn send_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (url, headers, body) = self.resolve_request_inputs(cx);
        if url.is_empty() {
            window.push_notification(
                Notification::warning("Enter a request URL before sending.").title("Missing URL"),
                cx,
            );
            self.url_input.read(cx).focus_handle(cx).focus(window, cx);
            return;
        }

        let method = self.method;
        let options = self.request_options;

        self.request_revision += 1;
        let revision = self.request_revision;
        self.response_state = ResponseState::Loading;
        self.response_viewer.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        cx.notify();

        let task = cx.spawn_in(window, async move |this, cx| {
            let start = std::time::Instant::now();
            let result = request::execute_request(url, method, body, headers, options).await;
            let elapsed_ms = start.elapsed().as_millis();

            let _ = this.update_in(cx, |app, window, cx| {
                if app.request_revision != revision {
                    return;
                }
                app.active_request_task = None;

                match result {
                    Ok(resp) => {
                        app.apply_http_response(resp, elapsed_ms, window, cx);
                    }
                    Err(message) => {
                        app.response_state = ResponseState::Failed {
                            message,
                            elapsed_ms,
                        };
                        cx.notify();
                    }
                }
            });
        });

        self.active_request_task = Some(task);
    }

    fn cancel_request(&mut self, cx: &mut Context<Self>) {
        if self.active_request_task.take().is_some() {
            self.request_revision += 1;
            self.response_state = ResponseState::Idle;
            cx.notify();
        }
    }

    fn format_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.body_input.read(cx).value().to_string();
        if raw.trim().is_empty() {
            return;
        }
        match serde_json::from_str::<serde_json::Value>(&raw) {
            Ok(json) => {
                if let Ok(pretty) = serde_json::to_string_pretty(&json) {
                    self.body_input.update(cx, |state, cx| {
                        state.set_value(&pretty, window, cx);
                    });
                }
            }
            Err(err) => {
                window.push_notification(
                    Notification::warning(format!("Body is not valid JSON: {err}"))
                        .title("Format JSON"),
                    cx,
                );
            }
        }
    }

    fn copy_as_curl(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (url, headers, body) = self.resolve_request_inputs(cx);
        let command = workspace::build_curl_command(self.method, &url, &headers, &body);
        cx.write_to_clipboard(ClipboardItem::new_string(command));
        window.push_notification(
            Notification::success("cURL command copied to clipboard"),
            cx,
        );
    }

    fn toggle_pretty_response(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.response_pretty = !self.response_pretty;
        if let ResponseState::Loaded(data) = &self.response_state
            && !data.is_large
        {
            let text = data.display_body(self.response_pretty).to_string();
            self.response_viewer.update(cx, |state, cx| {
                state.set_value(&text, window, cx);
            });
        }
        cx.notify();
    }

    fn save_response_to_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ResponseState::Loaded(data) = &self.response_state else {
            return;
        };
        let bytes = data.save_bytes(self.response_pretty);
        let default_name = match data.detected_format() {
            "JSON" => "response.json",
            "HTML" => "response.html",
            "XML" => "response.xml",
            _ => "response.bin",
        };
        let bg = cx.background_executor().clone();

        cx.spawn_in(window, async move |_, cx| {
            let file = rfd::AsyncFileDialog::new()
                .set_title("Save Response")
                .set_file_name(default_name)
                .save_file()
                .await;

            if let Some(file) = file {
                let path = file.path().to_path_buf();
                let write_res = bg.spawn(async move { std::fs::write(&path, &bytes) }).await;
                if let Err(err) = write_res {
                    let _ = cx.update(|window, cx| {
                        window.push_notification(
                            Notification::error(format!("Couldn't save response: {err}"))
                                .title("Save failed"),
                            cx,
                        );
                    });
                }
            }
        })
        .detach();
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_visible = !self.sidebar_visible;
        self.persist_config(cx);
        cx.notify();
    }

    fn toggle_split_layout(&mut self, cx: &mut Context<Self>) {
        self.split_layout = match self.split_layout {
            SplitLayout::Horizontal => SplitLayout::Vertical,
            SplitLayout::Vertical => SplitLayout::Horizontal,
        };
        self.persist_config(cx);
        cx.notify();
    }

    pub(super) fn set_theme_preference(
        &mut self,
        pref: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.theme_preference = pref;
        crate::theme::apply_theme_preference(pref, Some(window), cx);
        self.persist_config(cx);
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.theme_preference.next();
        self.set_theme_preference(next, window, cx);
    }

    fn render_title_bar(&self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_pref = self.theme_preference;
        let theme_tooltip = match theme_pref {
            ThemePreference::Light => "Theme: Light",
            ThemePreference::Dark => "Theme: Dark",
            ThemePreference::System => {
                if cx.theme().mode.is_dark() {
                    "Theme: System (Dark)"
                } else {
                    "Theme: System (Light)"
                }
            }
        };
        let app_entity = cx.entity();

        TitleBar::new()
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    // Keep the first button clear of Linux left-aligned window controls.
                    .when(cfg!(target_os = "linux"), |this| this.pl_1())
                    // Stop left-press propagation so HTCAPTION drag hit-testing on Windows
                    // does not capture clicks on the sidebar toggle button.
                    .child(
                        div()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(
                                Button::new("sidebar-toggle")
                                    .ghost()
                                    .small()
                                    .icon(if self.sidebar_visible {
                                        IconName::PanelLeftClose
                                    } else {
                                        IconName::PanelLeftOpen
                                    })
                                    .tooltip("Toggle sidebar")
                                    .accessibility_label("Toggle sidebar")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.toggle_sidebar(cx);
                                    })),
                            ),
                    )
                    .child(
                        gpui_kit::component::Icon::new(IconName::Globe)
                            .small()
                            .text_color(cx.theme().primary),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child("API Client"),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .pr_2()
                    // Stop left-press propagation so Windows HTCAPTION does not hijack
                    // clicks or double-clicks on right-side title bar actions.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        Button::new("settings-btn")
                            .ghost()
                            .small()
                            .icon(IconName::Settings)
                            .tooltip("HTTP Settings")
                            .accessibility_label("HTTP Settings")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_settings_dialog(window, cx);
                            })),
                    )
                    .child(
                        Button::new("split-toggle")
                            .ghost()
                            .small()
                            .icon(match self.split_layout {
                                SplitLayout::Horizontal => IconName::PanelBottom,
                                SplitLayout::Vertical => IconName::PanelRight,
                            })
                            .tooltip(match self.split_layout {
                                SplitLayout::Horizontal => "Switch to stacked split",
                                SplitLayout::Vertical => "Switch to side-by-side split",
                            })
                            .accessibility_label("Toggle split orientation")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_split_layout(cx);
                            })),
                    )
                    .child(
                        Button::new("theme-toggle")
                            .ghost()
                            .small()
                            .icon(match theme_pref {
                                ThemePreference::Light => IconName::Sun,
                                ThemePreference::Dark => IconName::Moon,
                                ThemePreference::System => IconName::Palette,
                            })
                            .tooltip(theme_tooltip)
                            .accessibility_label("Appearance theme")
                            .dropdown_menu(move |menu, _, _| {
                                let app_light = app_entity.clone();
                                let app_dark = app_entity.clone();
                                let app_system = app_entity.clone();
                                menu.item(
                                    PopupMenuItem::new("Light")
                                        .icon(IconName::Sun)
                                        .checked(theme_pref == ThemePreference::Light)
                                        .on_click(move |_, window, cx| {
                                            app_light.update(cx, |this, cx| {
                                                this.set_theme_preference(
                                                    ThemePreference::Light,
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }),
                                )
                                .item(
                                    PopupMenuItem::new("Dark")
                                        .icon(IconName::Moon)
                                        .checked(theme_pref == ThemePreference::Dark)
                                        .on_click(move |_, window, cx| {
                                            app_dark.update(cx, |this, cx| {
                                                this.set_theme_preference(
                                                    ThemePreference::Dark,
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }),
                                )
                                .item(
                                    PopupMenuItem::new("System")
                                        .icon(IconName::Palette)
                                        .checked(theme_pref == ThemePreference::System)
                                        .on_click(move |_, window, cx| {
                                            app_system.update(cx, |this, cx| {
                                                this.set_theme_preference(
                                                    ThemePreference::System,
                                                    window,
                                                    cx,
                                                );
                                            });
                                        }),
                                )
                            }),
                    ),
            )
    }

    fn render_status_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let branch_label = self
            .current_branch
            .clone()
            .unwrap_or_else(|| "No repository".to_string());

        let activity_label = match &self.response_state {
            ResponseState::Idle => "Ready".to_string(),
            ResponseState::Loading => "Sending request…".to_string(),
            ResponseState::Loaded(data) => {
                format!(
                    "{} {} · {} ms · {}",
                    data.status_code,
                    data.status_reason,
                    data.elapsed_ms,
                    workspace::format_size(data.size_bytes)
                )
            }
            ResponseState::Failed { elapsed_ms, .. } => {
                format!("Request failed ({elapsed_ms} ms)")
            }
        };

        let split_label = match self.split_layout {
            SplitLayout::Horizontal => "Side-by-side",
            SplitLayout::Vertical => "Stacked",
        };
        let radii = gpui_kit::component::window_corner_radii(window, cx);

        StatusBar::new()
            .rounded_bl(radii.bottom_left)
            .rounded_br(radii.bottom_right)
            .left(
                Button::new("status-git-btn")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Github)
                    .label(branch_label)
                    .tooltip("Open Git changes panel")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sidebar_visible = true;
                        this.sidebar_tab = SidebarTab::Git;
                        this.refresh_git_status(cx);
                        cx.notify();
                    })),
            )
            .left(Separator::vertical())
            .left(activity_label)
            .right(split_label)
            .right(Separator::vertical())
            .right(concat!("API Client v", env!("CARGO_PKG_VERSION")))
    }
}

enum GitBgOp {
    StageFile(PathBuf),
    UnstageFile(PathBuf),
    StageAll,
    UnstageAll,
    Refresh,
    Commit(String),
}

impl Render for ApiClientApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let request_pane = v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(self.render_request_bar(window, cx))
            .child(self.render_request_tabs(window, cx))
            .child(self.render_request_panel(window, cx));

        let response_pane = self.render_response_panel(window, cx);

        let content_split = match self.split_layout {
            SplitLayout::Horizontal => h_resizable("content-split-h")
                .child(
                    resizable_panel()
                        .size(px(480.))
                        .size_range(px(340.)..Pixels::MAX)
                        .child(request_pane),
                )
                .child(
                    resizable_panel()
                        .size_range(px(300.)..Pixels::MAX)
                        .child(response_pane),
                )
                .into_any_element(),
            SplitLayout::Vertical => v_resizable("content-split-v")
                .child(
                    resizable_panel()
                        .size(px(360.))
                        .size_range(px(220.)..Pixels::MAX)
                        .child(request_pane),
                )
                .child(
                    resizable_panel()
                        .size_range(px(180.)..Pixels::MAX)
                        .child(response_pane),
                )
                .into_any_element(),
        };

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .key_context("ApiClient")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &SendRequest, window, cx| {
                this.send_request(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelRequest, _, cx| {
                if this.renaming_path.is_some() {
                    this.cancel_renaming(cx);
                } else {
                    this.cancel_request(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SaveRequest, window, cx| {
                this.save_request(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewRequest, window, cx| {
                this.new_request(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| {
                this.open_folder(false, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.toggle_sidebar(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleSplitLayout, _, cx| {
                this.toggle_split_layout(cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleTheme, window, cx| {
                this.toggle_theme(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FormatBody, window, cx| {
                this.format_body(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CopyAsCurl, window, cx| {
                this.copy_as_curl(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| {
                this.confirm_discard_or_run(window, cx, |_, window, _| {
                    window.remove_window();
                });
            }))
            .child(self.render_title_bar(window, cx))
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("main-split")
                        .child(
                            resizable_panel()
                                .size(px(260.))
                                .size_range(px(200.)..px(420.))
                                .fixed()
                                .visible(self.sidebar_visible)
                                .child(self.render_sidebar(window, cx)),
                        )
                        .child(
                            resizable_panel()
                                .size_range(px(460.)..Pixels::MAX)
                                .child(content_split),
                        ),
                ),
            )
            .child(self.render_status_bar(window, cx))
    }
}
