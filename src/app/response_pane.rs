use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::empty::{
    Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::input::Editor;
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{ApiClientApp, NewRequest, OpenFolder, SendRequest, ToggleSplitLayout};
use crate::types::{ResponseState, ResponseTab};
use crate::workspace;

impl ApiClientApp {
    fn status_tag(code: u16, reason: &str) -> Tag {
        let label = format!("{code} {reason}");
        if (200..300).contains(&code) {
            Tag::success().small().child(label)
        } else if (300..400).contains(&code) {
            Tag::info().small().child(label)
        } else if (400..500).contains(&code) {
            Tag::warning().small().child(label)
        } else {
            Tag::danger().small().child(label)
        }
    }

    fn render_shortcut_hint(
        action: &dyn Action,
        label: &'static str,
        window: &Window,
        cx: &App,
    ) -> Option<AnyElement> {
        let kbd = Kbd::binding_for_action(action, Some("ApiClient"), window)?;
        Some(
            h_flex()
                .items_center()
                .gap_1p5()
                .child(kbd.outline())
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(label),
                )
                .into_any_element(),
        )
    }

    pub(super) fn render_response_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let loaded_data = match &self.response_state {
            ResponseState::Loaded(data) => Some(data),
            _ => None,
        };

        v_flex()
            .size_full()
            .min_h_0()
            .bg(cx.theme().secondary)
            // Response toolbar
            .child(
                h_flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .px_4()
                    .py_1p5()
                    .bg(cx.theme().background)
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(if let Some(data) = loaded_data {
                        let header_count = data.headers.len();
                        let headers_label = if header_count > 0 {
                            format!("Headers ({header_count})")
                        } else {
                            "Headers".to_string()
                        };
                        TabBar::new("response-tabs")
                            .underline()
                            .small()
                            .selected_index(match self.response_tab {
                                ResponseTab::Body => 0,
                                ResponseTab::Headers => 1,
                            })
                            .on_click(cx.listener(|this, index, _, cx| {
                                this.response_tab = if *index == 0 {
                                    ResponseTab::Body
                                } else {
                                    ResponseTab::Headers
                                };
                                cx.notify();
                            }))
                            .child(Tab::new().label("Body"))
                            .child(Tab::new().label(headers_label))
                            .into_any_element()
                    } else {
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child("Response")
                            .into_any_element()
                    })
                    .child(h_flex().flex_wrap().items_center().gap_1p5().when_some(
                        loaded_data,
                        |this, data| {
                            let viewer = self.response_viewer.clone();
                            this.child(Self::status_tag(data.status_code, &data.status_reason))
                                .child(
                                    Tag::secondary()
                                        .outline()
                                        .small()
                                        .child(data.detected_format()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!(
                                            "{} ms · {}",
                                            data.elapsed_ms,
                                            workspace::format_size(data.size_bytes)
                                        )),
                                )
                                .when(
                                    data.is_json && self.response_tab == ResponseTab::Body,
                                    |this| {
                                        this.child(
                                            Button::new("toggle-pretty")
                                                .ghost()
                                                .xsmall()
                                                .label(if self.response_pretty {
                                                    "Raw"
                                                } else {
                                                    "Pretty"
                                                })
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.toggle_pretty_response(window, cx);
                                                })),
                                        )
                                    },
                                )
                                .when(!data.is_large, |this| {
                                    this.child(
                                        Clipboard::new("copy-response")
                                            .xsmall()
                                            .label("Copy")
                                            .value_fn(move |_, cx| viewer.read(cx).value()),
                                    )
                                })
                                .child(
                                    Button::new("save-response")
                                        .ghost()
                                        .xsmall()
                                        .icon(IconName::ArrowDown)
                                        .label("Save…")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.save_response_to_file(window, cx);
                                        })),
                                )
                        },
                    )),
            )
            // Response body / states
            .child(match &self.response_state {
                ResponseState::Idle => {
                    let hints: Vec<AnyElement> = [
                        Self::render_shortcut_hint(&SendRequest, "Send", window, cx),
                        Self::render_shortcut_hint(&NewRequest, "New", window, cx),
                        Self::render_shortcut_hint(&OpenFolder, "Open folder", window, cx),
                        Self::render_shortcut_hint(&ToggleSplitLayout, "Toggle split", window, cx),
                    ]
                    .into_iter()
                    .flatten()
                    .collect();

                    div()
                        .id("response-idle")
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p_6()
                        .child(
                            Empty::new()
                                .header(
                                    EmptyHeader::new()
                                        .media(
                                            EmptyMedia::new()
                                                .with_variant(EmptyMediaVariant::Icon)
                                                .child(Icon::new(IconName::Globe)),
                                        )
                                        .title(EmptyTitle::new().child("Ready to send"))
                                        .description(EmptyDescription::new().child(
                                            "Enter a URL and select Send to inspect the response.",
                                        )),
                                )
                                .when(!hints.is_empty(), |this| {
                                    this.content(
                                        EmptyContent::new().child(
                                            h_flex()
                                                .flex_wrap()
                                                .justify_center()
                                                .gap_4()
                                                .children(hints),
                                        ),
                                    )
                                }),
                        )
                        .into_any_element()
                }
                ResponseState::Loading => v_flex()
                    .id("response-loading")
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_6()
                    .child(Spinner::new().color(cx.theme().primary))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("Sending request…"),
                    )
                    .child(
                        Button::new("cancel-loading")
                            .outline()
                            .small()
                            .label("Cancel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_request(cx);
                            })),
                    )
                    .into_any_element(),
                ResponseState::Failed {
                    message,
                    elapsed_ms,
                } => v_flex()
                    .id("response-error")
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .p_6()
                    .child(
                        div().w_full().max_w(rems(32.)).child(
                            Alert::error("response-error-alert", message.clone())
                                .title(format!("Request failed ({elapsed_ms} ms)")),
                        ),
                    )
                    .child(
                        Button::new("retry-request")
                            .outline()
                            .small()
                            .icon(IconName::RefreshCw)
                            .label("Retry")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.send_request(window, cx);
                            })),
                    )
                    .into_any_element(),
                ResponseState::Loaded(data) => match self.response_tab {
                    ResponseTab::Body => {
                        if data.is_large {
                            let headline = if data.truncated {
                                "Response capped at 16 MB for memory safety"
                            } else {
                                "Response too large for inline preview"
                            };
                            v_flex()
                                .id("response-large")
                                .flex_1()
                                .items_center()
                                .justify_center()
                                .gap_3()
                                .p_6()
                                .child(
                                    Icon::new(IconName::TriangleAlert)
                                        .large()
                                        .text_color(cx.theme().warning),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(headline),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!(
                                            "Received {}. Use Save… to inspect on disk.",
                                            workspace::format_size(data.size_bytes)
                                        )),
                                )
                                .into_any_element()
                        } else {
                            div()
                                .id("response-body-container")
                                .flex_1()
                                .min_h_0()
                                .bg(cx.theme().background)
                                .child(
                                    Editor::new(&self.response_viewer)
                                        .readonly(true)
                                        .appearance(false)
                                        .aria_label("Response body")
                                        .h(relative(1.)),
                                )
                                .into_any_element()
                        }
                    }
                    ResponseTab::Headers => {
                        if data.headers.is_empty() {
                            div()
                                .id("response-headers-empty")
                                .flex_1()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("No response headers returned")
                                .into_any_element()
                        } else {
                            div()
                                .id("response-headers-scroll")
                                .flex_1()
                                .min_h_0()
                                .bg(cx.theme().background)
                                .overflow_y_scrollbar()
                                .child(v_flex().p_4().gap_1p5().children(
                                    data.headers.iter().enumerate().map(|(ix, (name, value))| {
                                        h_flex()
                                            .id(ElementId::Name(
                                                format!("resp-header-{ix}-{name}").into(),
                                            ))
                                            .items_start()
                                            .gap_4()
                                            .py_1()
                                            .border_b_1()
                                            .border_color(cx.theme().border)
                                            .child(
                                                div()
                                                    .w_48()
                                                    .flex_shrink_0()
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(cx.theme().foreground)
                                                    .overflow_hidden()
                                                    .whitespace_nowrap()
                                                    .text_ellipsis()
                                                    .child(name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_xs()
                                                    .text_color(cx.theme().muted_foreground)
                                                    .child(value.clone()),
                                            )
                                    }),
                                ))
                                .into_any_element()
                        }
                    }
                },
            })
    }
}
