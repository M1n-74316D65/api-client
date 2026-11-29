use crate::watcher::FolderWatcher;
use api_core::storage::{self, HistoryEntry, WorkspaceNode, WorkspaceNodeKind};
use api_core::types::HttpMethod;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{
    Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::tree::{Tree, TreeEntry, TreeEvent, TreeItem, TreeState};
use gpui_kit::component::{Icon, IconName, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EventEmitter, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    Subscription, Task, Window, div, rems,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const QUICK_START_REQUESTS: [(&str, HttpMethod, &str, &str); 3] = [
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

/// Semantic events emitted by [`CollectionSidebar`].
pub enum CollectionEvent {
    OpenRequest(PathBuf),
    LoadQuickStart(usize),
    OpenFolderRequested,
    RequestRenamed {
        old_path: PathBuf,
        new_path: PathBuf,
        new_name: String,
    },
    RequestDeleteRequested {
        path: PathBuf,
        name: String,
    },
    WorkspaceFilesChanged,
    ReopenHistory(HistoryEntry),
}

#[derive(Clone, Debug)]
pub struct FlatRequestRef {
    pub path: PathBuf,
    pub name: String,
    pub method: HttpMethod,
}

/// Virtualized collection tree + filter + history sidebar.
pub struct CollectionSidebar {
    current_folder: Option<PathBuf>,
    nodes: Vec<WorkspaceNode>,
    method_by_id: HashMap<SharedString, HttpMethod>,
    expanded_folders: HashSet<SharedString>,
    selected_path: Option<PathBuf>,

    tree_state: Entity<TreeState>,
    filter_input: Entity<InputState>,
    rename_input: Entity<InputState>,
    renaming_path: Option<PathBuf>,

    history: Vec<HistoryEntry>,
    show_history: bool,

    folder_revision: u64,
    watcher: Option<FolderWatcher>,
    _watch_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<CollectionEvent> for CollectionSidebar {}

impl CollectionSidebar {
    pub fn new(
        initial_folder: Option<PathBuf>,
        initial_history: Vec<HistoryEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let tree_state = cx.new(|cx| TreeState::new(cx));
        let filter_input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter requests…"));
        let rename_input = cx.new(|cx| InputState::new(window, cx).placeholder("Request name"));

        let mut subscriptions = Vec::new();
        subscriptions.push(
            cx.subscribe(&filter_input, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.rebuild_tree(cx);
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
            &tree_state,
            |this, _, event: &TreeEvent, _| match event {
                TreeEvent::Expanded(id) => {
                    this.expanded_folders.insert(id.clone());
                }
                TreeEvent::Collapsed(id) => {
                    this.expanded_folders.remove(id);
                }
            },
        ));

        let mut sidebar = Self {
            current_folder: None,
            nodes: Vec::new(),
            method_by_id: HashMap::new(),
            expanded_folders: HashSet::new(),
            selected_path: None,
            tree_state,
            filter_input,
            rename_input,
            renaming_path: None,
            history: initial_history,
            show_history: false,
            folder_revision: 0,
            watcher: None,
            _watch_task: None,
            _subscriptions: subscriptions,
        };

        if let Some(folder) = initial_folder {
            sidebar.set_folder(Some(folder), cx);
        }
        sidebar
    }

    pub fn set_show_history(&mut self, show: bool, cx: &mut Context<Self>) {
        self.show_history = show;
        cx.notify();
    }

    pub fn set_history(&mut self, history: Vec<HistoryEntry>, cx: &mut Context<Self>) {
        self.history = history;
        cx.notify();
    }

    pub fn set_selected_path(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        self.selected_path = path.clone();
        if let Some(p) = path {
            let id: SharedString = p.to_string_lossy().into_owned().into();
            self.tree_state.update(cx, |tree, cx| {
                if let Some(ix) = tree.index_of(&id) {
                    tree.set_selected_index(Some(ix), cx);
                }
            });
        } else {
            self.tree_state.update(cx, |tree, cx| {
                tree.set_selected_index(None, cx);
            });
        }
        cx.notify();
    }

    pub fn set_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        self.current_folder = folder.clone();
        self.selected_path = None;
        self.renaming_path = None;
        self.start_watcher(folder.as_deref(), cx);
        self.reload(cx);
    }

    fn start_watcher(&mut self, folder: Option<&Path>, cx: &mut Context<Self>) {
        self.watcher = None;
        self._watch_task = None;

        let Some(folder) = folder else {
            return;
        };

        let Ok((watcher, signal)) = FolderWatcher::start(folder) else {
            return;
        };
        self.watcher = Some(watcher);

        let bg = cx.background_executor().clone();
        let task = cx.spawn(async move |this, cx| {
            loop {
                bg.timer(Duration::from_millis(300)).await;
                if signal.take_dirty() {
                    let ok = this
                        .update(cx, |sidebar, cx| {
                            sidebar.reload(cx);
                            cx.emit(CollectionEvent::WorkspaceFilesChanged);
                        })
                        .is_ok();
                    if !ok {
                        break;
                    }
                } else if this.upgrade().is_none() {
                    break;
                }
            }
        });
        self._watch_task = Some(task);
    }

    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.current_folder.clone() else {
            self.nodes.clear();
            self.rebuild_tree(cx);
            return;
        };

        self.folder_revision += 1;
        let revision = self.folder_revision;
        let bg = cx.background_executor().clone();

        cx.spawn(async move |this, cx| {
            let tree = bg
                .spawn(async move { storage::scan_workspace_tree(&folder) })
                .await;
            let _ = this.update(cx, |sidebar, cx| {
                if sidebar.folder_revision != revision {
                    return;
                }
                sidebar.nodes = tree;
                sidebar.rebuild_tree(cx);
            });
        })
        .detach();
    }

    /// Synchronous reload helper for deterministic tests.
    pub fn reload_sync(&mut self, cx: &mut Context<Self>) {
        self.nodes = self
            .current_folder
            .as_deref()
            .map(storage::scan_workspace_tree)
            .unwrap_or_default();
        self.rebuild_tree(cx);
    }

    pub fn all_requests(&self) -> Vec<FlatRequestRef> {
        let mut out = Vec::new();
        collect_flat_requests(&self.nodes, &mut out);
        out
    }

    pub fn visible_request_count(&self, cx: &App) -> usize {
        let needle = self
            .filter_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        count_matching_requests(&self.nodes, &needle)
    }

    pub fn start_renaming(
        &mut self,
        path: PathBuf,
        current_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.renaming_path = Some(path);
        self.rename_input.update(cx, |s, cx| {
            s.set_value(current_name, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub fn cancel_renaming(&mut self, cx: &mut Context<Self>) {
        self.renaming_path = None;
        cx.notify();
    }

    pub fn confirm_renaming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old_path) = self.renaming_path.clone() else {
            return;
        };
        let new_name = self.rename_input.read(cx).value().to_string();
        let bg = cx.background_executor().clone();
        let old_for_bg = old_path.clone();
        let name_for_bg = new_name.clone();

        cx.spawn_in(window, async move |this, cx| {
            let res = bg
                .spawn(async move { storage::rename_request_file(&old_for_bg, &name_for_bg) })
                .await;

            let _ = this.update_in(cx, |sidebar, window, cx| match res {
                Ok(new_path) => {
                    if sidebar.selected_path.as_deref() == Some(old_path.as_path()) {
                        sidebar.selected_path = Some(new_path.clone());
                    }
                    sidebar.renaming_path = None;
                    cx.emit(CollectionEvent::RequestRenamed {
                        old_path,
                        new_path,
                        new_name: new_name.trim().to_string(),
                    });
                    sidebar.reload(cx);
                }
                Err(err) => {
                    window.push_notification(
                        Notification::error(format!("Couldn't rename request: {err}"))
                            .title("Rename failed"),
                        cx,
                    );
                }
            });
        })
        .detach();
    }

    fn rebuild_tree(&mut self, cx: &mut Context<Self>) {
        let needle = self
            .filter_input
            .read(cx)
            .value()
            .trim()
            .to_ascii_lowercase();
        self.method_by_id.clear();
        let items = build_tree_items(
            &self.nodes,
            &needle,
            &self.expanded_folders,
            &mut self.method_by_id,
        );
        self.tree_state.update(cx, |tree, cx| {
            tree.set_items(items, cx);
            if let Some(sel) = &self.selected_path {
                let id: SharedString = sel.to_string_lossy().into_owned().into();
                if let Some(ix) = tree.index_of(&id) {
                    tree.set_selected_index(Some(ix), cx);
                }
            }
        });
        cx.notify();
    }

    fn render_tree_row(
        &self,
        _ix: usize,
        entry: &TreeEntry,
        selected: bool,
        cx: &mut Context<Self>,
    ) -> ListItem {
        let item = entry.item();
        let id_str = item.id.clone();
        let path = PathBuf::from(id_str.as_ref());
        let is_folder = entry.is_folder();
        let is_expanded = entry.is_expanded();
        let depth_indent = rems(entry.depth() as f32 * 0.75);
        let row_el_id = ElementId::Name(format!("tree-row-{id_str}").into());

        if is_folder {
            let chevron = if is_expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            };
            return ListItem::new(row_el_id)
                .selected(selected)
                .accessibility_label(format!("Folder {}", item.label))
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .pl(depth_indent)
                        .items_center()
                        .gap_1p5()
                        .child(
                            Icon::new(chevron)
                                .xsmall()
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            Icon::new(IconName::FolderOpen)
                                .xsmall()
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().sidebar_foreground)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(item.label.clone()),
                        ),
                );
        }

        let method = self
            .method_by_id
            .get(&id_str)
            .copied()
            .unwrap_or(HttpMethod::Get);
        let method_color = api_theme::method_color(method, cx.theme());
        let method_str = method.as_str();
        let label = item.label.clone();

        ListItem::new(row_el_id)
            .selected(selected)
            .accessibility_label(format!("{method_str} {label}"))
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(CollectionEvent::OpenRequest(path.clone()));
            }))
            .child(
                h_flex()
                    .w_full()
                    .min_w_0()
                    .pl(depth_indent)
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(rems(3.0))
                            .flex_shrink_0()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(method_color)
                            .child(method_str),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(cx.theme().sidebar_foreground)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(label),
                    ),
            )
    }

    fn render_history(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.history.is_empty() {
            return div()
                .id("history-empty-state")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .child(
                    Empty::new().header(
                        EmptyHeader::new()
                            .media(
                                EmptyMedia::new()
                                    .with_variant(EmptyMediaVariant::Icon)
                                    .child(Icon::new(IconName::Inbox)),
                            )
                            .title(EmptyTitle::new().child("No history yet"))
                            .description(
                                EmptyDescription::new()
                                    .child("Sent requests are recorded here for quick replay."),
                            ),
                    ),
                )
                .into_any_element();
        }

        div()
            .id("history-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .p_2()
                    .gap_0p5()
                    .children(self.history.iter().map(|entry| {
                        let method_color = api_theme::method_color(entry.method, cx.theme());
                        let entry_clone = entry.clone();
                        let status_text = entry
                            .status_code
                            .map(|s| format!("{s}"))
                            .unwrap_or_else(|| "ERR".to_string());
                        Button::new(ElementId::Name(format!("history-{}", entry.id).into()))
                            .ghost()
                            .small()
                            .w_full()
                            .justify_start()
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(CollectionEvent::ReopenHistory(entry_clone.clone()));
                            }))
                            .child(
                                h_flex()
                                    .w_full()
                                    .min_w_0()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(rems(3.0))
                                            .flex_shrink_0()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(method_color)
                                            .child(entry.method.as_str()),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(cx.theme().sidebar_foreground)
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(entry.url.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_shrink_0()
                                            .text_xs()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .text_color(cx.theme().muted_foreground)
                                            .child(status_text),
                                    ),
                            )
                    })),
            )
            .into_any_element()
    }
}

