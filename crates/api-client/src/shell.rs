use crate::actions::{
    ACTION_CONTEXT, CancelRequest, CloseTab, CloseWindow, CopyAsCurl, FocusUrl, FormatBody,
    ImportCurl, NewTab, OpenCommandPalette, OpenFolder, OpenSettings, ResetZoom, SaveRequest,
    SendRequest, SwitchTab1, SwitchTab2, SwitchTab3, SwitchTab4, SwitchTab5, SwitchTab6,
    SwitchTab7, SwitchTab8, SwitchTab9, ToggleSidebar, ToggleSplitLayout, ToggleTheme, ZoomIn,
    ZoomOut, session_shortcut_hints,
};
use crate::services::AppServices;
use api_command::import_curl::open_import_curl_dialog;
use api_command::palette::{
    PaletteCommand, PaletteEnvItem, PaletteRequestItem, PaletteSelection, open_command_palette,
};
use api_command::settings::{SettingsModel, open_settings_sheet};
use api_core::env::{EnvProfile, discover_env_profiles};
use api_core::git::{GitFileChange, GitService};
use api_core::http::RequestOptions;
use api_core::storage::{self, AppConfig};
use api_core::types::{SavedRequest, SidebarTab, SplitLayout, ThemePreference};
use api_git::diff_view::open_git_diff_sheet;
use api_git::panel::{GitPanel, GitPanelEvent};
use api_request::session::{RequestSession, RequestSessionEvent, SessionId};
use api_theme::{
    DEFAULT_ZOOM_FONT_PX, apply_theme_preference, apply_zoom, method_color, resolve_theme_mode,
};
use api_workspace::sidebar::{CollectionEvent, CollectionSidebar, QUICK_START_REQUESTS};
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{
    IconName, Selectable as _, Sizable as _, TitleBar, WindowExt as _, h_flex, v_flex,
    window_corner_radii,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, BorrowAppContext as _, Context, ElementId, Entity, FocusHandle,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, SharedString,
    Styled as _, Subscription, Window, div, rems,
};
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

/// Root workspace shell coordinating request tabs, collections, environments, Git, and settings.
pub struct WorkspaceShell {
    focus_handle: FocusHandle,
    tabs: Vec<Entity<RequestSession>>,
    tab_subs: HashMap<SessionId, Subscription>,
    active_tab_id: SessionId,
    next_session_id: u64,

    current_folder: Option<PathBuf>,
    sidebar: Entity<CollectionSidebar>,
    git_panel: Entity<GitPanel>,
    sidebar_tab: SidebarTab,
    sidebar_visible: bool,
    sidebar_width_rem: f32,

    split_layout: SplitLayout,
    theme_preference: ThemePreference,
    font_size_px: f32,
    soft_wrap: bool,

    env_profiles: Vec<EnvProfile>,
    active_env: Option<String>,
    git_branch: Option<String>,
    git_refresh_rev: u64,
    env_refresh_rev: u64,

    _subscriptions: Vec<Subscription>,
}

enum GitBgOutcome {
    State {
        has_repo: bool,
        branch: Option<String>,
        branches: Vec<String>,
        changes: Vec<GitFileChange>,
    },
    Committed {
        message: String,
    },
    Failed(String),
}

