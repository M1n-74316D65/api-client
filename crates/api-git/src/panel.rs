use api_core::git::{FileStatus, GitFileChange};
use gpui_kit::component::accordion::Accordion;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::empty::{
    Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{
    Disableable as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AppContext as _, Context, ElementId, Entity, EventEmitter, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Subscription, Window, div,
};
use std::path::PathBuf;

/// Semantic events emitted by [`GitPanel`] to its owning shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitPanelEvent {
    StageFile(PathBuf),
    UnstageFile(PathBuf),
    StageAll,
    UnstageAll,
    DiscardFile(PathBuf),
    Commit(String),
    SwitchBranch(String),
    OpenDiff { path: PathBuf, staged: bool },
    Refresh,
}

/// Sidebar panel displaying staged/unstaged Git changes, branch switcher, diff triggers, and commit controls.
pub struct GitPanel {
    has_repo: bool,
    branch: Option<String>,
    branches: Vec<String>,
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

        let msg_sub = cx.subscribe(&commit_message, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });

        Self {
            has_repo: false,
            branch: None,
            branches: Vec::new(),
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
        branches: Vec<String>,
        changes: Vec<GitFileChange>,
        cx: &mut Context<Self>,
    ) {
        self.has_repo = has_repo;
        self.branch = branch;
        self.branches = branches;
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

    fn confirm_discard_file(&self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let panel_entity = cx.entity();
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();

        window.open_alert_dialog(cx, move |alert, _, _| {
            let panel = panel_entity.clone();
            let path_for_ok = path.clone();
            alert
                .confirm()
                .title(format!("Discard changes to \"{file_name}\"?"))
                .description("This restores the file to its last committed or staged state.")
                .ok_text("Discard changes")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    panel.update(cx, |_, cx| {
                        cx.emit(GitPanelEvent::DiscardFile(path_for_ok.clone()));
                    });
                    true
                })
        });
    }

    fn render_file_row(&self, change: &GitFileChange, cx: &mut Context<Self>) -> AnyElement {
        let path_for_diff = change.path.clone();
        let path_for_stage = change.path.clone();
        let path_for_discard = change.path.clone();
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
        let open_id = ElementId::Name(
            format!(
                "{}-open-{}",
                if is_staged {
                    "git-staged"
                } else {
                    "git-unstaged"
                },
                path_key
            )
            .into(),
        );
        let stage_btn_id = ElementId::Name(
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
        let discard_btn_id = ElementId::Name(format!("git-discard-btn-{path_key}").into());

        h_flex()
            .id(ElementId::Name(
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
            ))
            .w_full()
            .min_w_0()
            .items_center()
            .gap_1p5()
            .px_1()
            .py_0p5()
            .rounded(cx.theme().radius)
            .hover(|s| s.bg(cx.theme().list_hover))
            .child(
                Button::new(open_id)
                    .ghost()
                    .xsmall()
                    .flex_1()
                    .min_w_0()
                    .justify_start()
                    .accessibility_label(format!("Inspect diff for {display_name}"))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(GitPanelEvent::OpenDiff {
                            path: path_for_diff.clone(),
                            staged: is_staged,
                        });
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .items_center()
                            .gap_2()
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
                            ),
                    ),
            )
            .when(!is_staged, |this| {
                this.child(
                    Button::new(discard_btn_id)
                        .ghost()
                        .xsmall()
                        .icon(IconName::Delete)
                        .tooltip("Discard changes…")
                        .accessibility_label("Discard changes")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.confirm_discard_file(path_for_discard.clone(), window, cx);
                        })),
                )
            })
            .child(
                Button::new(stage_btn_id)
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
                            cx.emit(GitPanelEvent::UnstageFile(path_for_stage.clone()));
                        } else {
                            cx.emit(GitPanelEvent::StageFile(path_for_stage.clone()));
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
        let staged_rows: Vec<AnyElement> =
            staged.iter().map(|c| self.render_file_row(c, cx)).collect();
        let unstaged_rows: Vec<AnyElement> = unstaged
            .iter()
            .map(|c| self.render_file_row(c, cx))
            .collect();
        let commit_text = self.commit_message.read(cx).value();
        let can_commit = staged_count > 0 && !commit_text.trim().is_empty() && !self.is_committing;
        let branch_label = self.branch.clone().unwrap_or_else(|| "HEAD".to_string());
        let branches = self.branches.clone();
        let current_branch = self.branch.clone();
        let panel_entity = cx.entity();

        v_flex()
            .id("git-panel")
            .size_full()
            .min_h_0()
            .bg(cx.theme().sidebar)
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
                        Button::new("git-branch-switcher")
                            .ghost()
                            .xsmall()
                            .icon(IconName::Github)
                            .label(branch_label)
                            .tooltip("Switch branch")
                            .dropdown_menu(move |mut menu, _, _| {
                                for branch_name in &branches {
                                    let is_current =
                                        current_branch.as_deref() == Some(branch_name.as_str());
                                    let target = branch_name.clone();
                                    let panel = panel_entity.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(branch_name.clone())
                                            .checked(is_current)
                                            .on_click(move |_, _, cx| {
                                                panel.update(cx, |_, cx| {
                                                    cx.emit(GitPanelEvent::SwitchBranch(
                                                        target.clone(),
                                                    ));
                                                });
                                            }),
                                    );
                                }
                                menu
                            }),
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
            // Full-bleed scroll owner with inner padding
            .child(
                div()
                    .id("git-changes-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(
                        div().p_2().child(
                            Accordion::new("git-accordion")
                                .multiple(true)
                                .small()
                                .on_toggle_click(cx.listener(
                                    |this, open_indices: &[usize], _, cx| {
                                        this.staged_open = open_indices.contains(&0);
                                        this.unstaged_open = open_indices.contains(&1);
                                        cx.notify();
                                    },
                                ))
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
                                            v_flex()
                                                .gap_0p5()
                                                .children(staged_rows)
                                                .into_any_element()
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
                    ),
            )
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff_view::open_git_diff_sheet;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{Bounds, TestAppContext, WindowBounds, WindowOptions, px, size};
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;

    #[gpui_kit::test]
    fn git_panel_emits_diff_guards_discard_and_opens_diff_sheet(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let events: Rc<RefCell<Vec<GitPanelEvent>>> = Rc::new(RefCell::new(Vec::new()));
        let events_ref = events.clone();

        let (handle, _panel) = cx
            .update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            Default::default(),
                            size(px(720.), px(640.)),
                        ))),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| {
                        let entity = cx.new(|cx| {
                            let mut p = GitPanel::new(window, cx);
                            p.set_repo_state(
                                true,
                                Some("main".into()),
                                vec!["main".into(), "feature".into()],
                                vec![GitFileChange::new(
                                    PathBuf::from("req.json"),
                                    FileStatus::Modified,
                                    false,
                                )],
                                cx,
                            );
                            p
                        });
                        cx.subscribe(&entity, move |_, ev, _| {
                            events_ref.borrow_mut().push(ev.clone());
                        })
                        .detach();
                        entity
                    },
                )
            })
            .expect("open window");

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            // Clicking row emits OpenDiff
            window.click("git-unstaged-open-req.json", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(matches!(
            events.borrow().last(),
            Some(GitPanelEvent::OpenDiff { staged: false, .. })
        ));

        cx.update_window(handle, |_, window, cx| {
            // Clicking Discard opens AlertDialog; Cancel does NOT emit DiscardFile
            window.click("git-discard-btn-req.json", cx);
            assert!(window.find("ok").visible());
            window.click("cancel", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(
            !events
                .borrow()
                .iter()
                .any(|e| matches!(e, GitPanelEvent::DiscardFile(_)))
        );

        cx.update_window(handle, |_, window, cx| {
            // Confirming Discard emits DiscardFile
            window.click("git-discard-btn-req.json", cx);
            window.click("ok", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(events.borrow().iter().any(
            |e| matches!(e, GitPanelEvent::DiscardFile(p) if p == &PathBuf::from("req.json"))
        ));

        cx.update_window(handle, |_, window, cx| {
            // Opening Git diff sheet parses unified patch cleanly
            let sample_patch = "diff --git a/req.json b/req.json\n--- a/req.json\n+++ b/req.json\n@@ -1 +1 @@\n-old\n+new\n";
            open_git_diff_sheet(Path::new("req.json"), false, sample_patch, window, cx);
            window.render_frame(cx);
            assert!(window.has_active_sheet(cx));
        })
        .unwrap();
    }
}