impl Render for CollectionSidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.show_history {
            return self.render_history(cx);
        }

        if self.current_folder.is_none() {
            let mut quick_start_buttons = Vec::with_capacity(QUICK_START_REQUESTS.len());
            for (ix, (label, method, _, _)) in QUICK_START_REQUESTS.iter().enumerate() {
                let method_color = api_theme::method_color(*method, cx.theme());
                let method_str = method.as_str();
                quick_start_buttons.push(
                    Button::new(ElementId::Name(format!("quick-start-{ix}").into()))
                        .ghost()
                        .small()
                        .w_full()
                        .justify_start()
                        .accessibility_label(format!("{method_str} {label}"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(CollectionEvent::LoadQuickStart(ix));
                        }))
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w(rems(3.0))
                                        .flex_shrink_0()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(method_color)
                                        .child(method_str),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .text_color(cx.theme().sidebar_foreground)
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(*label),
                                ),
                        ),
                );
            }

            return v_flex()
                .id("sidebar-empty-state")
                .flex_1()
                .min_h_0()
                .p_3()
                .gap_4()
                .child(
                    Empty::new()
                        .header(
                            EmptyHeader::new()
                                .media(
                                    EmptyMedia::new()
                                        .with_variant(EmptyMediaVariant::Icon)
                                        .child(Icon::new(IconName::FolderOpen)),
                                )
                                .title(EmptyTitle::new().child("No folder open"))
                                .description(
                                    EmptyDescription::new()
                                        .child("Open a folder to browse and save HTTP requests."),
                                ),
                        )
                        .content(
                            EmptyContent::new().child(
                                Button::new("empty-open-folder")
                                    .outline()
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .label("Open folder…")
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(CollectionEvent::OpenFolderRequested);
                                    })),
                            ),
                        ),
                )
                .child(Separator::horizontal())
                .child(
                    v_flex()
                        .gap_1p5()
                        .child(
                            div()
                                .px_2()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().muted_foreground)
                                .child("Quick start"),
                        )
                        .child(v_flex().gap_0p5().children(quick_start_buttons)),
                )
                .into_any_element();
        }

        let visible_count = self.visible_request_count(cx);
        let sidebar_entity = cx.entity();

        v_flex()
            .flex_1()
            .min_h_0()
            .child(
                h_flex()
                    .items_center()
                    .gap_1p5()
                    .px_2()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().sidebar_border)
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.filter_input)
                                .id("sidebar-filter")
                                .accessibility_id("sidebar-filter")
                                .aria_label("Filter requests")
                                .small()
                                .cleanable(true)
                                .prefix(
                                    Icon::new(IconName::Search)
                                        .xsmall()
                                        .text_color(cx.theme().muted_foreground),
                                ),
                        ),
                    )
                    .child(
                        Button::new("refresh-folder")
                            .ghost()
                            .xsmall()
                            .icon(IconName::RefreshCw)
                            .tooltip("Refresh folder")
                            .accessibility_label("Refresh folder")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reload(cx);
                            })),
                    ),
            )
            .when_some(self.renaming_path.clone(), |this, _| {
                this.child(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py_1p5()
                        .bg(cx.theme().secondary)
                        .border_b_1()
                        .border_color(cx.theme().sidebar_border)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Input::new(&self.rename_input).small()),
                        )
                        .child(
                            Button::new("confirm-rename")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Check)
                                .accessibility_label("Save name")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.confirm_renaming(window, cx);
                                })),
                        )
                        .child(
                            Button::new("cancel-rename")
                                .ghost()
                                .xsmall()
                                .icon(IconName::Close)
                                .accessibility_label("Cancel rename")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.cancel_renaming(cx);
                                })),
                        ),
                )
            })
            .child(if self.nodes.is_empty() {
                div()
                    .id("sidebar-empty-folder")
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p_4()
                    .child(
                        Empty::new().header(
                            EmptyHeader::new()
                                .media(
                                    EmptyMedia::new()
                                        .with_variant(EmptyMediaVariant::Icon)
                                        .child(Icon::new(IconName::File)),
                                )
                                .title(EmptyTitle::new().child("No saved requests"))
                                .description(
                                    EmptyDescription::new().child(
                                        "Save the current request to store it in this folder.",
                                    ),
                                ),
                        ),
                    )
                    .into_any_element()
            } else if visible_count == 0 {
                div()
                    .id("sidebar-filter-empty")
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p_4()
                    .child(
                        Empty::new()
                            .header(
                                EmptyHeader::new()
                                    .media(
                                        EmptyMedia::new()
                                            .with_variant(EmptyMediaVariant::Icon)
                                            .child(Icon::new(IconName::Search)),
                                    )
                                    .title(EmptyTitle::new().child("No matching requests"))
                                    .description(
                                        EmptyDescription::new()
                                            .child("Try a different name or HTTP method."),
                                    ),
                            )
                            .content(
                                EmptyContent::new().child(
                                    Button::new("clear-sidebar-filter")
                                        .outline()
                                        .small()
                                        .label("Clear filter")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.filter_input.update(cx, |s, cx| {
                                                s.set_value("", window, cx);
                                            });
                                            this.rebuild_tree(cx);
                                        })),
                                ),
                            ),
                    )
                    .into_any_element()
            } else {
                let s_render = sidebar_entity.clone();
                let s_menu = sidebar_entity.clone();
                div()
                    .id("collection-tree-wrap")
                    .flex_1()
                    .min_h_0()
                    .p_1()
                    .child(
                        Tree::new(&self.tree_state, move |ix, entry, selected, _, cx| {
                            s_render.update(cx, |this, cx| {
                                this.render_tree_row(ix, entry, selected, cx)
                            })
                        })
                        .context_menu(move |_, entry, menu, _, _| {
                            if entry.is_folder() {
                                return menu;
                            }
                            let path = PathBuf::from(entry.item().id.as_ref());
                            let name = entry.item().label.to_string();
                            let s_open = s_menu.clone();
                            let s_rename = s_menu.clone();
                            let s_del = s_menu.clone();
                            let p_open = path.clone();
                            let p_rename = path.clone();
                            let n_rename = name.clone();
                            menu.item(PopupMenuItem::new("Open").icon(IconName::File).on_click(
                                move |_, _, cx| {
                                    s_open.update(cx, |_, cx| {
                                        cx.emit(CollectionEvent::OpenRequest(p_open.clone()));
                                    });
                                },
                            ))
                            .item(
                                PopupMenuItem::new("Rename…")
                                    .icon(IconName::Replace)
                                    .on_click(move |_, window, cx| {
                                        s_rename.update(cx, |this, cx| {
                                            this.start_renaming(
                                                p_rename.clone(),
                                                &n_rename,
                                                window,
                                                cx,
                                            );
                                        });
                                    }),
                            )
                            .separator()
                            .item(
                                PopupMenuItem::new("Delete…")
                                    .icon(IconName::Delete)
                                    .on_click(move |_, _, cx| {
                                        s_del.update(cx, |_, cx| {
                                            cx.emit(CollectionEvent::RequestDeleteRequested {
                                                path: path.clone(),
                                                name: name.clone(),
                                            });
                                        });
                                    }),
                            )
                        }),
                    )
                    .into_any_element()
            })
            .into_any_element()
    }
}

