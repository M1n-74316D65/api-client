use crate::git::{FileStatus, GitFileChange};
use gpui_kit::component::empty::{
    Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _,
    accordion::Accordion,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{InputEvent, Textarea, TextareaState},
    scroll::ScrollableElement as _,
    tag::Tag,
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;

/// Semantic events emitted by [`GitPanel`] to its owning view.
pub enum GitPanelEvent {
    StageFile(PathBuf),
    UnstageFile(PathBuf),
    StageAll,
    UnstageAll,
    Commit(String),
    Refresh,
}

/// Sidebar panel displaying staged/unstaged Git changes and commit controls.
pub struct GitPanel {
    has_repo: bool,
    branch: Option<String>,
    changes: Vec<GitFileChange>,
    commit_message: Entity<TextareaState>,
    staged_open: bool,
    unstaged_open: bool,
    is_committing: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<GitPanelEvent> for GitPanel {}

impl GitPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let commit_message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(2, 5)
                .placeholder("Commit message")
        });

        let msg_sub = cx.subscribe(&commit_message, |_this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });

        Self {
            has_repo: false,
            branch: None,
            changes: Vec::new(),
            commit_message,
            staged_open: true,
            unstaged_open: true,
            is_committing: false,
            _subscriptions: vec![msg_sub],
        }
    }

    pub fn set_repo_state(
        &mut self,
        has_repo: bool,
        branch: Option<String>,
        changes: Vec<GitFileChange>,
        cx: &mut Context<Self>,
    ) {
        self.has_repo = has_repo;
        self.branch = branch;
        self.changes = changes;
        self.is_committing = false;
        cx.notify();
    }

    pub fn clear_commit_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_message.update(cx, |state, cx| {
            state.set_value("", window, cx);
        });
        self.is_committing = false;
        cx.notify();
    }

    pub fn set_committing(&mut self, committing: bool, cx: &mut Context<Self>) {
        self.is_committing = committing;
        cx.notify();
    }

    fn status_tag(status: FileStatus) -> Tag {
        match status {
            FileStatus::New => Tag::success().outline().small().child("A"),
            FileStatus::Modified => Tag::warning().outline().small().child("M"),
            FileStatus::Deleted => Tag::danger().outline().small().child("D"),
            FileStatus::Renamed => Tag::info().outline().small().child("R"),
            FileStatus::Typechange => Tag::secondary().outline().small().child("T"),
            FileStatus::Unknown => Tag::secondary().outline().small().child("?"),
        }
    }

    fn render_file_row(&self, change: &GitFileChange, cx: &mut Context<Self>) -> AnyElement {
        let path_for_action = change.path.clone();
        let path_key: SharedString = change.path.to_string_lossy().into_owned().into();
        let display_name = change
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToString::to_string)
            .unwrap_or_else(|| path_key.to_string());
        let parent_hint = change
            .path
            .parent()
            .and_then(|p| p.to_str())
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);

        let is_staged = change.is_staged;
        let row_id = ElementId::Name(
            format!(
                "{}-{}",
                if is_staged {
                    "git-staged-row"
                } else {
                    "git-unstaged-row"
                },
                path_key
            )
            .into(),
        );
        let btn_id = ElementId::Name(
            format!(
                "{}-{}",
                if is_staged {
                    "git-unstage-btn"
                } else {
                    "git-stage-btn"
                },
                path_key
            )
            .into(),
        );

        h_flex()
            .id(row_id)
            .w_full()
            .min_w_0()
            .items_center()
            .gap_2()
            .px_2()
            .py_1()
            .rounded(cx.theme().radius)
            .hover(|s| s.bg(cx.theme().list_hover))
            .child(Self::status_tag(change.status))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().sidebar_foreground)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(display_name),
                    )
                    .when_some(parent_hint, |this, parent| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(parent),
                        )
                    }),
            )
            .child(
                Button::new(btn_id)
                    .ghost()
                    .xsmall()
                    .icon(if is_staged {
                        IconName::Minus
                    } else {
                        IconName::Plus
                    })
                    .tooltip(if is_staged {
                        "Unstage file"
                    } else {
                        "Stage file"
                    })
                    .accessibility_label(if is_staged {
                        "Unstage file"
                    } else {
                        "Stage file"
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if is_staged {
                            cx.emit(GitPanelEvent::UnstageFile(path_for_action.clone()));
                        } else {
                            cx.emit(GitPanelEvent::StageFile(path_for_action.clone()));
                        }
                    })),
            )
            .into_any_element()
    }
}

