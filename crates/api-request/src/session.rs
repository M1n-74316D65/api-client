use crate::auth_editor::{AuthInputs, render_auth_editor};
use crate::body_editor::{BodyEditorHandlers, BodyEditorProps, MultipartRow, render_body_editor};
use crate::header_table::KeyValueTableDelegate;
use crate::kv_editor::{
    KeyValueRow, KvEditorLabels, collect_kv_saved, enabled_kv_pairs, render_kv_editor,
};
use crate::response_view::{
    ResponseInspectorHandlers, ResponseInspectorProps, build_diff_files, decode_preview_image,
    render_response_inspector,
};
use api_core::curl::{apply_auth_headers, build_curl_command, parse_curl_command};
use api_core::env::interpolate_with_diagnostics;
use api_core::http::{self, HttpResponse, RequestOptions, RequestPayload};
use api_core::storage::{self, HistoryEntry};
use api_core::types::{
    AuthKind, BodyKind, HttpMethod, RequestTab, ResponseData, ResponseState, ResponseTab,
    SavedAuth, SavedKeyValue, SavedRequest, SplitLayout,
};
use api_core::url_params::{build_url_with_params, replace_url_params, split_url_query};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::diff::DiffState;
use gpui_kit::component::input::{EditorState, Input, InputEvent, InputState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::table::TableState;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{
    Disableable as _, IconName, IndexPath, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, EventEmitter,
    Focusable as _, Image, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    Styled as _, Subscription, Task, Window, div, rems,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_RESPONSE_DISPLAY_BYTES: usize = 200_000;

/// Stable domain identity for an open request tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(pub u64);

/// Semantic events emitted by [`RequestSession`] to its owning shell.
pub enum RequestSessionEvent {
    DirtyChanged(SessionId, bool),
    TitleChanged(SessionId, SharedString),
    Saved(SessionId, PathBuf),
    SendRequested(SessionId),
    ResponseCompleted {
        session_id: SessionId,
        entry: HistoryEntry,
    },
    OpenFolderToSave(SessionId),
    RequestDelete(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KvRowKind {
    Param,
    Header,
    Form,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SyncOrigin {
    None,
    UrlBar,
    ParamsTable,
}

/// Independent per-tab request composer and response inspector entity.
pub struct RequestSession {
    session_id: SessionId,
    selected_path: Option<PathBuf>,
    method: HttpMethod,
    method_select: Entity<SelectState<SearchableVec<SharedString>>>,
    name_input: Entity<InputState>,
    url_input: Entity<InputState>,

    active_tab: RequestTab,
    body_kind: BodyKind,
    body_kind_select: Entity<SelectState<SearchableVec<SharedString>>>,
    body_editor: Entity<EditorState>,
    graphql_vars_editor: Entity<EditorState>,
    form_rows: Vec<KeyValueRow>,
    multipart_rows: Vec<MultipartRow>,
    binary_path_input: Entity<InputState>,

    auth_kind: AuthKind,
    auth_bearer_input: Entity<InputState>,
    auth_basic_user_input: Entity<InputState>,
    auth_basic_pass_input: Entity<InputState>,
    auth_apikey_header_input: Entity<InputState>,
    auth_apikey_value_input: Entity<InputState>,

    params: Vec<KeyValueRow>,
    headers: Vec<KeyValueRow>,
    kv_subscriptions: Vec<(u64, Subscription)>,
    next_row_id: u64,

    response_tab: ResponseTab,
    response_pretty: bool,
    response_state: ResponseState,
    previous_response_body: Option<String>,
    response_viewer: Entity<EditorState>,
    headers_table: Entity<TableState<KeyValueTableDelegate>>,
    cookies_table: Entity<TableState<KeyValueTableDelegate>>,
    sent_headers_table: Entity<TableState<KeyValueTableDelegate>>,
    diff_state: Option<Entity<DiffState>>,
    preview_image: Option<Arc<Image>>,

    split_layout: SplitLayout,
    is_dirty: bool,
    suppress_dirty: bool,
    sync_origin: SyncOrigin,
    request_revision: u64,
    active_request_task: Option<Task<()>>,
    action_key_context: &'static str,
    shortcut_hints: Vec<(&'static dyn Action, &'static str)>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<RequestSessionEvent> for RequestSession {}

impl RequestSession {
    pub fn new_blank(
        session_id: SessionId,
        split_layout: SplitLayout,
        soft_wrap: bool,
        action_key_context: &'static str,
        shortcut_hints: Vec<(&'static dyn Action, &'static str)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut req = SavedRequest::new("New Request", "GET", "");
        req.headers = vec![SavedKeyValue::new("Content-Type", "application/json", true)];
        Self::from_saved_request(
            session_id,
            &req,
            None,
            split_layout,
            soft_wrap,
            action_key_context,
            shortcut_hints,
            window,
            cx,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn from_saved_request(
        session_id: SessionId,
        req: &SavedRequest,
        selected_path: Option<PathBuf>,
        split_layout: SplitLayout,
        soft_wrap: bool,
        action_key_context: &'static str,
        shortcut_hints: Vec<(&'static dyn Action, &'static str)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let method = HttpMethod::from_str_lossy(&req.method);
        let method_items = SearchableVec::new(
            HttpMethod::ALL
                .iter()
                .map(|m| SharedString::from(m.as_str()))
                .collect::<Vec<_>>(),
        );
        let method_select = cx.new(|cx| {
            SelectState::new(
                method_items,
                Some(IndexPath::new(method.index())),
                window,
                cx,
            )
        });

        let body_kind = req.effective_body_kind();
        let body_kind_items = SearchableVec::new(
            BodyKind::ALL
                .iter()
                .map(|k| SharedString::from(k.label()))
                .collect::<Vec<_>>(),
        );
        let body_kind_select = cx.new(|cx| {
            SelectState::new(
                body_kind_items,
                Some(IndexPath::new(body_kind.index())),
                window,
                cx,
            )
        });

        let name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Request name")
                .default_value(req.name.clone())
        });
        let url_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("https://api.example.com/resource (or paste cURL)")
                .default_value(req.url.clone())
        });
        let binary_path_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("/path/to/payload.bin"));

        let body_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(body_kind.editor_language())
                .auto_close(true)
                .smart_indent(true)
                .soft_wrap(soft_wrap)
                .folding(true)
                .placeholder("Enter request body…")
                .default_value(req.body.clone())
        });
        let graphql_vars_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("json")
                .auto_close(true)
                .smart_indent(true)
                .soft_wrap(soft_wrap)
                .folding(true)
                .placeholder("{\"id\": 1}")
                .default_value(req.graphql_variables.clone())
        });
        let response_viewer = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language("json")
                .soft_wrap(soft_wrap)
                .folding(true);
            state.set_readonly(true, cx);
            state
        });

        let headers_table = cx.new(|cx| {
            TableState::new(
                KeyValueTableDelegate::new_two_col("Header", "Value"),
                window,
                cx,
            )
            .sortable(true)
            .col_resizable(true)
        });
        let cookies_table = cx.new(|cx| {
            TableState::new(
                KeyValueTableDelegate::new_three_col("Name", "Value", "Attributes"),
                window,
                cx,
            )
            .sortable(true)
            .col_resizable(true)
        });
        let sent_headers_table = cx.new(|cx| {
            TableState::new(
                KeyValueTableDelegate::new_two_col("Header", "Value"),
                window,
                cx,
            )
            .sortable(true)
            .col_resizable(true)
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

        let mut subscriptions = Vec::new();
        subscriptions.push(cx.subscribe_in(
            &url_input,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => {
                    cx.emit(RequestSessionEvent::SendRequested(this.session_id));
                }
                InputEvent::Change => {
                    this.on_url_input_changed(window, cx);
                }
                _ => {}
            },
        ));
        subscriptions.push(
            cx.subscribe(&name_input, |this, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) && !this.suppress_dirty {
                    let title: SharedString = state.read(cx).value();
                    cx.emit(RequestSessionEvent::TitleChanged(this.session_id, title));
                    this.mark_dirty(cx);
                }
            }),
        );
        for dirty_input in [
            &auth_bearer_input,
            &auth_basic_user_input,
            &auth_basic_pass_input,
            &auth_apikey_header_input,
            &auth_apikey_value_input,
            &binary_path_input,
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
            cx.subscribe(&body_editor, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.mark_dirty(cx);
                }
            }),
        );
        subscriptions.push(cx.subscribe(
            &graphql_vars_editor,
            |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.mark_dirty(cx);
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
        subscriptions.push(cx.subscribe(
            &body_kind_select,
            |this, state, event: &SelectEvent<SearchableVec<SharedString>>, cx| {
                if matches!(event, SelectEvent::Confirm(_))
                    && let Some(ix) = state.read(cx).selected_index(cx)
                {
                    this.body_kind = BodyKind::from_index(ix.row);
                    let lang = this.body_kind.editor_language();
                    this.body_editor.update(cx, |ed, cx| {
                        ed.set_highlighter(lang, cx);
                    });
                    this.mark_dirty(cx);
                }
            },
        ));

        let mut session = Self {
            session_id,
            selected_path,
            method,
            method_select,
            name_input,
            url_input,
            active_tab: RequestTab::Params,
            body_kind,
            body_kind_select,
            body_editor,
            graphql_vars_editor,
            form_rows: Vec::new(),
            multipart_rows: Vec::new(),
            binary_path_input,
            auth_kind: req.auth.kind(),
            auth_bearer_input,
            auth_basic_user_input,
            auth_basic_pass_input,
            auth_apikey_header_input,
            auth_apikey_value_input,
            params: Vec::new(),
            headers: Vec::new(),
            kv_subscriptions: Vec::new(),
            next_row_id: 1,
            response_tab: ResponseTab::Body,
            response_pretty: true,
            response_state: ResponseState::Idle,
            previous_response_body: None,
            response_viewer,
            headers_table,
            cookies_table,
            sent_headers_table,
            diff_state: None,
            preview_image: None,
            split_layout,
            is_dirty: false,
            suppress_dirty: true,
            sync_origin: SyncOrigin::None,
            request_revision: 0,
            active_request_task: None,
            action_key_context,
            shortcut_hints,
            _subscriptions: subscriptions,
        };

        session.apply_saved_auth(&req.auth, window, cx);
        session.populate_rows_from_request(req, window, cx);
        session.suppress_dirty = false;
        session
    }

    pub fn session_id(&self) -> SessionId {
        self.session_id
    }

    pub fn selected_path(&self) -> Option<&Path> {
        self.selected_path.as_deref()
    }

    pub fn set_selected_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.selected_path = path;
        cx.notify();
    }

    pub fn method(&self) -> HttpMethod {
        self.method
    }

    pub fn title(&self, cx: &App) -> SharedString {
        let raw = self.name_input.read(cx).value();
        if raw.trim().is_empty() {
            "Untitled Request".into()
        } else {
            raw
        }
    }

    pub fn set_title_programmatic(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.suppress_dirty = true;
        self.name_input
            .update(cx, |s, cx| s.set_value(name, window, cx));
        self.suppress_dirty = false;
        cx.emit(RequestSessionEvent::TitleChanged(
            self.session_id,
            SharedString::from(name.to_string()),
        ));
        cx.notify();
    }

    pub fn is_dirty(&self) -> bool {
        self.is_dirty
    }

    pub fn active_tab(&self) -> RequestTab {
        self.active_tab
    }

    pub fn response_tab(&self) -> ResponseTab {
        self.response_tab
    }

    pub fn response_state(&self) -> &ResponseState {
        &self.response_state
    }

    pub fn url_value(&self, cx: &App) -> SharedString {
        self.url_input.read(cx).value()
    }

    pub fn param_row_count(&self) -> usize {
        self.params.len()
    }

    pub fn header_row_count(&self) -> usize {
        self.headers.len()
    }

    pub fn auth_kind(&self) -> AuthKind {
        self.auth_kind
    }

    pub fn body_kind(&self) -> BodyKind {
        self.body_kind
    }

    pub fn set_split_layout(&mut self, layout: SplitLayout, cx: &mut Context<Self>) {
        self.split_layout = layout;
        cx.notify();
    }

    pub fn set_soft_wrap(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.body_editor
            .update(cx, |ed, cx| ed.set_soft_wrap(enabled, window, cx));
        self.graphql_vars_editor
            .update(cx, |ed, cx| ed.set_soft_wrap(enabled, window, cx));
        self.response_viewer
            .update(cx, |ed, cx| ed.set_soft_wrap(enabled, window, cx));
    }

    pub fn focus_url(&self, window: &mut Window, cx: &mut App) {
        self.url_input.read(cx).focus_handle(cx).focus(window, cx);
    }

    fn mark_dirty(&mut self, cx: &mut Context<Self>) {
        if !self.suppress_dirty {
            let changed = !self.is_dirty;
            self.is_dirty = true;
            if changed {
                cx.emit(RequestSessionEvent::DirtyChanged(self.session_id, true));
            }
            cx.notify();
        }
    }

    fn alloc_kv_row(
        &mut self,
        key: &str,
        value: &str,
        enabled: bool,
        kind: KvRowKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> KeyValueRow {
        let id = self.next_row_id;
        self.next_row_id += 1;

        let key_owned = key.to_string();
        let val_owned = value.to_string();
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
            if val_owned.is_empty() {
                state
            } else {
                state.default_value(val_owned)
            }
        });

        let key_sub = cx.subscribe_in(
            &key_input,
            window,
            move |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    if kind == KvRowKind::Param {
                        this.on_params_table_changed(window, cx);
                    }
                    this.mark_dirty(cx);
                    cx.notify();
                }
            },
        );
        let val_sub = cx.subscribe_in(
            &value_input,
            window,
            move |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    if kind == KvRowKind::Param {
                        this.on_params_table_changed(window, cx);
                    }
                    this.mark_dirty(cx);
                }
            },
        );
        self.kv_subscriptions.push((id, key_sub));
        self.kv_subscriptions.push((id, val_sub));

        KeyValueRow::new(
            id,
            key_input,
            value_input,
            enabled,
            kind == KvRowKind::Header,
            window,
            cx,
        )
    }

    fn alloc_multipart_row(
        &mut self,
        key: &str,
        value: &str,
        is_file: bool,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MultipartRow {
        let id = self.next_row_id;
        self.next_row_id += 1;

        let key_owned = key.to_string();
        let val_owned = value.to_string();
        let key_input = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder("Field");
            if key_owned.is_empty() {
                state
            } else {
                state.default_value(key_owned)
            }
        });
        let value_input = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder(if is_file {
                "/path/to/file"
            } else {
                "Value"
            });
            if val_owned.is_empty() {
                state
            } else {
                state.default_value(val_owned)
            }
        });
        let k_sub = cx.subscribe(&key_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.mark_dirty(cx);
            }
        });
        let v_sub = cx.subscribe(&value_input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.mark_dirty(cx);
            }
        });
        self.kv_subscriptions.push((id, k_sub));
        self.kv_subscriptions.push((id, v_sub));
        MultipartRow::new(id, key_input, value_input, is_file, enabled)
    }

    fn populate_rows_from_request(
        &mut self,
        req: &SavedRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.params.clear();
        self.headers.clear();
        self.form_rows.clear();
        self.multipart_rows.clear();
        self.kv_subscriptions.clear();

        for p in &req.params {
            let row = self.alloc_kv_row(&p.key, &p.value, p.enabled, KvRowKind::Param, window, cx);
            self.params.push(row);
        }
        let empty_p = self.alloc_kv_row("", "", true, KvRowKind::Param, window, cx);
        self.params.push(empty_p);

        for h in &req.headers {
            let row = self.alloc_kv_row(&h.key, &h.value, h.enabled, KvRowKind::Header, window, cx);
            self.headers.push(row);
        }
        let empty_h = self.alloc_kv_row("", "", true, KvRowKind::Header, window, cx);
        self.headers.push(empty_h);

        for f in &req.form_fields {
            let row = self.alloc_kv_row(&f.key, &f.value, f.enabled, KvRowKind::Form, window, cx);
            self.form_rows.push(row);
        }
        let empty_f = self.alloc_kv_row("", "", true, KvRowKind::Form, window, cx);
        self.form_rows.push(empty_f);

        for m in &req.multipart_fields {
            let row = self.alloc_multipart_row(&m.key, &m.value, m.is_file, m.enabled, window, cx);
            self.multipart_rows.push(row);
        }
        let empty_m = self.alloc_multipart_row("", "", false, true, window, cx);
        self.multipart_rows.push(empty_m);
    }

    fn on_url_input_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.suppress_dirty || self.sync_origin != SyncOrigin::None {
            return;
        }
        let raw_url = self.url_input.read(cx).value().to_string();
        if raw_url.contains('?') {
            let (_, url_pairs) = split_url_query(&raw_url);
            let current_enabled = enabled_kv_pairs(&self.params, cx);
            if url_pairs != current_enabled {
                self.sync_origin = SyncOrigin::UrlBar;
                self.suppress_dirty = true;
                let disabled_rows: Vec<(String, String)> = self
                    .params
                    .iter()
                    .filter(|r| !r.is_enabled() && !r.key_value(cx).trim().is_empty())
                    .map(|r| (r.key_value(cx).to_string(), r.value_value(cx).to_string()))
                    .collect();
                let remove_ids: Vec<u64> = self.params.iter().map(|r| r.id()).collect();
                self.params.clear();
                self.kv_subscriptions
                    .retain(|(id, _)| !remove_ids.contains(id));

                for (k, v) in url_pairs {
                    let row = self.alloc_kv_row(&k, &v, true, KvRowKind::Param, window, cx);
                    self.params.push(row);
                }
                for (k, v) in disabled_rows {
                    let row = self.alloc_kv_row(&k, &v, false, KvRowKind::Param, window, cx);
                    self.params.push(row);
                }
                let trailing = self.alloc_kv_row("", "", true, KvRowKind::Param, window, cx);
                self.params.push(trailing);

                self.suppress_dirty = false;
                self.sync_origin = SyncOrigin::None;
            }
        }
        self.mark_dirty(cx);
    }

    fn on_params_table_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.suppress_dirty || self.sync_origin != SyncOrigin::None {
            return;
        }
        let raw_url = self.url_input.read(cx).value().to_string();
        let enabled = enabled_kv_pairs(&self.params, cx);
        let updated = replace_url_params(&raw_url, &enabled);
        if updated != raw_url {
            self.sync_origin = SyncOrigin::ParamsTable;
            self.suppress_dirty = true;
            self.url_input.update(cx, |s, cx| {
                s.set_value(&updated, window, cx);
            });
            self.suppress_dirty = false;
            self.sync_origin = SyncOrigin::None;
        }
    }

    pub fn apply_saved_request(
        &mut self,
        req: &SavedRequest,
        selected_path: Option<PathBuf>,
        mark_dirty: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_request(cx);
        self.suppress_dirty = true;
        self.sync_origin = SyncOrigin::UrlBar;

        let method = HttpMethod::from_str_lossy(&req.method);
        self.method = method;
        self.method_select.update(cx, |s, cx| {
            s.set_selected_index(Some(IndexPath::new(method.index())), window, cx);
        });

        let body_kind = req.effective_body_kind();
        self.body_kind = body_kind;
        self.body_kind_select.update(cx, |s, cx| {
            s.set_selected_index(Some(IndexPath::new(body_kind.index())), window, cx);
        });

        self.name_input
            .update(cx, |s, cx| s.set_value(&req.name, window, cx));
        self.url_input
            .update(cx, |s, cx| s.set_value(&req.url, window, cx));
        self.body_editor.update(cx, |ed, cx| {
            ed.set_value(&req.body, window, cx);
            ed.set_highlighter(body_kind.editor_language(), cx);
        });
        self.graphql_vars_editor.update(cx, |ed, cx| {
            ed.set_value(&req.graphql_variables, window, cx);
        });
        self.apply_saved_auth(&req.auth, window, cx);
        self.populate_rows_from_request(req, window, cx);

        self.selected_path = selected_path;
        self.is_dirty = mark_dirty;
        self.suppress_dirty = false;
        self.sync_origin = SyncOrigin::None;
        cx.emit(RequestSessionEvent::TitleChanged(
            self.session_id,
            self.title(cx),
        ));
        cx.emit(RequestSessionEvent::DirtyChanged(
            self.session_id,
            mark_dirty,
        ));
        cx.notify();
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

    pub fn to_saved_request(&self, cx: &App) -> SavedRequest {
        let mut req = SavedRequest::new(
            self.title(cx).to_string(),
            self.method.as_str(),
            self.url_input.read(cx).value().to_string(),
        );
        req.params = collect_kv_saved(&self.params, cx);
        req.headers = collect_kv_saved(&self.headers, cx);
        req.auth = self.current_saved_auth(cx);
        req.body_kind = Some(self.body_kind);
        req.body = match self.body_kind {
            BodyKind::Binary => self.binary_path_input.read(cx).value().to_string(),
            _ => self.body_editor.read(cx).value().to_string(),
        };
        req.form_fields = collect_kv_saved(&self.form_rows, cx);
        req.multipart_fields = self
            .multipart_rows
            .iter()
            .filter_map(|r| {
                let s = r.to_saved(cx);
                if s.key.trim().is_empty() && s.value.trim().is_empty() {
                    None
                } else {
                    Some(s)
                }
            })
            .collect();
        req.graphql_variables = self.graphql_vars_editor.read(cx).value().to_string();
        req
    }

    fn resolve_dispatch_inputs(
        &self,
        vars: &BTreeMap<String, String>,
        cx: &App,
    ) -> (String, Vec<(String, String)>, RequestPayload, Vec<String>) {
        let mut missing = Vec::new();
        let mut track = |input: &str| {
            let (out, u) = interpolate_with_diagnostics(input, vars);
            for key in u {
                if !missing.contains(&key) {
                    missing.push(key);
                }
            }
            out
        };

        let raw_url = self.url_input.read(cx).value().to_string();
        let (base_url, url_params) = split_url_query(&raw_url);
        let resolved_base = track(&base_url);

        let enabled_params = enabled_kv_pairs(&self.params, cx);
        let param_source = if enabled_params.is_empty() {
            url_params
        } else {
            enabled_params
        };
        let resolved_params: Vec<(String, String)> = param_source
            .into_iter()
            .map(|(k, v)| (track(&k), track(&v)))
            .collect();
        let final_url = build_url_with_params(&resolved_base, &resolved_params);

        let mut headers: Vec<(String, String)> = enabled_kv_pairs(&self.headers, cx)
            .into_iter()
            .map(|(k, v)| (track(&k), track(&v)))
            .collect();

        let interpolated_auth = match self.current_saved_auth(cx) {
            SavedAuth::None => SavedAuth::None,
            SavedAuth::Bearer { token } => SavedAuth::Bearer {
                token: track(&token),
            },
            SavedAuth::Basic { username, password } => SavedAuth::Basic {
                username: track(&username),
                password: track(&password),
            },
            SavedAuth::ApiKey { header_name, value } => SavedAuth::ApiKey {
                header_name: track(&header_name),
                value: track(&value),
            },
        };
        apply_auth_headers(&interpolated_auth, &mut headers);

        let payload = if !self.method.supports_body() {
            RequestPayload::Empty
        } else {
            match self.body_kind {
                BodyKind::None => RequestPayload::Empty,
                BodyKind::Json | BodyKind::Xml | BodyKind::Text => {
                    let body = track(self.body_editor.read(cx).value().as_ref());
                    RequestPayload::Raw(body)
                }
                BodyKind::GraphQl => {
                    let query = track(self.body_editor.read(cx).value().as_ref());
                    let vars_raw = track(self.graphql_vars_editor.read(cx).value().as_ref());
                    let vars_val = serde_json::from_str::<serde_json::Value>(&vars_raw)
                        .unwrap_or(serde_json::Value::Null);
                    let envelope = if vars_val.is_null() {
                        serde_json::json!({ "query": query })
                    } else {
                        serde_json::json!({ "query": query, "variables": vars_val })
                    };
                    if !headers
                        .iter()
                        .any(|(k, _)| k.trim().eq_ignore_ascii_case("content-type"))
                    {
                        headers.push(("Content-Type".into(), "application/json".into()));
                    }
                    RequestPayload::Raw(envelope.to_string())
                }
                BodyKind::FormUrlEncoded => {
                    let fields = enabled_kv_pairs(&self.form_rows, cx)
                        .into_iter()
                        .map(|(k, v)| (track(&k), track(&v)))
                        .collect();
                    RequestPayload::FormUrlEncoded(fields)
                }
                BodyKind::Multipart => {
                    let fields = self
                        .multipart_rows
                        .iter()
                        .filter(|r| r.is_enabled())
                        .map(|r| {
                            let s = r.to_saved(cx);
                            api_core::types::SavedMultipartField::new(
                                track(&s.key),
                                if s.is_file { s.value } else { track(&s.value) },
                                s.is_file,
                                true,
                            )
                        })
                        .collect();
                    RequestPayload::Multipart(fields)
                }
                BodyKind::Binary => {
                    let p = self.binary_path_input.read(cx).value().to_string();
                    if p.trim().is_empty() {
                        RequestPayload::Empty
                    } else {
                        RequestPayload::BinaryFile(PathBuf::from(p.trim()))
                    }
                }
            }
        };

        (final_url, headers, payload, missing)
    }

    pub fn send_request(
        &mut self,
        env_vars: &BTreeMap<String, String>,
        options: RequestOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (url, headers, payload, missing) = self.resolve_dispatch_inputs(env_vars, cx);
        if url.is_empty() {
            window.push_notification(
                Notification::warning("Enter a request URL before sending.").title("Missing URL"),
                cx,
            );
            self.focus_url(window, cx);
            return;
        }
        if !missing.is_empty() {
            window.push_notification(
                Notification::warning(format!(
                    "Unresolved environment variables: {}",
                    missing.join(", ")
                ))
                .title("Missing variables"),
                cx,
            );
        }

        let method = self.method;
        self.previous_response_body = match &self.response_state {
            ResponseState::Loaded(data) if !data.is_large && !data.is_image => {
                Some(data.display_body(self.response_pretty).to_string())
            }
            _ => self.previous_response_body.clone(),
        };

        self.request_revision += 1;
        let revision = self.request_revision;
        self.response_state = ResponseState::Loading;
        self.response_viewer
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();

        let dispatch_url = url.clone();
        let bg = cx.background_executor().clone();
        let task = cx.spawn_in(window, async move |this, cx| {
            let start = std::time::Instant::now();
            let result =
                http::execute_request(dispatch_url, method, payload, headers, options).await;
            let elapsed_ms = start.elapsed().as_millis();

            match result {
                Ok(resp) => {
                    let content_type = resp
                        .headers
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                        .map(|(_, v)| v.clone());
                    let is_image = content_type
                        .as_deref()
                        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("image/"));
                    let is_large = !is_image
                        && (resp.truncated || resp.raw_bytes.len() > MAX_RESPONSE_DISPLAY_BYTES);

                    let raw_bytes_for_bg = resp.raw_bytes.clone();
                    let (raw_body, formatted_body, is_json) = if is_large || is_image {
                        (None, None, false)
                    } else {
                        bg.spawn(async move {
                            let text = String::from_utf8_lossy(&raw_bytes_for_bg).into_owned();
                            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) {
                                let pretty = serde_json::to_string_pretty(&json).ok();
                                let ok = pretty.is_some();
                                (Some(text), pretty, ok)
                            } else {
                                (Some(text), None, false)
                            }
                        })
                        .await
                    };

                    let _ = this.update_in(cx, |app, window, cx| {
                        if app.request_revision != revision {
                            return;
                        }
                        app.active_request_task = None;
                        app.finish_http_response(
                            resp,
                            elapsed_ms,
                            content_type,
                            raw_body,
                            formatted_body,
                            is_json,
                            is_image,
                            is_large,
                            window,
                            cx,
                        );
                    });
                }
                Err(message) => {
                    let _ = this.update_in(cx, |app, _, cx| {
                        if app.request_revision != revision {
                            return;
                        }
                        app.active_request_task = None;
                        app.response_state = ResponseState::Failed {
                            message,
                            elapsed_ms,
                        };
                        let ts = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|d| d.as_millis() as u64)
                            .unwrap_or(0);
                        cx.emit(RequestSessionEvent::ResponseCompleted {
                            session_id: app.session_id,
                            entry: HistoryEntry::new(ts, ts, method, url, None, elapsed_ms, 0),
                        });
                        cx.notify();
                    });
                }
            }
        });

        self.active_request_task = Some(task);
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_http_response(
        &mut self,
        resp: HttpResponse,
        elapsed_ms: u128,
        content_type: Option<String>,
        raw_body: Option<String>,
        formatted_body: Option<String>,
        is_json: bool,
        is_image: bool,
        is_large: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let preview_image = if is_image {
            decode_preview_image(content_type.as_deref(), &resp.raw_bytes)
        } else {
            None
        };
        let status_code = resp.status_code;
        let size_bytes = resp.size_bytes;
        let sent_url = resp.sent.url.clone();
        let sent_method = resp.sent.method;

        let data = ResponseData::new(
            resp.status_code,
            resp.status_reason,
            elapsed_ms,
            resp.size_bytes,
            resp.headers,
            resp.cookies,
            content_type,
            resp.raw_bytes,
            raw_body,
            formatted_body,
            is_json,
            is_image,
            is_large,
            resp.truncated,
            resp.sent,
        );

        let header_rows: Vec<Vec<SharedString>> = data
            .headers
            .iter()
            .map(|(k, v)| vec![SharedString::from(k.clone()), SharedString::from(v.clone())])
            .collect();
        self.headers_table.update(cx, |t, cx| {
            t.delegate_mut().set_rows(header_rows);
            t.refresh(cx);
        });

        let cookie_rows: Vec<Vec<SharedString>> = data
            .cookies
            .iter()
            .map(|c| {
                vec![
                    SharedString::from(c.name.clone()),
                    SharedString::from(c.value.clone()),
                    SharedString::from(c.attributes.clone()),
                ]
            })
            .collect();
        self.cookies_table.update(cx, |t, cx| {
            t.delegate_mut().set_rows(cookie_rows);
            t.refresh(cx);
        });

        let sent_rows: Vec<Vec<SharedString>> = data
            .sent_request
            .headers
            .iter()
            .map(|(k, v)| vec![SharedString::from(k.clone()), SharedString::from(v.clone())])
            .collect();
        self.sent_headers_table.update(cx, |t, cx| {
            t.delegate_mut().set_rows(sent_rows);
            t.refresh(cx);
        });

        let lang = data.editor_language();
        if !is_large && !is_image {
            let displayed = data.display_body(self.response_pretty).to_string();
            if let Some(prev) = &self.previous_response_body {
                let files = build_diff_files(prev, &displayed);
                self.diff_state = if files.is_empty() {
                    None
                } else {
                    Some(cx.new(|cx| DiffState::new(files, cx)))
                };
            }
            self.response_viewer.update(cx, |state, cx| {
                state.set_value(&displayed, window, cx);
                state.set_highlighter(lang, cx);
            });
        } else {
            self.diff_state = None;
        }

        self.preview_image = preview_image;
        self.response_state = ResponseState::Loaded(Box::new(data));
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        cx.emit(RequestSessionEvent::ResponseCompleted {
            session_id: self.session_id,
            entry: HistoryEntry::new(
                ts,
                ts,
                sent_method,
                sent_url,
                Some(status_code),
                elapsed_ms,
                size_bytes,
            ),
        });
        cx.notify();
    }

    /// Populate response synchronously for unit/UI tests or cached inspection.
    pub fn apply_http_response(
        &mut self,
        resp: HttpResponse,
        elapsed_ms: u128,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let content_type = resp
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .map(|(_, v)| v.clone());
        let is_image = content_type
            .as_deref()
            .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("image/"));
        let is_large =
            !is_image && (resp.truncated || resp.raw_bytes.len() > MAX_RESPONSE_DISPLAY_BYTES);
        let (raw_body, formatted_body, is_json) = if is_large || is_image {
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
        self.finish_http_response(
            resp,
            elapsed_ms,
            content_type,
            raw_body,
            formatted_body,
            is_json,
            is_image,
            is_large,
            window,
            cx,
        );
    }

    pub fn cancel_request(&mut self, cx: &mut Context<Self>) {
        if self.active_request_task.take().is_some() {
            self.request_revision += 1;
            self.response_state = ResponseState::Idle;
            cx.notify();
        }
    }

    pub fn format_body(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.body_editor.read(cx).value().to_string();
        if raw.trim().is_empty() {
            return;
        }
        let bg = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            let formatted = bg
                .spawn(async move {
                    serde_json::from_str::<serde_json::Value>(&raw)
                        .and_then(|v| serde_json::to_string_pretty(&v))
                })
                .await;

            let _ = this.update_in(cx, |session, window, cx| match formatted {
                Ok(pretty) => {
                    session
                        .body_editor
                        .update(cx, |ed, cx| ed.set_value(&pretty, window, cx));
                }
                Err(err) => {
                    window.push_notification(
                        Notification::warning(format!("Body is not valid JSON: {err}"))
                            .title("Format JSON"),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    pub fn copy_as_curl(
        &self,
        env_vars: &BTreeMap<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (url, headers, payload, _) = self.resolve_dispatch_inputs(env_vars, cx);
        let body = payload.preview().unwrap_or_default();
        let command = build_curl_command(self.method, &url, &headers, &body);
        cx.write_to_clipboard(ClipboardItem::new_string(command));
        window.push_notification(
            Notification::success("cURL command copied to clipboard"),
            cx,
        );
    }

    pub fn save_to_folder(
        &mut self,
        folder: Option<PathBuf>,
        has_git_repo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = folder else {
            window.push_notification(
                Notification::info("Choose a folder to store your request files.")
                    .title("No folder open"),
                cx,
            );
            cx.emit(RequestSessionEvent::OpenFolderToSave(self.session_id));
            return;
        };

        let saved = self.to_saved_request(cx);
        let existing = self.selected_path.clone();
        let bg = cx.background_executor().clone();

        cx.spawn_in(window, async move |this, cx| {
            let outcome = bg
                .spawn(async move { storage::save_request_file(&folder, existing.as_deref(), &saved) })
                .await;

            let _ = this.update_in(cx, |session, window, cx| match outcome {
                Ok(path) => {
                    session.selected_path = Some(path.clone());
                    session.is_dirty = false;
                    cx.emit(RequestSessionEvent::DirtyChanged(session.session_id, false));
                    if has_git_repo && session.current_saved_auth(cx).has_literal_secret() {
                        window.push_notification(
                            Notification::warning(
                                "Literal auth credentials were saved inside a Git workspace. Use {{VAR}} placeholders with an untracked .env file before committing.",
                            )
                            .title("Credentials saved in workspace"),
                            cx,
                        );
                    }
                    cx.emit(RequestSessionEvent::Saved(session.session_id, path));
                    cx.notify();
                }
                Err(err) => {
                    window.push_notification(
                        Notification::error(format!("Couldn't save request: {err}"))
                            .title("Save failed"),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    fn toggle_pretty_response(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.response_pretty = !self.response_pretty;
        if let ResponseState::Loaded(data) = &self.response_state
            && !data.is_large
            && !data.is_image
        {
            let text = data.display_body(self.response_pretty).to_string();
            self.response_viewer
                .update(cx, |state, cx| state.set_value(&text, window, cx));
        }
        cx.notify();
    }

    fn save_response_to_file(&self, window: &mut Window, cx: &mut Context<Self>) {
        let ResponseState::Loaded(data) = &self.response_state else {
            return;
        };
        let bytes = data.save_bytes(self.response_pretty);
        let default_name = match data.detected_format() {
            "JSON" => "response.json",
            "HTML" => "response.html",
            "XML" => "response.xml",
            "Image" => "response.png",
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
                if let Err(err) = bg.spawn(async move { std::fs::write(&path, &bytes) }).await {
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

    fn pick_file_for_multipart(
        &mut self,
        row_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let file = rfd::AsyncFileDialog::new()
                .set_title("Select Multipart File")
                .pick_file()
                .await;
            if let Some(file) = file {
                let path_str = file.path().to_string_lossy().to_string();
                let _ = this.update_in(cx, |session, window, cx| {
                    if let Some(row) = session.multipart_rows.iter().find(|r| r.id() == row_id) {
                        row.value_input()
                            .update(cx, |s, cx| s.set_value(&path_str, window, cx));
                        session.mark_dirty(cx);
                    }
                });
            }
        })
        .detach();
    }

    fn pick_binary_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            let file = rfd::AsyncFileDialog::new()
                .set_title("Select Binary Payload File")
                .pick_file()
                .await;
            if let Some(file) = file {
                let path_str = file.path().to_string_lossy().to_string();
                let _ = this.update_in(cx, |session, window, cx| {
                    session
                        .binary_path_input
                        .update(cx, |s, cx| s.set_value(&path_str, window, cx));
                    session.mark_dirty(cx);
                });
            }
        })
        .detach();
    }

    fn render_request_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_loading = matches!(self.response_state, ResponseState::Loading);
        let selected_path = self.selected_path.clone();
        let session_entity = cx.entity();
        let method_dot_color = api_theme::method_color(self.method, cx.theme());

        v_flex()
            .gap_2()
            .px_4()
            .pt_3()
            .pb_3()
            .bg(cx.theme().background)
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.name_input)
                                .id("name-input")
                                .accessibility_id("name-input")
                                .aria_label("Request name")
                                .appearance(false)
                                .small(),
                        ),
                    )
                    .when(self.is_dirty, |this| {
                        this.child(Tag::secondary().outline().small().child("Unsaved"))
                    })
                    .child(
                        Button::new("save-request")
                            .outline()
                            .small()
                            .icon(IconName::File)
                            .label("Save")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_to_folder(
                                    this.selected_path
                                        .as_ref()
                                        .and_then(|p| p.parent().map(Path::to_path_buf)),
                                    false,
                                    window,
                                    cx,
                                );
                            })),
                    )
                    .child(
                        Button::new("request-more-actions")
                            .ghost()
                            .small()
                            .icon(IconName::EllipsisVertical)
                            .tooltip("More request actions")
                            .accessibility_label("More request actions")
                            .dropdown_menu(move |menu, _, _| {
                                let s_curl = session_entity.clone();
                                let s_fmt = session_entity.clone();
                                let mut m = menu
                                    .item(
                                        PopupMenuItem::new("Copy as cURL")
                                            .icon(IconName::SquareTerminal)
                                            .on_click(move |_, window, cx| {
                                                s_curl.update(cx, |this, cx| {
                                                    this.copy_as_curl(&BTreeMap::new(), window, cx);
                                                });
                                            }),
                                    )
                                    .item(
                                        PopupMenuItem::new("Format JSON body")
                                            .icon(IconName::FileText)
                                            .on_click(move |_, window, cx| {
                                                s_fmt.update(cx, |this, cx| {
                                                    this.format_body(window, cx);
                                                });
                                            }),
                                    );
                                if let Some(path) = selected_path.clone() {
                                    let s_del = session_entity.clone();
                                    m = m.separator().item(
                                        PopupMenuItem::new("Delete…")
                                            .icon(IconName::Delete)
                                            .on_click(move |_, _, cx| {
                                                s_del.update(cx, |_, cx| {
                                                    cx.emit(RequestSessionEvent::RequestDelete(
                                                        path.clone(),
                                                    ));
                                                });
                                            }),
                                    );
                                }
                                m
                            }),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .bg(cx.theme().background)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded(cx.theme().radius_lg)
                            .px_1p5()
                            .child(div().size_2().rounded_full().bg(method_dot_color))
                            .child(
                                div().w(rems(7.)).flex_shrink_0().child(
                                    Select::new(&self.method_select)
                                        .id("method-select")
                                        .appearance(false)
                                        .accessibility_label("HTTP method"),
                                ),
                            )
                            .child(Separator::vertical().h_5())
                            .child(div().flex_1().min_w_0().child({
                                let sess_paste = cx.entity();
                                Input::new(&self.url_input)
                                    .id("url-input")
                                    .accessibility_id("url-input")
                                    .aria_label("Request URL")
                                    .appearance(false)
                                    .cleanable(true)
                                    .on_paste(move |clip, window, cx| {
                                        let Some(text) = clip.text() else {
                                            return false;
                                        };
                                        let trimmed = text.trim();
                                        if !trimmed.starts_with("curl ")
                                            && !trimmed.starts_with("curl\n")
                                            && !trimmed.starts_with("curl\t")
                                        {
                                            return false;
                                        }
                                        if let Ok(req) = parse_curl_command(trimmed) {
                                            sess_paste.update(cx, |this, cx| {
                                                this.apply_saved_request(
                                                    &req, None, true, window, cx,
                                                );
                                            });
                                            window.push_notification(
                                                Notification::success(
                                                    "Imported request from pasted cURL command",
                                                ),
                                                cx,
                                            );
                                            true
                                        } else {
                                            false
                                        }
                                    })
                            })),
                    )
                    .when(is_loading, |this| {
                        this.child(
                            Button::new("cancel-request")
                                .outline()
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_request(cx);
                                })),
                        )
                    })
                    .child(
                        Button::new("send")
                            .primary()
                            .icon(IconName::ArrowRight)
                            .label("Send")
                            .loading(is_loading)
                            .disabled(is_loading)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.send_request(
                                    &BTreeMap::new(),
                                    RequestOptions::default(),
                                    window,
                                    cx,
                                );
                            })),
                    ),
            )
    }

    fn render_request_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let param_count = self
            .params
            .iter()
            .filter(|p| p.is_enabled() && !p.key_value(cx).trim().is_empty())
            .count();
        let header_count = self
            .headers
            .iter()
            .filter(|h| h.is_enabled() && !h.key_value(cx).trim().is_empty())
            .count();

        let params_label = if param_count > 0 {
            format!("Params ({param_count})")
        } else {
            "Params".to_string()
        };
        let headers_label = if header_count > 0 {
            format!("Headers ({header_count})")
        } else {
            "Headers".to_string()
        };
        let auth_label = match self.auth_kind {
            AuthKind::None => "Auth",
            AuthKind::Bearer => "Auth (Bearer)",
            AuthKind::Basic => "Auth (Basic)",
            AuthKind::ApiKey => "Auth (API Key)",
        };
        let body_label = if self.body_kind == BodyKind::None {
            "Body".to_string()
        } else {
            format!("Body ({})", self.body_kind.label())
        };

        h_flex()
            .items_center()
            .justify_between()
            .px_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                TabBar::new("request-tabs")
                    .underline()
                    .small()
                    .selected_index(match self.active_tab {
                        RequestTab::Params => 0,
                        RequestTab::Headers => 1,
                        RequestTab::Auth => 2,
                        RequestTab::Body => 3,
                    })
                    .on_click(cx.listener(|this, index, _, cx| {
                        this.active_tab = match index {
                            0 => RequestTab::Params,
                            1 => RequestTab::Headers,
                            2 => RequestTab::Auth,
                            _ => RequestTab::Body,
                        };
                        cx.notify();
                    }))
                    .child(Tab::new().label(params_label))
                    .child(Tab::new().label(headers_label))
                    .child(Tab::new().label(auth_label))
                    .child(Tab::new().label(body_label)),
            )
    }

    fn render_request_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let session = cx.entity();
        div()
            .flex_1()
            .min_h_0()
            .bg(cx.theme().background)
            .child(match self.active_tab {
                RequestTab::Params => {
                    let s1 = session.clone();
                    let s2 = session.clone();
                    let s3 = session.clone();
                    render_kv_editor(
                        &self.params,
                        KvEditorLabels {
                            scroll_id: "params-scroll",
                            prefix: "param",
                            helper: "Enabled query parameters stay synced with the URL bar (supports {{VAR}}).",
                            key_header: "Parameter",
                            add_id: "add-param",
                            add_label: "Add parameter",
                            toggle_aria: "Enable query parameter",
                        },
                        Rc::new(move |id, next, window, cx| {
                            s1.update(cx, |this, cx| {
                                if let Some(row) = this.params.iter_mut().find(|r| r.id() == id) {
                                    row.set_enabled(next);
                                    this.on_params_table_changed(window, cx);
                                    this.mark_dirty(cx);
                                }
                            });
                        }),
                        Rc::new(move |id, window, cx| {
                            s2.update(cx, |this, cx| {
                                if this.params.len() > 1 {
                                    this.params.retain(|r| r.id() != id);
                                    this.kv_subscriptions.retain(|(k, _)| *k != id);
                                    this.on_params_table_changed(window, cx);
                                    this.mark_dirty(cx);
                                }
                            });
                        }),
                        Rc::new(move |window, cx| {
                            s3.update(cx, |this, cx| {
                                let row = this.alloc_kv_row("", "", true, KvRowKind::Param, window, cx);
                                this.params.push(row);
                                this.mark_dirty(cx);
                            });
                        }),
                        cx,
                    )
                }
                RequestTab::Headers => {
                    let s1 = session.clone();
                    let s2 = session.clone();
                    let s3 = session.clone();
                    render_kv_editor(
                        &self.headers,
                        KvEditorLabels {
                            scroll_id: "headers-scroll",
                            prefix: "header",
                            helper: "Enabled headers are included in the outgoing HTTP request (autocomplete supported).",
                            key_header: "Header",
                            add_id: "add-header",
                            add_label: "Add header",
                            toggle_aria: "Enable header",
                        },
                        Rc::new(move |id, next, _, cx| {
                            s1.update(cx, |this, cx| {
                                if let Some(row) = this.headers.iter_mut().find(|r| r.id() == id) {
                                    row.set_enabled(next);
                                    this.mark_dirty(cx);
                                }
                            });
                        }),
                        Rc::new(move |id, _, cx| {
                            s2.update(cx, |this, cx| {
                                if this.headers.len() > 1 {
                                    this.headers.retain(|r| r.id() != id);
                                    this.kv_subscriptions.retain(|(k, _)| *k != id);
                                    this.mark_dirty(cx);
                                }
                            });
                        }),
                        Rc::new(move |window, cx| {
                            s3.update(cx, |this, cx| {
                                let row = this.alloc_kv_row("", "", true, KvRowKind::Header, window, cx);
                                this.headers.push(row);
                                this.mark_dirty(cx);
                            });
                        }),
                        cx,
                    )
                }
                RequestTab::Auth => {
                    let s = session.clone();
                    render_auth_editor(
                        AuthInputs {
                            kind: self.auth_kind,
                            bearer: &self.auth_bearer_input,
                            basic_user: &self.auth_basic_user_input,
                            basic_pass: &self.auth_basic_pass_input,
                            apikey_header: &self.auth_apikey_header_input,
                            apikey_value: &self.auth_apikey_value_input,
                        },
                        Rc::new(move |kind, _, cx| {
                            s.update(cx, |this, cx| {
                                this.auth_kind = kind;
                                this.mark_dirty(cx);
                            });
                        }),
                        cx,
                    )
                }
                RequestTab::Body => render_body_editor(
                    BodyEditorProps {
                        method: self.method,
                        body_kind: self.body_kind,
                        body_kind_select: &self.body_kind_select,
                        body_editor: &self.body_editor,
                        graphql_vars_editor: &self.graphql_vars_editor,
                        form_rows: &self.form_rows,
                        multipart_rows: &self.multipart_rows,
                        binary_path_input: &self.binary_path_input,
                    },
                    BodyEditorHandlers {
                        on_format_json: {
                            let s = session.clone();
                            Rc::new(move |w, cx| s.update(cx, |this, cx| this.format_body(w, cx)))
                        },
                        on_fold_all: {
                            let ed = self.body_editor.clone();
                            Rc::new(move |_, cx| ed.update(cx, |s, cx| s.fold_all(cx)))
                        },
                        on_unfold_all: {
                            let ed = self.body_editor.clone();
                            Rc::new(move |_, cx| ed.update(cx, |s, cx| s.unfold_all(cx)))
                        },
                        on_form_toggle: {
                            let s = session.clone();
                            Rc::new(move |id, next, _, cx| {
                                s.update(cx, |this, cx| {
                                    if let Some(r) = this.form_rows.iter_mut().find(|r| r.id() == id) {
                                        r.set_enabled(next);
                                        this.mark_dirty(cx);
                                    }
                                });
                            })
                        },
                        on_form_remove: {
                            let s = session.clone();
                            Rc::new(move |id, _, cx| {
                                s.update(cx, |this, cx| {
                                    if this.form_rows.len() > 1 {
                                        this.form_rows.retain(|r| r.id() != id);
                                        this.kv_subscriptions.retain(|(k, _)| *k != id);
                                        this.mark_dirty(cx);
                                    }
                                });
                            })
                        },
                        on_form_add: {
                            let s = session.clone();
                            Rc::new(move |w, cx| {
                                s.update(cx, |this, cx| {
                                    let row = this.alloc_kv_row("", "", true, KvRowKind::Form, w, cx);
                                    this.form_rows.push(row);
                                    this.mark_dirty(cx);
                                });
                            })
                        },
                        on_mp_toggle_enabled: {
                            let s = session.clone();
                            Rc::new(move |id, next, _, cx| {
                                s.update(cx, |this, cx| {
                                    if let Some(r) =
                                        this.multipart_rows.iter_mut().find(|r| r.id() == id)
                                    {
                                        r.set_enabled(next);
                                        this.mark_dirty(cx);
                                    }
                                });
                            })
                        },
                        on_mp_toggle_file: {
                            let s = session.clone();
                            Rc::new(move |id, next, _, cx| {
                                s.update(cx, |this, cx| {
                                    if let Some(r) =
                                        this.multipart_rows.iter_mut().find(|r| r.id() == id)
                                    {
                                        r.set_is_file(next);
                                        this.mark_dirty(cx);
                                    }
                                });
                            })
                        },
                        on_mp_pick_file: {
                            let s = session.clone();
                            Rc::new(move |id, w, cx| {
                                s.update(cx, |this, cx| this.pick_file_for_multipart(id, w, cx));
                            })
                        },
                        on_mp_remove: {
                            let s = session.clone();
                            Rc::new(move |id, _, cx| {
                                s.update(cx, |this, cx| {
                                    if this.multipart_rows.len() > 1 {
                                        this.multipart_rows.retain(|r| r.id() != id);
                                        this.kv_subscriptions.retain(|(k, _)| *k != id);
                                        this.mark_dirty(cx);
                                    }
                                });
                            })
                        },
                        on_mp_add: {
                            let s = session.clone();
                            Rc::new(move |w, cx| {
                                s.update(cx, |this, cx| {
                                    let row =
                                        this.alloc_multipart_row("", "", false, true, w, cx);
                                    this.multipart_rows.push(row);
                                    this.mark_dirty(cx);
                                });
                            })
                        },
                        on_binary_pick_file: {
                            let s = session.clone();
                            Rc::new(move |w, cx| {
                                s.update(cx, |this, cx| this.pick_binary_file(w, cx));
                            })
                        },
                    },
                    cx,
                ),
            })
            .into_any_element()
    }
}