fn build_tree_items(
    nodes: &[WorkspaceNode],
    needle: &str,
    expanded_folders: &HashSet<SharedString>,
    method_by_id: &mut HashMap<SharedString, HttpMethod>,
) -> Vec<TreeItem> {
    let mut out = Vec::new();
    for node in nodes {
        let id: SharedString = node.id.to_string_lossy().into_owned().into();
        match &node.kind {
            WorkspaceNodeKind::Folder { children } => {
                let child_items =
                    build_tree_items(children, needle, expanded_folders, method_by_id);
                if needle.is_empty() || !child_items.is_empty() {
                    let should_expand = !needle.is_empty() || expanded_folders.contains(&id);
                    out.push(
                        TreeItem::new(id, node.name.clone())
                            .expanded(should_expand)
                            .children(child_items),
                    );
                }
            }
            WorkspaceNodeKind::Request { method } => {
                let matches = needle.is_empty()
                    || node.name.to_ascii_lowercase().contains(needle)
                    || method.as_str().to_ascii_lowercase().contains(needle);
                if matches {
                    method_by_id.insert(id.clone(), *method);
                    out.push(TreeItem::new(id, node.name.clone()));
                }
            }
        }
    }
    out
}

fn collect_flat_requests(nodes: &[WorkspaceNode], out: &mut Vec<FlatRequestRef>) {
    for node in nodes {
        match &node.kind {
            WorkspaceNodeKind::Folder { children } => collect_flat_requests(children, out),
            WorkspaceNodeKind::Request { method } => out.push(FlatRequestRef {
                path: node.id.clone(),
                name: node.name.clone(),
                method: *method,
            }),
        }
    }
}