impl Render for GitPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.has_repo {
            return div()
                .id("git-panel-empty")
                .size_full()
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
                                    .child(Icon::new(IconName::Github)),
                            )
                            .title(EmptyTitle::new().child("No Git repository"))
                            .description(
                                EmptyDescription::new().child(
                                    "Open a folder inside a Git repository to track changes.",
                                ),
                            ),
                    ),
                )
                .into_any_element();
        }

        let staged: Vec<GitFileChange> = self
            .changes
            .iter()
            .filter(|c| c.is_staged)
            .cloned()
            .collect();
        let unstaged: Vec<GitFileChange> = self
            .changes
            .iter()
            .filter(|c| !c.is_staged)
            .cloned()
            .collect();

        let staged_count = staged.len();
        let unstaged_count = unstaged.len();
        let mut staged_rows = Vec::with_capacity(staged_count);
        for change in &staged {
            staged_rows.push(self.render_file_row(change, cx));
        }
        let mut unstaged_rows = Vec::with_capacity(unstaged_count);
        for change in &unstaged {
            unstaged_rows.push(self.render_file_row(change, cx));
        }
        let commit_text = self.commit_message.read(cx).value();
        let can_commit = staged_count > 0 && !commit_text.trim().is_empty() && !self.is_committing;
        let branch_label = self.branch.clone().unwrap_or_else(|| "HEAD".to_string());

        v_flex()
            .id("git-panel")
            .size_full()
            .min_h_0()
            .bg(cx.theme().sidebar)
            // Branch & refresh sub-header
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().sidebar_border)
                    .child(
                        h_flex()
                            .min_w_0()
                            .flex_1()
                            .items_center()
                            .gap_1p5()
                            .child(
                                Icon::new(IconName::Github)
                                    .xsmall()
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(cx.theme().sidebar_foreground)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(branch_label),
                            ),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .when(unstaged_count > 0, |this| {
                                this.child(
                                    Button::new("git-stage-all")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Plus)
                                        .tooltip("Stage all changes")
                                        .accessibility_label("Stage all changes")
                                        .on_click(cx.listener(|_, _, _, cx| {
                                            cx.emit(GitPanelEvent::StageAll);
                                        })),
                                )
                            })
                            .when(staged_count > 0, |this| {
                                this.child(
                                    Button::new("git-unstage-all")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Minus)
                                        .tooltip("Unstage all changes")
                                        .accessibility_label("Unstage all changes")
                                        .on_click(cx.listener(|_, _, _, cx| {
                                            cx.emit(GitPanelEvent::UnstageAll);
                                        })),
                                )
                            })
                            .child(
                                Button::new("git-refresh")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::RefreshCw)
                                    .tooltip("Refresh Git status")
                                    .accessibility_label("Refresh Git status")
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        cx.emit(GitPanelEvent::Refresh);
                                    })),
                            ),
                    ),
            )
            // Scrollable changes list
            .child(
                div()
                    .id("git-changes-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .p_2()
                    .child(
                        Accordion::new("git-accordion")
                            .multiple(true)
                            .small()
                            .on_toggle_click(cx.listener(|this, open_indices: &[usize], _, cx| {
                                this.staged_open = open_indices.contains(&0);
                                this.unstaged_open = open_indices.contains(&1);
                                cx.notify();
                            }))
                            .item(|item| {
                                item.open(self.staged_open)
                                    .title(format!("Staged ({staged_count})"))
                                    .child(if staged.is_empty() {
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .px_2()
                                            .py_1()
                                            .child("No staged changes")
                                            .into_any_element()
                                    } else {
                                        v_flex().gap_0p5().children(staged_rows).into_any_element()
                                    })
                            })
                            .item(|item| {
                                item.open(self.unstaged_open)
                                    .title(format!("Changes ({unstaged_count})"))
                                    .child(if unstaged.is_empty() {
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .px_2()
                                            .py_1()
                                            .child("Working tree clean")
                                            .into_any_element()
                                    } else {
                                        v_flex()
                                            .gap_0p5()
                                            .children(unstaged_rows)
                                            .into_any_element()
                                    })
                            }),
                    ),
            )
            // Commit footer
            .child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .border_t_1()
                    .border_color(cx.theme().sidebar_border)
                    .child(
                        Textarea::new(&self.commit_message)
                            .accessibility_id("git-commit-message")
                            .aria_label("Commit message"),
                    )
                    .child(
                        Button::new("git-commit")
                            .primary()
                            .small()
                            .icon(IconName::Check)
                            .label("Commit")
                            .w_full()
                            .loading(self.is_committing)
                            .disabled(!can_commit)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let msg = this.commit_message.read(cx).value().to_string();
                                if !msg.trim().is_empty() {
                                    this.is_committing = true;
                                    cx.emit(GitPanelEvent::Commit(msg));
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .into_any_element()
    }
}
