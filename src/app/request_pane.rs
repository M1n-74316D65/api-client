use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::form::{Field, Form};
use gpui_kit::component::input::{Editor, Input};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::select::Select;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Disableable as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::ApiClientApp;
use crate::types::{AuthKind, KeyValueRow, RequestTab, ResponseState};

impl ApiClientApp {
    pub(super) fn render_request_bar(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_loading = matches!(self.response_state, ResponseState::Loading);
        let selected_entry = self
            .selected_path
            .as_ref()
            .and_then(|path| self.saved_requests.iter().find(|e| &e.path == path))
            .cloned();
        let app_entity = cx.entity();

        v_flex()
            .gap_2()
            .px_4()
            .pt_3()
            .pb_3()
            .bg(cx.theme().background)
            // Row 1: Frameless document title + quick actions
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
                        Button::new("new-request")
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .label("New")
                            .tooltip("Create a new unsaved request")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.new_request(window, cx);
                            })),
                    )
                    .child(
                        Button::new("save-request")
                            .outline()
                            .small()
                            .icon(IconName::File)
                            .label("Save")
                            .tooltip("Save request to workspace")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_request(window, cx);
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
                                let app_curl = app_entity.clone();
                                let app_dup = app_entity.clone();
                                let app_fmt = app_entity.clone();
                                let mut m = menu
                                    .item(
                                        PopupMenuItem::new("Copy as cURL")
                                            .icon(IconName::SquareTerminal)
                                            .on_click(move |_, window, cx| {
                                                app_curl.update(cx, |this, cx| {
                                                    this.copy_as_curl(window, cx);
                                                });
                                            }),
                                    )
                                    .item(
                                        PopupMenuItem::new("Duplicate")
                                            .icon(IconName::Copy)
                                            .on_click(move |_, window, cx| {
                                                app_dup.update(cx, |this, cx| {
                                                    this.duplicate_current_request(window, cx);
                                                });
                                            }),
                                    )
                                    .item(
                                        PopupMenuItem::new("Format JSON body")
                                            .icon(IconName::FileText)
                                            .on_click(move |_, window, cx| {
                                                app_fmt.update(cx, |this, cx| {
                                                    this.format_body(window, cx);
                                                });
                                            }),
                                    );
                                if let Some(entry) = selected_entry.clone() {
                                    let app_del = app_entity.clone();
                                    m = m.separator().item(
                                        PopupMenuItem::new("Delete…")
                                            .icon(IconName::Delete)
                                            .on_click(move |_, window, cx| {
                                                app_del.update(cx, |this, cx| {
                                                    this.confirm_delete_request(&entry, window, cx);
                                                });
                                            }),
                                    );
                                }
                                m
                            }),
                    ),
            )
            // Row 2: Unified method + URL bar paired with Send/Cancel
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
                            .px_1()
                            .child(
                                div().w(rems(7.)).flex_shrink_0().child(
                                    Select::new(&self.method_select)
                                        .id("method-select")
                                        .appearance(false)
                                        .accessibility_label("HTTP method"),
                                ),
                            )
                            .child(Separator::vertical().h_5())
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&self.url_input)
                                        .id("url-input")
                                        .accessibility_id("url-input")
                                        .aria_label("Request URL")
                                        .appearance(false)
                                        .cleanable(true),
                                ),
                            ),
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
                                this.send_request(window, cx);
                            })),
                    ),
            )
    }

    pub(super) fn render_request_tabs(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let param_count = self
            .params
            .iter()
            .filter(|p| p.enabled && !p.key.read(cx).value().trim().is_empty())
            .count();
        let header_count = self
            .headers
            .iter()
            .filter(|h| h.enabled && !h.key.read(cx).value().trim().is_empty())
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
                    .child(Tab::new().label("Body")),
            )
            .when(self.active_tab == RequestTab::Body, |this| {
                this.child(
                    Button::new("format-body")
                        .ghost()
                        .xsmall()
                        .label("Format JSON")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.format_body(window, cx);
                        })),
                )
            })
    }

    fn render_kv_row(
        &self,
        row: &KeyValueRow,
        can_delete: bool,
        is_param: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row_id = row.id;
        let prefix = if is_param { "param" } else { "header" };

        h_flex()
            .id((prefix, row_id))
            .w_full()
            .min_w_0()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .hover(|s| s.bg(cx.theme().list_hover))
            .child(
                Checkbox::new(("kv-enabled", row_id))
                    .checked(row.enabled)
                    .accessibility_label(if is_param {
                        "Enable query parameter"
                    } else {
                        "Enable header"
                    })
                    .on_change(cx.listener(move |this, next, _, cx| {
                        this.toggle_kv_row(is_param, row_id, *next, cx);
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&row.key).appearance(false).small()),
            )
            .child(Separator::vertical().h_4())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&row.value).appearance(false).small()),
            )
            .child(
                Button::new(("kv-delete", row_id))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Delete)
                    .disabled(!can_delete)
                    .tooltip("Remove row")
                    .accessibility_label("Remove row")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.remove_kv_row(is_param, row_id, cx);
                    })),
            )
            .into_any_element()
    }

    fn render_kv_editor(&self, is_param: bool, cx: &mut Context<Self>) -> AnyElement {
        let (rows, helper, key_label, add_id, add_label) = if is_param {
            (
                &self.params,
                "Enabled query parameters are appended to the URL on send (supports {{VAR}} from .env).",
                "Parameter",
                "add-param",
                "Add parameter",
            )
        } else {
            (
                &self.headers,
                "Enabled headers are included in the outgoing HTTP request (supports {{VAR}} from .env).",
                "Header",
                "add-header",
                "Add header",
            )
        };

        let can_delete = rows.len() > 1;
        let mut row_elements = Vec::with_capacity(rows.len());
        for row in rows {
            row_elements.push(self.render_kv_row(row, can_delete, is_param, cx));
        }

        div()
            .id(if is_param {
                "params-scroll"
            } else {
                "headers-scroll"
            })
            .size_full()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .gap_2()
                    .p_4()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(helper),
                    )
                    // Bordered spreadsheet-style key-value grid
                    .child(
                        v_flex()
                            .w_full()
                            .min_w_0()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(cx.theme().border)
                            .bg(cx.theme().background)
                            .overflow_hidden()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .px_3()
                                    .py_1p5()
                                    .bg(cx.theme().secondary)
                                    .border_b_1()
                                    .border_color(cx.theme().border)
                                    .child(div().w_4())
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(cx.theme().muted_foreground)
                                            .child(key_label),
                                    )
                                    .child(Separator::vertical().h_3())
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(cx.theme().muted_foreground)
                                            .child("Value"),
                                    )
                                    .child(div().w_6()),
                            )
                            .children(row_elements),
                    )
                    .child(
                        h_flex().pt_1().child(
                            Button::new(add_id)
                                .ghost()
                                .small()
                                .icon(IconName::Plus)
                                .label(add_label)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if is_param {
                                        this.push_param_row("", "", true, window, cx);
                                    } else {
                                        this.push_header_row("", "", true, window, cx);
                                    }
                                    this.mark_dirty(cx);
                                    cx.notify();
                                })),
                        ),
                    ),
            )
            .into_any_element()
    }

    fn render_auth_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id("auth-scroll")
            .size_full()
            .min_h_0()
            .overflow_y_scrollbar()
            .child(
                v_flex()
                    .gap_4()
                    .p_4()
                    .child(
                        v_flex()
                            .gap_1p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Authentication type (supports {{VAR}} from workspace .env)"),
                            )
                            .child(
                                RadioGroup::horizontal("auth-kind")
                                    .children(["None", "Bearer", "Basic", "API Key"])
                                    .selected_index(Some(self.auth_kind.index()))
                                    .on_change(cx.listener(|this, index, _, cx| {
                                        this.auth_kind = AuthKind::from_index(*index);
                                        this.mark_dirty(cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(match self.auth_kind {
                        AuthKind::None => div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("No authentication header will be added automatically.")
                            .into_any_element(),
                        AuthKind::Bearer => Form::new()
                            .label_layout(Axis::Horizontal)
                            .child(
                                Field::new()
                                    .label("Token")
                                    .description("Sent as Authorization: Bearer <token>")
                                    .child(
                                        Input::new(&self.auth_bearer_input)
                                            .id("auth-bearer-input")
                                            .mask_toggle()
                                            .small(),
                                    ),
                            )
                            .into_any_element(),
                        AuthKind::Basic => Form::new()
                            .label_layout(Axis::Horizontal)
                            .child(
                                Field::new().label("Username").child(
                                    Input::new(&self.auth_basic_user_input)
                                        .id("auth-basic-user")
                                        .small(),
                                ),
                            )
                            .child(
                                Field::new()
                                    .label("Password")
                                    .description("Encoded as Authorization: Basic <base64>")
                                    .child(
                                        Input::new(&self.auth_basic_pass_input)
                                            .id("auth-basic-pass")
                                            .mask_toggle()
                                            .small(),
                                    ),
                            )
                            .into_any_element(),
                        AuthKind::ApiKey => Form::new()
                            .label_layout(Axis::Horizontal)
                            .child(
                                Field::new().label("Header").child(
                                    Input::new(&self.auth_apikey_header_input)
                                        .id("auth-apikey-header")
                                        .small(),
                                ),
                            )
                            .child(
                                Field::new().label("Value").child(
                                    Input::new(&self.auth_apikey_value_input)
                                        .id("auth-apikey-value")
                                        .mask_toggle()
                                        .small(),
                                ),
                            )
                            .into_any_element(),
                    }),
            )
            .into_any_element()
    }

    pub(super) fn render_request_panel(
        &self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex_1()
            .min_h_0()
            .bg(cx.theme().background)
            .child(match self.active_tab {
                RequestTab::Params => self.render_kv_editor(true, cx),
                RequestTab::Headers => self.render_kv_editor(false, cx),
                RequestTab::Auth => self.render_auth_editor(cx),
                RequestTab::Body => v_flex()
                    .size_full()
                    .min_h_0()
                    .p_4()
                    .gap_2()
                    .when(!self.method.supports_body(), |this| {
                        this.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!(
                                    "{} requests do not send a request body.",
                                    self.method.as_str()
                                )),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .rounded(cx.theme().radius)
                            .border_1()
                            .border_color(cx.theme().border)
                            .overflow_hidden()
                            .child(
                                Editor::new(&self.body_input)
                                    .appearance(false)
                                    .aria_label("Request body")
                                    .h(relative(1.)),
                            ),
                    )
                    .into_any_element(),
            })
    }
}