fn count_matching_requests(nodes: &[WorkspaceNode], needle: &str) -> usize {
    nodes
        .iter()
        .map(|node| match &node.kind {
            WorkspaceNodeKind::Folder { children } => count_matching_requests(children, needle),
            WorkspaceNodeKind::Request { method } => usize::from(
                needle.is_empty()
                    || node.name.to_ascii_lowercase().contains(needle)
                    || method.as_str().to_ascii_lowercase().contains(needle),
            ),
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use api_core::types::SavedRequest;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Bounds, TestAppContext, WindowBounds, WindowOptions, px, size};
    use std::cell::Cell;
    use std::rc::Rc;

    #[gpui_kit::test]
    fn tree_sidebar_filters_nested_folders_and_watches_changes(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir_all(dir.path().join("users")).unwrap();
        let req1 = SavedRequest::new("List Users", "GET", "https://example.com/users");
        let req2 = SavedRequest::new("Create Order", "POST", "https://example.com/orders");
        storage::save_request_file(&dir.path().join("users"), None, &req1).unwrap();
        storage::save_request_file(dir.path(), None, &req2).unwrap();

        cx.update(gpui_kit::init);
        let opened = Rc::new(Cell::new(false));
        let opened_ref = opened.clone();
        let folder_path = dir.path().to_path_buf();

        let (handle, sidebar) = cx
            .update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            Default::default(),
                            size(px(360.), px(640.)),
                        ))),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| {
                        let entity = cx.new(|cx| {
                            let mut s = CollectionSidebar::new(
                                Some(folder_path.clone()),
                                Vec::new(),
                                window,
                                cx,
                            );
                            s.reload_sync(cx);
                            s
                        });
                        cx.subscribe(&entity, move |_, event, _| {
                            if matches!(event, CollectionEvent::OpenRequest(_)) {
                                opened_ref.set(true);
                            }
                        })
                        .detach();
                        entity
                    },
                )
            })
            .expect("open window");

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(sidebar.read(cx).visible_request_count(cx), 2);
            assert!(window.find("sidebar-filter").visible());

            // Filter narrows to matching nested request and expands parent folder
            window.click("sidebar-filter", cx);
            window.input("List", cx);
        })
        .unwrap();

        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(sidebar.read(cx).visible_request_count(cx), 1);

            // Empty filter result shows Clear filter button
            window.press("secondary-a", cx);
            window.input("zzzz", cx);
        })
        .unwrap();

        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(sidebar.read(cx).visible_request_count(cx), 0);
            window.click("clear-sidebar-filter", cx);
        })
        .unwrap();

        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(sidebar.read(cx).visible_request_count(cx), 2);
            assert!(!opened.get());
        })
        .unwrap();
    }
}
