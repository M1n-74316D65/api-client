use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{
    Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, IconName, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{ApiClientApp, QUICK_START_REQUESTS};
use crate::types::SidebarTab;

impl ApiClientApp {
    pub(super) fn render_sidebar(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected_entry = self
            .selected_path
            .as_ref()
            .and_then(|path| self.saved_requests.iter().find(|e| &e.path == path))
            .cloned();

        v_flex()
            .id("sidebar")
            .size_full()
            .min_h_0()
            .bg(cx.theme().sidebar)
            .border_r_1()
            .border_color(cx.theme().sidebar_border)
            // Sidebar mode switcher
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
                        TabBar::new("sidebar-tabs")
                            .segmented()
                            .small()
                            .selected_index(match self.sidebar_tab {
                                SidebarTab::Files => 0,
                                SidebarTab::Git => 1,
                            })
                            .on_click(cx.listener(|this, index, _, cx| {
                                this.sidebar_tab = if *index == 0 {
                                    SidebarTab::Files
                                } else {
                                    SidebarTab::Git
                                };
                                if this.sidebar_tab == SidebarTab::Git {
                                    this.refresh_git_status(cx);
                                }
                                cx.notify();
                            }))
                            .child(Tab::new().label("Requests"))
                            .child(Tab::new().label("Git")),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Button::new("open-folder")
                                    .ghost()
                                    .xsmall()
                                    .icon(IconName::FolderOpen)
                                    .tooltip("Open folder…")
                                    .accessibility_label("Open folder")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_folder(false, window, cx);
                                    })),
                            )
                            .when_some(selected_entry, |this, entry| {
                                let app_entity = cx.entity();
                                this.child(
                                    Button::new("selected-request-actions")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Ellipsis)
                                        .tooltip("Request actions")
                                        .accessibility_label("Request actions")
                                        .dropdown_menu(move |menu, _, _| {
                                            let rename_entry = entry.clone();
                                            let delete_entry = entry.clone();
                                            let app_dup = app_entity.clone();
                                            let app_rename = app_entity.clone();
                                            let app_delete = app_entity.clone();
                                            menu.item(
                                                PopupMenuItem::new("Duplicate")
                                                    .icon(IconName::Copy)
                                                    .on_click(move |_, window, cx| {
                                                        app_dup.update(cx, |this, cx| {
                                                            this.duplicate_current_request(
                                                                window, cx,
                                                            );
                                                        });
                                                    }),
                                            )
                                            .item(
                                                PopupMenuItem::new("Rename…")
                                                    .icon(IconName::Replace)
                                                    .on_click(move |_, window, cx| {
                                                        app_rename.update(cx, |this, cx| {
                                                            this.start_renaming(
                                                                &rename_entry,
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
                                                    .on_click(move |_, window, cx| {
                                                        app_delete.update(cx, |this, cx| {
                                                            this.confirm_delete_request(
                                                                &delete_entry,
                                                                window,
                                                                cx,
                                                            );
                                                        });
                                                    }),
                                            )
                                        }),
                                )
                            }),
                    ),
            )
            // Body content
            .child(if self.sidebar_tab == SidebarTab::Files {
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .when(self.current_folder.is_some(), |this| {
                        this.child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .px_2()
                                .py_2()
                                .border_b_1()
                                .border_color(cx.theme().sidebar_border)
                                .child(
                                    div().flex_1().min_w_0().child(
                                        Input::new(&self.sidebar_filter)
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
                                            this.reload_folder(cx);
                                            this.refresh_git_status(cx);
                                        })),
                                ),
                        )
                    })
                    .child(self.render_request_list(cx))
                    .into_any_element()
            } else {
                div()
                    .id("sidebar-git-container")
                    .flex_1()
                    .min_h_0()
                    .child(self.git_panel.clone())
                    .into_any_element()
            })
    }

    fn render_request_list(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.saved_requests.is_empty() {
            if self.current_folder.is_some() {
                return div()
                    .id("sidebar-empty-state")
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
                    .into_any_element();
            }

            let mut quick_start_buttons = Vec::with_capacity(QUICK_START_REQUESTS.len());
            for (ix, (label, method, _, _)) in QUICK_START_REQUESTS.iter().enumerate() {
                let method_color = method.semantic_color(cx.theme());
                let method_str = method.as_str();
                let sample_title = *label;
                quick_start_buttons.push(
                    Button::new(ElementId::Name(format!("quick-start-{ix}").into()))
                        .ghost()
                        .small()
                        .w_full()
                        .justify_start()
                        .accessibility_label(format!("{method_str} {sample_title}"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.load_quick_start(ix, window, cx);
                        }))
                        .child(
                            h_flex()
                                .w_full()
                                .min_w_0()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .w_12()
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
                                        .child(sample_title),
                                ),
                        )
                        .into_any_element(),
                );
            }

            return v_flex()
                .id("sidebar-empty-state")
                .flex_1()
                .min_h_0()
                .p_3()
                .gap_4()
                .child(
                    v_flex()
                        .items_center()
                        .text_center()
                        .gap_2()
                        .p_4()
                        .rounded(cx.theme().radius_lg)
                        .bg(cx.theme().background)
                        .border_1()
                        .border_color(cx.theme().border)
                        .child(
                            Icon::new(IconName::FolderOpen)
                                .small()
                                .text_color(cx.theme().muted_foreground),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(cx.theme().foreground)
                                .child("No folder open"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("Open a folder to browse and save HTTP requests."),
                        )
                        .child(
                            div().pt_1().child(
                                Button::new("empty-open-folder")
                                    .outline()
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .label("Open folder…")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_folder(false, window, cx);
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

        let visible = self.filtered_requests(cx);
        if visible.is_empty() {
            return div()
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
                                        this.sidebar_filter.update(cx, |state, cx| {
                                            state.set_value("", window, cx);
                                        });
                                        cx.notify();
                                    })),
                            ),
                        ),
                )
                .into_any_element();
        }

        let app_entity = cx.entity();

        div()
            .id("request-list-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scrollbar()
            .p_2()
            .child(
                v_flex()
                    .gap_0p5()
                    .children(visible.into_iter().map(|entry| {
                        let path = entry.path.clone();
                        let path_key: SharedString = path.to_string_lossy().into_owned().into();
                        let is_selected = self.selected_path.as_ref() == Some(&path);
                        let is_renaming = self.renaming_path.as_ref() == Some(&path);
                        let method_color = entry
                            .method
                            .map(|m| m.semantic_color(cx.theme()))
                            .unwrap_or(cx.theme().muted_foreground);
                        let method_str = entry.method.map(|m| m.as_str()).unwrap_or("JSON");
                        let name = entry.name.clone();
                        let dir_hint = entry.relative_dir.clone();

                        let entry_for_rename = entry.clone();
                        let entry_for_delete = entry.clone();
                        let path_for_load = path.clone();
                        let path_for_open = path.clone();
                        let app_open = app_entity.clone();
                        let app_rename = app_entity.clone();
                        let app_delete = app_entity.clone();

                        let row_id = ElementId::Name(format!("request-row-{path_key}").into());

                        div()
                            .id(ElementId::Name(
                                format!("request-row-wrap-{path_key}").into(),
                            ))
                            .w_full()
                            .min_w_0()
                            .context_menu(move |menu, _, _| {
                                let p_open = path_for_open.clone();
                                let e_rename = entry_for_rename.clone();
                                let e_delete = entry_for_delete.clone();
                                let app_o = app_open.clone();
                                let app_r = app_rename.clone();
                                let app_d = app_delete.clone();
                                menu.item(PopupMenuItem::new("Open").icon(IconName::File).on_click(
                                    move |_, window, cx| {
                                        app_o.update(cx, |this, cx| {
                                            this.load_request(p_open.clone(), window, cx);
                                        });
                                    },
                                ))
                                .item(
                                    PopupMenuItem::new("Rename…")
                                        .icon(IconName::Replace)
                                        .on_click(move |_, window, cx| {
                                            app_r.update(cx, |this, cx| {
                                                this.start_renaming(&e_rename, window, cx);
                                            });
                                        }),
                                )
                                .separator()
                                .item(
                                    PopupMenuItem::new("Delete…")
                                        .icon(IconName::Delete)
                                        .on_click(move |_, window, cx| {
                                            app_d.update(cx, |this, cx| {
                                                this.confirm_delete_request(&e_delete, window, cx);
                                            });
                                        }),
                                )
                            })
                            .child(if is_renaming {
                                h_flex()
                                    .items_center()
                                    .gap_1()
                                    .px_1()
                                    .py_0p5()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(Input::new(&self.rename_input).small()),
                                    )
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("confirm-rename-{path_key}").into(),
                                        ))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Check)
                                        .tooltip("Save name")
                                        .accessibility_label("Save name")
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.confirm_renaming(window, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        Button::new(ElementId::Name(
                                            format!("cancel-rename-{path_key}").into(),
                                        ))
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::Close)
                                        .tooltip("Cancel rename")
                                        .accessibility_label("Cancel rename")
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.cancel_renaming(cx);
                                            }),
                                        ),
                                    )
                                    .into_any_element()
                            } else {
                                Button::new(row_id)
                                    .ghost()
                                    .small()
                                    .w_full()
                                    .justify_start()
                                    .selected(is_selected)
                                    .accessibility_label(format!("{method_str} {name}"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.load_request(path_for_load.clone(), window, cx);
                                    }))
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .min_w_0()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .w_12()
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
                                                    .child(name),
                                            )
                                            .when_some(dir_hint, |this, dir| {
                                                this.child(
                                                    div()
                                                        .flex_shrink_0()
                                                        .text_xs()
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child(dir),
                                                )
                                            }),
                                    )
                                    .into_any_element()
                            })
                    })),
            )
            .into_any_element()
    }
}