impl WorkspaceShell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let initial_cfg = cx
            .try_global::<AppServices>()
            .map(|s| s.config.clone())
            .unwrap_or_default();
        let initial_history = cx
            .try_global::<AppServices>()
            .map(|s| s.history.clone())
            .unwrap_or_default();

        let split_layout = SplitLayout::from_config(initial_cfg.split_layout.as_deref());
        let theme_preference = ThemePreference::from_config(initial_cfg.theme_mode.as_deref());
        let font_size_px = apply_zoom(initial_cfg.font_size_px.unwrap_or(DEFAULT_ZOOM_FONT_PX), cx);
        let soft_wrap = initial_cfg.soft_wrap.unwrap_or(true);
        let sidebar_visible = initial_cfg.sidebar_visible.unwrap_or(true);
        let sidebar_width_rem = initial_cfg
            .sidebar_width_rem
            .unwrap_or(16.5)
            .clamp(12.0, 28.0);
        let current_folder = initial_cfg
            .last_opened_folder
            .clone()
            .filter(|p| p.exists());
        let active_env = initial_cfg.active_env.clone();

        let sidebar = cx
            .new(|cx| CollectionSidebar::new(current_folder.clone(), initial_history, window, cx));
        let git_panel = cx.new(|cx| GitPanel::new(window, cx));

        let sidebar_sub = cx.subscribe_in(
            &sidebar,
            window,
            |this, _, event: &CollectionEvent, window, cx| {
                this.handle_collection_event(event, window, cx);
            },
        );
        let git_sub = cx.subscribe_in(
            &git_panel,
            window,
            |this, _, event: &GitPanelEvent, window, cx| {
                this.handle_git_event(event.clone(), window, cx);
            },
        );

        let initial_tab = cx.new(|cx| {
            RequestSession::new_blank(
                SessionId(1),
                split_layout,
                soft_wrap,
                ACTION_CONTEXT,
                session_shortcut_hints(),
                window,
                cx,
            )
        });

        let mut shell = Self {
            focus_handle: cx.focus_handle(),
            tabs: Vec::new(),
            tab_subs: HashMap::new(),
            active_tab_id: SessionId(1),
            next_session_id: 2,
            current_folder: current_folder.clone(),
            sidebar,
            git_panel,
            sidebar_tab: SidebarTab::Files,
            sidebar_visible,
            sidebar_width_rem,
            split_layout,
            theme_preference,
            font_size_px,
            soft_wrap,
            env_profiles: Vec::new(),
            active_env,
            git_branch: None,
            git_refresh_rev: 0,
            env_refresh_rev: 0,
            _subscriptions: vec![sidebar_sub, git_sub],
        };

        shell.register_tab(initial_tab, window, cx);

        // Restore previously open file tabs, or refresh folder state if configured.
        let open_tabs = initial_cfg.open_tabs.clone();
        for path in open_tabs {
            if path.exists()
                && let Ok(saved) = storage::load_saved_request(&path)
            {
                let should_replace_blank = shell.tabs.len() == 1
                    && shell.tabs.first().is_some_and(|t| {
                        t.read(cx).selected_path().is_none() && !t.read(cx).is_dirty()
                    });
                if should_replace_blank {
                    if let Some(first) = shell.tabs.first().cloned() {
                        first.update(cx, |session, cx| {
                            session.apply_saved_request(
                                &saved,
                                Some(path.clone()),
                                false,
                                window,
                                cx,
                            );
                        });
                    }
                } else {
                    shell.open_saved_request_tab(saved, Some(path), window, cx);
                }
            }
        }

        if current_folder.is_some() {
            shell.refresh_envs(cx);
            shell.refresh_git_status(cx);
        }

        shell
    }

    pub fn tab_count(&self) -> usize {
        self.tabs.len()
    }

    pub fn active_tab_id(&self) -> SessionId {
        self.active_tab_id
    }

    pub fn active_session_for_app<'a>(&'a self, cx: &App) -> Option<&'a Entity<RequestSession>> {
        self.tabs
            .iter()
            .find(|t| t.read(cx).session_id() == self.active_tab_id)
    }

    pub fn sidebar_visible(&self) -> bool {
        self.sidebar_visible
    }

    pub fn split_layout(&self) -> SplitLayout {
        self.split_layout
    }

    pub fn font_size_px(&self) -> f32 {
        self.font_size_px
    }

    pub fn active_env(&self) -> Option<&str> {
        self.active_env.as_deref()
    }

    pub fn env_profiles(&self) -> &[EnvProfile] {
        &self.env_profiles
    }

    pub fn git_panel(&self) -> &Entity<GitPanel> {
        &self.git_panel
    }

    fn next_session_id(&mut self) -> SessionId {
        let id = SessionId(self.next_session_id);
        self.next_session_id += 1;
        id
    }

    fn register_tab(
        &mut self,
        session: Entity<RequestSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = session.read(cx).session_id();
        let sub = cx.subscribe_in(
            &session,
            window,
            |this, _, event: &RequestSessionEvent, window, cx| {
                this.handle_session_event(event, window, cx);
            },
        );
        self.tab_subs.insert(id, sub);
        self.tabs.push(session);
        self.active_tab_id = id;
    }

    pub fn open_new_tab(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<RequestSession> {
        let id = self.next_session_id();
        let session = cx.new(|cx| {
            RequestSession::new_blank(
                id,
                self.split_layout,
                self.soft_wrap,
                ACTION_CONTEXT,
                session_shortcut_hints(),
                window,
                cx,
            )
        });
        self.register_tab(session.clone(), window, cx);
        self.persist_open_tabs(cx);
        cx.notify();
        session
    }

    pub fn open_saved_request_tab(
        &mut self,
        req: SavedRequest,
        path: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<RequestSession> {
        if let Some(target_path) = &path
            && let Some(existing) = self
                .tabs
                .iter()
                .find(|tab| tab.read(cx).selected_path() == Some(target_path.as_path()))
                .cloned()
        {
            self.active_tab_id = existing.read(cx).session_id();
            self.sidebar.update(cx, |s, cx| {
                s.set_selected_path(Some(target_path.clone()), cx);
            });
            cx.notify();
            return existing;
        }

        let id = self.next_session_id();
        let session = cx.new(|cx| {
            RequestSession::from_saved_request(
                id,
                &req,
                path.clone(),
                self.split_layout,
                self.soft_wrap,
                ACTION_CONTEXT,
                session_shortcut_hints(),
                window,
                cx,
            )
        });
        self.register_tab(session.clone(), window, cx);
        if let Some(p) = path {
            self.sidebar.update(cx, |s, cx| {
                s.set_selected_path(Some(p), cx);
            });
        }
        self.persist_open_tabs(cx);
        cx.notify();
        session
    }

    pub fn switch_to_tab_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get(index) {
            self.active_tab_id = tab.read(cx).session_id();
            let path = tab.read(cx).selected_path().map(PathBuf::from);
            self.sidebar.update(cx, |s, cx| {
                s.set_selected_path(path, cx);
            });
            cx.notify();
        }
    }

    pub fn close_tab_by_id(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self
            .tabs
            .iter()
            .find(|t| t.read(cx).session_id() == id)
            .cloned()
        else {
            return;
        };
        let is_dirty = tab.read(cx).is_dirty();
        let title = tab.read(cx).title(cx).to_string();

        if !is_dirty {
            self.force_close_tab(id, window, cx);
            return;
        }

        let shell_entity = cx.entity();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let shell = shell_entity.clone();
            alert
                .confirm()
                .title(format!("Discard unsaved changes in \"{title}\"?"))
                .description("Closing this tab removes unsaved request edits.")
                .ok_text("Close tab")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    shell.update(cx, |this, cx| {
                        this.force_close_tab(id, window, cx);
                    });
                    true
                })
        });
    }

    fn force_close_tab(&mut self, id: SessionId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pos) = self.tabs.iter().position(|t| t.read(cx).session_id() == id) else {
            return;
        };
        self.tabs.remove(pos);
        self.tab_subs.remove(&id);

        if self.tabs.is_empty() {
            let blank = self.open_new_tab(window, cx);
            self.active_tab_id = blank.read(cx).session_id();
        } else if self.active_tab_id == id {
            let next_pos = pos.min(self.tabs.len() - 1);
            self.active_tab_id = self.tabs[next_pos].read(cx).session_id();
        }

        let selected = self
            .active_session_for_app(cx)
            .and_then(|s| s.read(cx).selected_path().map(PathBuf::from));
        self.sidebar.update(cx, |s, cx| {
            s.set_selected_path(selected, cx);
        });
        self.persist_open_tabs(cx);
        cx.notify();
    }

    pub fn set_folder(
        &mut self,
        folder: Option<PathBuf>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.current_folder = folder.clone();
        self.sidebar.update(cx, |s, cx| {
            s.set_folder(folder.clone(), cx);
        });
        self.persist_config_patch(cx, move |cfg| {
            cfg.last_opened_folder = folder;
        });
        self.refresh_envs(cx);
        self.refresh_git_status(cx);
        cx.notify();
    }

    pub fn refresh_envs(&mut self, cx: &mut Context<Self>) {
        self.env_refresh_rev = self.env_refresh_rev.wrapping_add(1);
        let rev = self.env_refresh_rev;
        let Some(folder) = self.current_folder.clone() else {
            self.env_profiles.clear();
            self.active_env = None;
            cx.notify();
            return;
        };

        cx.spawn(async move |this, cx| {
            let profiles = cx
                .background_executor()
                .spawn(async move { discover_env_profiles(&folder) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.env_refresh_rev != rev {
                    return;
                }
                if let Some(current) = &this.active_env
                    && !profiles.iter().any(|p| &p.name == current)
                {
                    this.active_env = None;
                }
                this.env_profiles = profiles;
                cx.notify();
            });
        })
        .detach();
    }

    pub fn refresh_envs_sync(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = &self.current_folder {
            self.env_profiles = discover_env_profiles(folder);
        } else {
            self.env_profiles.clear();
        }
        cx.notify();
    }

    pub fn set_active_env(&mut self, env_name: Option<String>, cx: &mut Context<Self>) {
        self.active_env = env_name.clone();
        self.persist_config_patch(cx, |cfg| {
            cfg.active_env = env_name;
        });
        cx.notify();
    }

    pub fn active_env_vars(&self) -> BTreeMap<String, String> {
        self.active_env
            .as_deref()
            .and_then(|name| self.env_profiles.iter().find(|p| p.name == name))
            .map(|p| p.vars.clone())
            .unwrap_or_default()
    }

    fn refresh_git_status(&mut self, cx: &mut Context<Self>) {
        self.git_refresh_rev = self.git_refresh_rev.wrapping_add(1);
        let rev = self.git_refresh_rev;
        let Some(folder) = self.current_folder.clone() else {
            self.git_branch = None;
            self.git_panel.update(cx, |p, cx| {
                p.set_repo_state(false, None, Vec::new(), Vec::new(), cx);
            });
            cx.notify();
            return;
        };

        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let Ok(svc) = GitService::new(&folder) else {
                        return GitBgOutcome::State {
                            has_repo: false,
                            branch: None,
                            branches: Vec::new(),
                            changes: Vec::new(),
                        };
                    };
                    let branch = svc.get_current_branch().ok();
                    let branches = svc.list_branches().unwrap_or_default();
                    let changes = svc.get_status().unwrap_or_default();
                    GitBgOutcome::State {
                        has_repo: true,
                        branch,
                        branches,
                        changes,
                    }
                })
                .await;

            let _ = this.update(cx, |this, cx| {
                if this.git_refresh_rev != rev {
                    return;
                }
                if let GitBgOutcome::State {
                    has_repo,
                    branch,
                    branches,
                    changes,
                } = outcome
                {
                    this.git_branch = branch.clone();
                    this.git_panel.update(cx, |p, cx| {
                        p.set_repo_state(has_repo, branch, branches, changes, cx);
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn current_request_options(&self, cx: &App) -> RequestOptions {
        let cfg = cx.try_global::<AppServices>().map(|s| &s.config);
        RequestOptions::new(
            cfg.and_then(|c| c.timeout_secs).unwrap_or(30),
            cfg.and_then(|c| c.follow_redirects).unwrap_or(true),
            cfg.and_then(|c| c.allow_insecure_tls).unwrap_or(false),
            cfg.and_then(|c| c.use_cookies).unwrap_or(true),
            cfg.and_then(|c| c.proxy_url.clone())
                .filter(|u| !u.is_empty()),
        )
    }

    fn persist_config_patch(&self, cx: &mut Context<Self>, mutate: impl FnOnce(&mut AppConfig)) {
        if cx.try_global::<AppServices>().is_some() {
            cx.update_global::<AppServices, _>(|services, cx| {
                services.update_config(cx, mutate);
            });
        }
    }

    fn persist_open_tabs(&self, cx: &mut Context<Self>) {
        let paths: Vec<PathBuf> = self
            .tabs
            .iter()
            .filter_map(|t| t.read(cx).selected_path().map(PathBuf::from))
            .collect();
        self.persist_config_patch(cx, |cfg| {
            cfg.open_tabs = paths;
        });
    }

    pub fn set_zoom(&mut self, target_px: f32, cx: &mut Context<Self>) {
        let applied = apply_zoom(target_px, cx);
        self.font_size_px = applied;
        self.persist_config_patch(cx, |cfg| {
            cfg.font_size_px = Some(applied);
        });
        cx.notify();
    }

    fn apply_settings_model(
        &mut self,
        model: SettingsModel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.theme_preference = model.theme_preference;
        apply_theme_preference(model.theme_preference, Some(window), cx);
        self.font_size_px = apply_zoom(model.font_size_px, cx);

        if self.split_layout != model.split_layout {
            self.split_layout = model.split_layout;
            for tab in &self.tabs {
                tab.update(cx, |session, cx| {
                    session.set_split_layout(model.split_layout, cx);
                });
            }
        }
        if self.soft_wrap != model.soft_wrap {
            self.soft_wrap = model.soft_wrap;
            for tab in &self.tabs {
                tab.update(cx, |session, cx| {
                    session.set_soft_wrap(model.soft_wrap, window, cx);
                });
            }
        }

        self.persist_config_patch(cx, |cfg| {
            model.apply_to_config(cfg);
        });
        cx.notify();
    }

    fn handle_session_event(
        &mut self,
        event: &RequestSessionEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            RequestSessionEvent::DirtyChanged(_, _) | RequestSessionEvent::TitleChanged(_, _) => {
                cx.notify();
            }
            RequestSessionEvent::Saved(_, path) => {
                let path = path.clone();
                self.sidebar.update(cx, |s, cx| {
                    s.set_selected_path(Some(path), cx);
                    s.reload(cx);
                });
                self.persist_open_tabs(cx);
                self.refresh_git_status(cx);
            }
            RequestSessionEvent::SendRequested(id) => {
                let id = *id;
                if let Some(session) = self
                    .tabs
                    .iter()
                    .find(|t| t.read(cx).session_id() == id)
                    .cloned()
                {
                    let env_vars = self.active_env_vars();
                    let options = self.current_request_options(cx);
                    session.update(cx, |s, cx| {
                        s.send_request(&env_vars, options, window, cx);
                    });
                }
            }
            RequestSessionEvent::ResponseCompleted { entry, .. } => {
                let entry = entry.clone();
                if cx.try_global::<AppServices>().is_some() {
                    let history_snapshot = cx.update_global::<AppServices, _>(|services, cx| {
                        services.record_history(entry, cx);
                        services.history.clone()
                    });
                    self.sidebar.update(cx, |s, cx| {
                        s.set_history(history_snapshot, cx);
                    });
                }
            }
            RequestSessionEvent::OpenFolderToSave(id) => {
                self.open_folder_dialog(Some(*id), window, cx);
            }
            RequestSessionEvent::RequestDelete(path) => {
                let path = path.clone();
                let name = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("request")
                    .to_string();
                self.confirm_delete_request(path, name, window, cx);
            }
        }
    }

    fn handle_collection_event(
        &mut self,
        event: &CollectionEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            CollectionEvent::OpenRequest(path) => match storage::load_saved_request(path) {
                Ok(saved) => {
                    self.open_saved_request_tab(saved, Some(path.clone()), window, cx);
                }
                Err(err) => {
                    window.push_notification(
                        Notification::error(format!("Failed to load request: {err}"))
                            .title("Open failed"),
                        cx,
                    );
                }
            },
            CollectionEvent::LoadQuickStart(ix) => {
                if let Some((title, method, url, body)) = QUICK_START_REQUESTS.get(*ix) {
                    let mut req = SavedRequest::new(*title, method.as_str(), *url);
                    req.body = (*body).to_string();
                    self.open_saved_request_tab(req, None, window, cx);
                }
            }
            CollectionEvent::OpenFolderRequested => {
                self.open_folder_dialog(None, window, cx);
            }
            CollectionEvent::RequestRenamed {
                old_path,
                new_path,
                new_name,
            } => {
                for tab in &self.tabs {
                    if tab.read(cx).selected_path() == Some(old_path.as_path()) {
                        tab.update(cx, |session, cx| {
                            session.set_selected_path(Some(new_path.clone()), cx);
                            session.set_title_programmatic(new_name, window, cx);
                        });
                    }
                }
                self.persist_open_tabs(cx);
                self.refresh_git_status(cx);
            }
            CollectionEvent::RequestDeleteRequested { path, name } => {
                self.confirm_delete_request(path.clone(), name.clone(), window, cx);
            }
            CollectionEvent::WorkspaceFilesChanged => {
                self.refresh_envs(cx);
                self.refresh_git_status(cx);
            }
            CollectionEvent::ReopenHistory(entry) => {
                let req = SavedRequest::new(entry.url.clone(), entry.method.as_str(), &entry.url);
                self.open_saved_request_tab(req, None, window, cx);
            }
        }
    }

    fn confirm_delete_request(
        &mut self,
        path: PathBuf,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.entity();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let shell = shell.clone();
            let path_to_delete = path.clone();
            alert
                .confirm()
                .title(format!("Delete \"{name}\"?"))
                .description("This permanently removes the request file from disk.")
                .ok_text("Delete request")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    match storage::delete_request_file(&path_to_delete) {
                        Ok(()) => {
                            shell.update(cx, |this, cx| {
                                let matching: Vec<SessionId> = this
                                    .tabs
                                    .iter()
                                    .filter(|t| {
                                        t.read(cx).selected_path() == Some(path_to_delete.as_path())
                                    })
                                    .map(|t| t.read(cx).session_id())
                                    .collect();
                                for id in matching {
                                    this.force_close_tab(id, window, cx);
                                }
                                this.sidebar.update(cx, |s, cx| s.reload(cx));
                                this.refresh_git_status(cx);
                            });
                            window.push_notification(Notification::success("Request deleted."), cx);
                        }
                        Err(err) => {
                            window.push_notification(
                                Notification::error(format!("Delete failed: {err}")),
                                cx,
                            );
                        }
                    }
                    true
                })
        });
    }

    fn handle_git_event(
        &mut self,
        event: GitPanelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self.current_folder.clone() else {
            return;
        };

        if let GitPanelEvent::OpenDiff { path, staged } = event {
            let path_clone = path.clone();
            cx.spawn_in(window, async move |_, cx| {
                let result: Result<String, String> = cx
                    .background_executor()
                    .spawn(async move {
                        let svc = GitService::new(&folder).map_err(|e| e.to_string())?;
                        svc.unified_diff(&path_clone, staged)
                            .map_err(|e| e.to_string())
                    })
                    .await;
                let _ = cx.update(|window, cx| match result {
                    Ok(patch) => {
                        open_git_diff_sheet(&path, staged, &patch, window, cx);
                    }
                    Err(err) => {
                        window.push_notification(
                            Notification::error(format!("Failed to load diff: {err}")),
                            cx,
                        );
                    }
                });
            })
            .detach();
            return;
        }

        if matches!(event, GitPanelEvent::Refresh) {
            self.refresh_git_status(cx);
            return;
        }

        let needs_sidebar_reload = matches!(
            event,
            GitPanelEvent::DiscardFile(_) | GitPanelEvent::SwitchBranch(_)
        );

        cx.spawn_in(window, async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let svc = match GitService::new(&folder) {
                        Ok(s) => s,
                        Err(e) => return GitBgOutcome::Failed(e.to_string()),
                    };

                    let op_res = match event {
                        GitPanelEvent::StageFile(p) => svc.stage_file(&p),
                        GitPanelEvent::UnstageFile(p) => svc.unstage_file(&p),
                        GitPanelEvent::StageAll => svc.stage_all(),
                        GitPanelEvent::UnstageAll => svc.unstage_all(),
                        GitPanelEvent::DiscardFile(p) => svc.discard_file(&p),
                        GitPanelEvent::SwitchBranch(name) => svc.checkout_branch(&name),
                        GitPanelEvent::Commit(msg) => {
                            return match svc.commit(&msg) {
                                Ok(_) => GitBgOutcome::Committed { message: msg },
                                Err(e) => GitBgOutcome::Failed(e.to_string()),
                            };
                        }
                        GitPanelEvent::OpenDiff { .. } | GitPanelEvent::Refresh => Ok(()),
                    };

                    if let Err(err) = op_res {
                        return GitBgOutcome::Failed(err.to_string());
                    }

                    let branch = svc.get_current_branch().ok();
                    let branches = svc.list_branches().unwrap_or_default();
                    let changes = svc.get_status().unwrap_or_default();
                    GitBgOutcome::State {
                        has_repo: true,
                        branch,
                        branches,
                        changes,
                    }
                })
                .await;

            let _ = this.update_in(cx, |this, window, cx| match outcome {
                GitBgOutcome::State {
                    has_repo,
                    branch,
                    branches,
                    changes,
                } => {
                    this.git_branch = branch.clone();
                    this.git_panel.update(cx, |p, cx| {
                        p.set_repo_state(has_repo, branch, branches, changes, cx);
                    });
                    if needs_sidebar_reload {
                        this.sidebar.update(cx, |s, cx| s.reload(cx));
                    }
                    cx.notify();
                }
                GitBgOutcome::Committed { message } => {
                    this.git_panel.update(cx, |p, cx| {
                        p.clear_commit_message(window, cx);
                    });
                    let summary = message.lines().next().unwrap_or("Changes committed");
                    window.push_notification(
                        Notification::success(format!("Committed: {summary}")),
                        cx,
                    );
                    this.refresh_git_status(cx);
                }
                GitBgOutcome::Failed(msg) => {
                    this.git_panel
                        .update(cx, |p, cx| p.set_committing(false, cx));
                    window.push_notification(Notification::error(msg).title("Git error"), cx);
                }
            });
        })
        .detach();
    }

    fn open_folder_dialog(
        &mut self,
        pending_save_session: Option<SessionId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let folder = rfd::AsyncFileDialog::new()
                .set_title("Open Collection Folder")
                .pick_folder()
                .await
                .map(|handle| handle.path().to_path_buf());
            let Some(folder) = folder else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.set_folder(Some(folder.clone()), window, cx);
                let has_git = this.git_branch.is_some();
                if let Some(session_id) = pending_save_session
                    && let Some(tab) = this
                        .tabs
                        .iter()
                        .find(|t| t.read(cx).session_id() == session_id)
                        .cloned()
                {
                    tab.update(cx, |session, cx| {
                        session.save_to_folder(Some(folder), has_git, window, cx);
                    });
                }
            });
        })
        .detach();
    }

    pub fn open_command_palette_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let requests: Vec<PaletteRequestItem> = self
            .sidebar
            .read(cx)
            .all_requests()
            .into_iter()
            .map(|r| PaletteRequestItem {
                path: r.path,
                name: r.name,
                method: r.method,
            })
            .collect();

        let mut envs: Vec<PaletteEnvItem> = vec![PaletteEnvItem {
            name: None,
            label: "No Environment".to_string(),
            active: self.active_env.is_none(),
        }];
        for profile in &self.env_profiles {
            envs.push(PaletteEnvItem {
                name: Some(profile.name.clone()),
                label: format!("{} ({} vars)", profile.name, profile.vars.len()),
                active: self.active_env.as_deref() == Some(profile.name.as_str()),
            });
        }

        let shell = cx.entity();
        open_command_palette(
            requests,
            envs,
            move |selection, window, cx| {
                shell.update(cx, |this, cx| match selection {
                    PaletteSelection::OpenRequest(path) => {
                        if let Ok(saved) = storage::load_saved_request(&path) {
                            this.open_saved_request_tab(saved, Some(path), window, cx);
                        }
                    }
                    PaletteSelection::SelectEnv(env_name) => {
                        this.set_active_env(env_name, cx);
                    }
                    PaletteSelection::RunCommand(cmd) => match cmd {
                        PaletteCommand::NewRequest => {
                            this.open_new_tab(window, cx);
                        }
                        PaletteCommand::SaveRequest => this.save_active_request(window, cx),
                        PaletteCommand::SendRequest => this.send_active_request(window, cx),
                        PaletteCommand::OpenFolder => this.open_folder_dialog(None, window, cx),
                        PaletteCommand::ImportCurl => this.open_import_curl(window, cx),
                        PaletteCommand::CopyAsCurl => this.copy_active_as_curl(window, cx),
                        PaletteCommand::ToggleSidebar => this.toggle_sidebar(cx),
                        PaletteCommand::ToggleSplitLayout => this.toggle_split_layout(cx),
                        PaletteCommand::ToggleTheme => this.toggle_theme(window, cx),
                        PaletteCommand::OpenSettings => this.open_settings(window, cx),
                        PaletteCommand::ZoomIn => this.set_zoom(this.font_size_px + 1.0, cx),
                        PaletteCommand::ZoomOut => this.set_zoom(this.font_size_px - 1.0, cx),
                        PaletteCommand::ResetZoom => this.set_zoom(DEFAULT_ZOOM_FONT_PX, cx),
                    },
                });
            },
            window,
            cx,
        );
    }

    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut model = cx
            .try_global::<AppServices>()
            .map(|s| SettingsModel::from_config(&s.config))
            .unwrap_or_default();
        model.theme_preference = self.theme_preference;
        model.font_size_px = self.font_size_px;
        model.split_layout = self.split_layout;
        model.soft_wrap = self.soft_wrap;

        let shell = cx.entity();
        open_settings_sheet(
            model,
            move |updated, cx| {
                let Some(handle) = cx.windows().into_iter().next() else {
                    return;
                };
                let _ = cx.update_window(handle, |_, window, cx| {
                    shell.update(cx, |this, cx| {
                        this.apply_settings_model(updated, window, cx);
                    });
                });
            },
            window,
            cx,
        );
    }

    fn open_import_curl(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.entity();
        open_import_curl_dialog(
            move |parsed, window, cx| {
                shell.update(cx, |this, cx| {
                    this.open_saved_request_tab(parsed, None, window, cx);
                });
            },
            window,
            cx,
        );
    }

    fn save_active_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.active_session_for_app(cx).cloned() else {
            return;
        };
        let folder = self.current_folder.clone();
        let has_git = self.git_branch.is_some();
        session.update(cx, |s, cx| s.save_to_folder(folder, has_git, window, cx));
    }

    fn send_active_request(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.active_session_for_app(cx).cloned() else {
            return;
        };
        let env_vars = self.active_env_vars();
        let options = self.current_request_options(cx);
        session.update(cx, |s, cx| s.send_request(&env_vars, options, window, cx));
    }

    fn copy_active_as_curl(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(session) = self.active_session_for_app(cx).cloned() else {
            return;
        };
        let env_vars = self.active_env_vars();
        session.update(cx, |s, cx| s.copy_as_curl(&env_vars, window, cx));
    }

    fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_visible = !self.sidebar_visible;
        let visible = self.sidebar_visible;
        self.persist_config_patch(cx, |cfg| {
            cfg.sidebar_visible = Some(visible);
        });
        cx.notify();
    }

    fn toggle_split_layout(&mut self, cx: &mut Context<Self>) {
        let next = match self.split_layout {
            SplitLayout::Horizontal => SplitLayout::Vertical,
            SplitLayout::Vertical => SplitLayout::Horizontal,
        };
        self.split_layout = next;
        for tab in &self.tabs {
            tab.update(cx, |s, cx| s.set_split_layout(next, cx));
        }
        let val = next.as_config().to_string();
        self.persist_config_patch(cx, |cfg| {
            cfg.split_layout = Some(val);
        });
        cx.notify();
    }

    fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = match resolve_theme_mode(self.theme_preference, window.appearance()) {
            gpui_kit::component::ThemeMode::Dark => ThemePreference::Light,
            gpui_kit::component::ThemeMode::Light => ThemePreference::Dark,
        };
        self.theme_preference = next;
        apply_theme_preference(next, Some(window), cx);
        let key = next.as_config().to_string();
        self.persist_config_patch(cx, |cfg| {
            cfg.theme_mode = Some(key);
        });
        cx.notify();
    }

    fn clamped_sidebar_width(&self, window: &Window) -> f32 {
        let viewport_rem = (f32::from(window.viewport_size().width) / self.font_size_px).max(40.0);
        let max_rem = (viewport_rem * 0.42).max(14.0);
        self.sidebar_width_rem.clamp(12.0, max_rem)
    }

    fn render_title_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = matches!(
            resolve_theme_mode(self.theme_preference, window.appearance()),
            gpui_kit::component::ThemeMode::Dark
        );
        let env_label: SharedString = match &self.active_env {
            Some(name) => format!("Env: {name}").into(),
            None => "Env: None".into(),
        };
        let env_profiles = self.env_profiles.clone();
        let active_env = self.active_env.clone();
        let shell_for_env = cx.entity();

        let folder_label = self
            .current_folder
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(|n| format!("API Client — {n}"))
            .unwrap_or_else(|| "API Client".to_string());

        TitleBar::new().child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        // Stop left-press propagation so HTCAPTION drag hit-testing on Windows
                        // does not swallow clicks on title-bar controls.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            Button::new("toggle-sidebar-btn")
                                .ghost()
                                .small()
                                .icon(IconName::PanelLeft)
                                .tooltip("Toggle sidebar")
                                .accessibility_label("Toggle sidebar")
                                .selected(self.sidebar_visible)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_sidebar(cx);
                                })),
                        )
                        .child(
                            Button::new("open-folder-title-btn")
                                .ghost()
                                .small()
                                .icon(IconName::FolderOpen)
                                .label("Open folder…")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_folder_dialog(None, window, cx);
                                })),
                        )
                        .child(
                            Button::new("env-selector-btn")
                                .ghost()
                                .small()
                                .icon(IconName::Globe)
                                .label(env_label)
                                .dropdown_caret(true)
                                .tooltip("Switch active .env profile")
                                .dropdown_menu(move |mut menu, _, _| {
                                    let shell_none = shell_for_env.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new("No Environment")
                                            .checked(active_env.is_none())
                                            .on_click(move |_, _, cx| {
                                                shell_none.update(cx, |this, cx| {
                                                    this.set_active_env(None, cx);
                                                });
                                            }),
                                    );
                                    for profile in &env_profiles {
                                        let shell_p = shell_for_env.clone();
                                        let target = profile.name.clone();
                                        let checked =
                                            active_env.as_deref() == Some(profile.name.as_str());
                                        menu = menu.item(
                                            PopupMenuItem::new(format!(
                                                "{} ({} vars)",
                                                profile.name,
                                                profile.vars.len()
                                            ))
                                            .checked(checked)
                                            .on_click(move |_, _, cx| {
                                                shell_p.update(cx, |this, cx| {
                                                    this.set_active_env(Some(target.clone()), cx);
                                                });
                                            }),
                                        );
                                    }
                                    menu
                                }),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(cx.theme().muted_foreground)
                        .child(folder_label),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(
                            Button::new("command-palette-btn")
                                .ghost()
                                .small()
                                .icon(IconName::Search)
                                .label("Commands…")
                                .tooltip("Command palette (Cmd/Ctrl+K)")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_command_palette_modal(window, cx);
                                })),
                        )
                        .child(
                            Button::new("import-curl-title-btn")
                                .ghost()
                                .small()
                                .label("Import cURL…")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_import_curl(window, cx);
                                })),
                        )
                        .child(
                            Button::new("toggle-split-btn")
                                .ghost()
                                .small()
                                .icon(IconName::LayoutDashboard)
                                .tooltip("Toggle split orientation")
                                .accessibility_label("Toggle split orientation")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toggle_split_layout(cx);
                                })),
                        )
                        .child(
                            Button::new("toggle-theme-btn")
                                .ghost()
                                .small()
                                .icon(if is_dark {
                                    IconName::Sun
                                } else {
                                    IconName::Moon
                                })
                                .tooltip("Toggle color theme")
                                .accessibility_label("Toggle color theme")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_theme(window, cx);
                                })),
                        )
                        .child(
                            Button::new("open-settings-btn")
                                .ghost()
                                .small()
                                .icon(IconName::Settings)
                                .tooltip("Settings…")
                                .accessibility_label("Settings")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_settings(window, cx);
                                })),
                        ),
                ),
        )
    }

    fn render_tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut active_index = 0;
        let tab_items: Vec<Tab> = self
            .tabs
            .iter()
            .enumerate()
            .map(|(ix, session)| {
                let s = session.read(cx);
                let id = s.session_id();
                if id == self.active_tab_id {
                    active_index = ix;
                }
                let method = s.method();
                let color = method_color(method, cx.theme());
                let title = s.title(cx);
                let dirty = s.is_dirty();
                let label: SharedString = if dirty {
                    format!("● {title}").into()
                } else {
                    title
                };
                let close_id = ElementId::Name(format!("close-tab-{}", id.0).into());
                let shell = cx.entity();

                Tab::new()
                    .label(label)
                    .prefix(
                        div()
                            .text_xs()
                            .font_weight(gpui_kit::FontWeight::BOLD)
                            .text_color(color)
                            .child(method.as_str()),
                    )
                    .suffix(
                        Button::new(close_id)
                            .ghost()
                            .xsmall()
                            .icon(IconName::Close)
                            .accessibility_label("Close tab")
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                shell.update(cx, |this, cx| {
                                    this.close_tab_by_id(id, window, cx);
                                });
                            }),
                    )
            })
            .collect();

        TabBar::new("workspace-tab-bar")
            .small()
            .selected_index(active_index)
            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                this.switch_to_tab_index(*ix, cx);
            }))
            .children(tab_items)
            .suffix(
                Button::new("new-tab-btn")
                    .ghost()
                    .xsmall()
                    .icon(IconName::Plus)
                    .tooltip("New request tab")
                    .accessibility_label("New request tab")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_new_tab(window, cx);
                    })),
            )
    }

    fn render_sidebar_pane(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width_rem = self.clamped_sidebar_width(window);
        let selected_ix = match self.sidebar_tab {
            SidebarTab::Files => 0,
            SidebarTab::History => 1,
            SidebarTab::Git => 2,
        };

        v_flex()
            .id("workspace-sidebar")
            .w(rems(width_rem))
            .h_full()
            .min_h_0()
            .flex_shrink_0()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            .child(
                div()
                    .px_2()
                    .py_1p5()
                    .border_b_1()
                    .border_color(cx.theme().sidebar_border)
                    .child(
                        TabBar::new("sidebar-mode-tabs")
                            .segmented()
                            .small()
                            .selected_index(selected_ix)
                            .on_click(cx.listener(|this, ix: &usize, _, cx| {
                                this.sidebar_tab = match ix {
                                    1 => SidebarTab::History,
                                    2 => SidebarTab::Git,
                                    _ => SidebarTab::Files,
                                };
                                match this.sidebar_tab {
                                    SidebarTab::Files => {
                                        this.sidebar
                                            .update(cx, |s, cx| s.set_show_history(false, cx));
                                    }
                                    SidebarTab::History => {
                                        this.sidebar
                                            .update(cx, |s, cx| s.set_show_history(true, cx));
                                    }
                                    SidebarTab::Git => {
                                        this.refresh_git_status(cx);
                                    }
                                }
                                cx.notify();
                            }))
                            .child(Tab::new().label("Collections"))
                            .child(Tab::new().label("History"))
                            .child(Tab::new().label("Git")),
                    ),
            )
            .child(div().flex_1().min_h_0().map(|this| match self.sidebar_tab {
                SidebarTab::Files | SidebarTab::History => this.child(self.sidebar.clone()),
                SidebarTab::Git => this.child(self.git_panel.clone()),
            }))
    }

    fn render_status_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let radii = window_corner_radii(window, cx);
        let branch_label = self
            .git_branch
            .clone()
            .unwrap_or_else(|| "No Git repo".to_string());
        let env_label = self
            .active_env
            .clone()
            .unwrap_or_else(|| "No env".to_string());
        let status_label = self
            .active_session_for_app(cx)
            .map(|session| match session.read(cx).response_state() {
                api_core::types::ResponseState::Idle => "Ready".to_string(),
                api_core::types::ResponseState::Loading => "Sending request…".to_string(),
                api_core::types::ResponseState::Loaded(res) => {
                    format!("{} • {} ms", res.status_code, res.elapsed_ms)
                }
                api_core::types::ResponseState::Failed { elapsed_ms, .. } => {
                    format!("Failed ({elapsed_ms} ms)")
                }
            })
            .unwrap_or_else(|| "Ready".to_string());
        let zoom_pct = ((self.font_size_px / DEFAULT_ZOOM_FONT_PX) * 100.0).round() as u32;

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
            .left(
                div()
                    .id("status-env-label")
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("Env: {env_label}")),
            )
            .left(Separator::vertical())
            .left(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(status_label),
            )
            .right(
                Button::new("status-zoom-reset")
                    .ghost()
                    .xsmall()
                    .label(format!("{zoom_pct}%"))
                    .tooltip("Reset UI zoom")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_zoom(DEFAULT_ZOOM_FONT_PX, cx);
                    })),
            )
            .right(Separator::vertical())
            .right(concat!("API Client v", env!("CARGO_PKG_VERSION")))
    }
}