impl Render for RequestSession {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rem = window.rem_size();
        let session = cx.entity();

        let request_pane = v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(self.render_request_bar(cx))
            .child(self.render_request_tabs(cx))
            .child(self.render_request_panel(cx));

        let response_pane = render_response_inspector(
            ResponseInspectorProps {
                state: &self.response_state,
                tab: self.response_tab,
                pretty: self.response_pretty,
                viewer: &self.response_viewer,
                headers_table: &self.headers_table,
                cookies_table: &self.cookies_table,
                sent_headers_table: &self.sent_headers_table,
                diff_state: self.diff_state.as_ref(),
                preview_image: self.preview_image.as_ref(),
                shortcut_hints: self.shortcut_hints.clone(),
                action_key_context: self.action_key_context,
            },
            ResponseInspectorHandlers {
                on_select_tab: {
                    let s = session.clone();
                    Rc::new(move |tab, _, cx| {
                        s.update(cx, |this, cx| {
                            this.response_tab = tab;
                            cx.notify();
                        });
                    })
                },
                on_toggle_pretty: {
                    let s = session.clone();
                    Rc::new(move |w, cx| {
                        s.update(cx, |this, cx| this.toggle_pretty_response(w, cx))
                    })
                },
                on_fold_all: {
                    let v = self.response_viewer.clone();
                    Rc::new(move |_, cx| v.update(cx, |s, cx| s.fold_all(cx)))
                },
                on_unfold_all: {
                    let v = self.response_viewer.clone();
                    Rc::new(move |_, cx| v.update(cx, |s, cx| s.unfold_all(cx)))
                },
                on_save_file: {
                    let s = session.clone();
                    Rc::new(move |w, cx| s.update(cx, |this, cx| this.save_response_to_file(w, cx)))
                },
                on_cancel: {
                    let s = session.clone();
                    Rc::new(move |_, cx| s.update(cx, |this, cx| this.cancel_request(cx)))
                },
                on_retry: {
                    let s = session.clone();
                    Rc::new(move |w, cx| {
                        s.update(cx, |this, cx| {
                            this.send_request(&BTreeMap::new(), RequestOptions::default(), w, cx);
                        });
                    })
                },
            },
            window,
            cx,
        );