impl Render for WorkspaceShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active_session = self.active_session_for_app(cx).cloned();

        v_flex()
            .id("workspace-shell")
            .key_context(ACTION_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .min_h_0()
            .bg(cx.theme().background)
            .on_action(cx.listener(|this, _: &SendRequest, window, cx| {
                this.send_active_request(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelRequest, _, cx| {
                if let Some(session) = this.active_session_for_app(cx).cloned() {
                    session.update(cx, |s, cx| s.cancel_request(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &SaveRequest, window, cx| {
                this.save_active_request(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| {
                this.open_new_tab(window, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| {
                let id = this.active_tab_id;
                this.close_tab_by_id(id, window, cx);
            }))
            .on_action(cx.listener(|_, _: &CloseWindow, window, _| {
                window.remove_window();
            }))
            .on_action(cx.listener(|this, _: &OpenFolder, window, cx| {
                this.open_folder_dialog(None, window, cx);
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
            .on_action(cx.listener(|this, _: &OpenCommandPalette, window, cx| {
                this.open_command_palette_modal(window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                this.open_settings(window, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusUrl, window, cx| {
                if let Some(session) = this.active_session_for_app(cx).cloned() {
                    session.update(cx, |s, cx| s.focus_url(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &FormatBody, window, cx| {
                if let Some(session) = this.active_session_for_app(cx).cloned() {
                    session.update(cx, |s, cx| s.format_body(window, cx));
                }
            }))
            .on_action(cx.listener(|this, _: &CopyAsCurl, window, cx| {
                this.copy_active_as_curl(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ImportCurl, window, cx| {
                this.open_import_curl(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, _, cx| {
                this.set_zoom(this.font_size_px + 1.0, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomOut, _, cx| {
                this.set_zoom(this.font_size_px - 1.0, cx);
            }))
            .on_action(cx.listener(|this, _: &ResetZoom, _, cx| {
                this.set_zoom(DEFAULT_ZOOM_FONT_PX, cx);
            }))
            .on_action(cx.listener(|this, _: &SwitchTab1, _, cx| this.switch_to_tab_index(0, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab2, _, cx| this.switch_to_tab_index(1, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab3, _, cx| this.switch_to_tab_index(2, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab4, _, cx| this.switch_to_tab_index(3, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab5, _, cx| this.switch_to_tab_index(4, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab6, _, cx| this.switch_to_tab_index(5, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab7, _, cx| this.switch_to_tab_index(6, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab8, _, cx| this.switch_to_tab_index(7, cx)))
            .on_action(cx.listener(|this, _: &SwitchTab9, _, cx| {
                let last = this.tabs.len().saturating_sub(1);
                this.switch_to_tab_index(last, cx);
            }))
            .child(self.render_title_bar(window, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .when(self.sidebar_visible, |this| {
                        this.child(self.render_sidebar_pane(window, cx))
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(
                                div()
                                    .border_b_1()
                                    .border_color(cx.theme().border)
                                    .child(self.render_tab_bar(cx)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .when_some(active_session, |this, session| this.child(session)),
                            ),
                    ),
            )
            .child(self.render_status_bar(window, cx))
    }
}