        match self.split_layout {
            SplitLayout::Horizontal => h_resizable(("session-split-h", self.session_id.0))
                .child(
                    resizable_panel()
                        .size(rems(30.).to_pixels(rem))
                        .size_range(rems(20.).to_pixels(rem)..Pixels::MAX)
                        .child(request_pane),
                )
                .child(
                    resizable_panel()
                        .size_range(rems(18.).to_pixels(rem)..Pixels::MAX)
                        .child(response_pane),
                )
                .into_any_element(),
            SplitLayout::Vertical => v_resizable(("session-split-v", self.session_id.0))
                .child(
                    resizable_panel()
                        .size(rems(22.).to_pixels(rem))
                        .size_range(rems(14.).to_pixels(rem)..Pixels::MAX)
                        .child(request_pane),
                )
                .child(
                    resizable_panel()
                        .size_range(rems(11.).to_pixels(rem)..Pixels::MAX)
                        .child(response_pane),
                )
                .into_any_element(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions, px, size};

    fn open_session(
        cx: &mut TestAppContext,
    ) -> (gpui_kit::AnyWindowHandle, Entity<RequestSession>) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Default::default(),
                        size(px(1080.), px(720.)),
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    cx.new(|cx| {
                        RequestSession::new_blank(
                            SessionId(1),
                            SplitLayout::Horizontal,
                            true,
                            "ApiClient",
                            Vec::new(),
                            window,
                            cx,
                        )
                    })
                },
            )
            .expect("open window")
        })
    }

    #[gpui_kit::test]
    fn two_way_url_and_params_sync_without_feedback_loop(cx: &mut TestAppContext) {
        let (handle, session) = open_session(cx);

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(!session.read(cx).is_dirty());
            assert_eq!(session.read(cx).param_row_count(), 1);

            // Typing query params into URL bar populates Params table rows
            window.click("url-input", cx);
            window.input("https://example.com/items?page=2&q=hi", cx);
        })
        .unwrap();

        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let s = session.read(cx);
            assert!(s.is_dirty());
            assert_eq!(s.param_row_count(), 3); // 2 populated + 1 trailing blank

            // Unchecking row 0 ("page") updates URL bar automatically without loop
            let first_row_id = s.params[0].id();
            window.click(
                gpui_kit::ElementId::Name(format!("param-enabled-{first_row_id}").into()),
                cx,
            );
        })
        .unwrap();

        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(
                session.read(cx).url_value(cx).as_ref(),
                "https://example.com/items?q=hi"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn pasting_curl_into_url_bar_populates_session(cx: &mut TestAppContext) {
        let (handle, session) = open_session(cx);

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            cx.write_to_clipboard(ClipboardItem::new_string(
                "curl -X POST 'https://api.example.com/orders?dry=1' -H 'Authorization: Bearer sec123' --data-raw '{\"qty\":3}'".to_string(),
            ));
            window.click("url-input", cx);
            window.press("secondary-v", cx);
        })
        .unwrap();

        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let s = session.read(cx);
            assert_eq!(s.method(), HttpMethod::Post);
            assert_eq!(s.url_value(cx).as_ref(), "https://api.example.com/orders");
            assert_eq!(s.auth_kind(), AuthKind::Bearer);
            assert_eq!(s.body_kind(), BodyKind::Json);
            assert_eq!(s.param_row_count(), 2);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn dropping_session_cancels_inflight_request_cleanly(cx: &mut TestAppContext) {
        let (handle, session) = open_session(cx);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            session.update(cx, |s, cx| {
                s.url_input.update(cx, |u, cx| {
                    u.set_value("http://127.0.0.1:9/never", window, cx)
                });
                s.send_request(&BTreeMap::new(), RequestOptions::default(), window, cx);
                assert!(matches!(s.response_state(), ResponseState::Loading));
                s.cancel_request(cx);
                assert!(matches!(s.response_state(), ResponseState::Idle));
            });
        })
        .unwrap();
    }
}
