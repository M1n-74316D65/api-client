use crate::header_table::KeyValueTableDelegate;
use crate::kv_editor::UiCallback;
use api_core::storage;
use api_core::types::{ResponseData, ResponseState, ResponseTab};
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::clipboard::Clipboard;
use gpui_kit::component::diff::{Diff, DiffFile, DiffState};
use gpui_kit::component::empty::{
    Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::input::{Editor, EditorState};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::table::{DataTable, TableState};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    Action, AnyElement, App, Entity, FontWeight, Image, ImageFormat, InteractiveElement as _,
    IntoElement, ObjectFit, ParentElement as _, SharedString, Styled as _, StyledImage as _,
    Window, div, img, relative, rems,
};
use std::rc::Rc;
use std::sync::Arc;

pub struct ResponseInspectorProps<'a> {
    pub state: &'a ResponseState,
    pub tab: ResponseTab,
    pub pretty: bool,
    pub viewer: &'a Entity<EditorState>,
    pub headers_table: &'a Entity<TableState<KeyValueTableDelegate>>,
    pub cookies_table: &'a Entity<TableState<KeyValueTableDelegate>>,
    pub sent_headers_table: &'a Entity<TableState<KeyValueTableDelegate>>,
    pub diff_state: Option<&'a Entity<DiffState>>,
    pub preview_image: Option<&'a Arc<Image>>,
    pub shortcut_hints: Vec<(&'static dyn Action, &'static str)>,
    pub action_key_context: &'static str,
}

pub type ResponseTabCallback = Rc<dyn Fn(ResponseTab, &mut Window, &mut App)>;

pub struct ResponseInspectorHandlers {
    pub on_select_tab: ResponseTabCallback,
    pub on_toggle_pretty: UiCallback,
    pub on_fold_all: UiCallback,
    pub on_unfold_all: UiCallback,
    pub on_save_file: UiCallback,
    pub on_cancel: UiCallback,
    pub on_retry: UiCallback,
}

pub fn decode_preview_image(content_type: Option<&str>, bytes: &[u8]) -> Option<Arc<Image>> {
    let ct = content_type?.to_ascii_lowercase();
    let format = if ct.contains("image/png") {
        ImageFormat::Png
    } else if ct.contains("image/jpeg") || ct.contains("image/jpg") {
        ImageFormat::Jpeg
    } else if ct.contains("image/webp") {
        ImageFormat::Webp
    } else if ct.contains("image/gif") {
        ImageFormat::Gif
    } else if ct.contains("image/svg+xml") {
        ImageFormat::Svg
    } else if ct.contains("image/bmp") {
        ImageFormat::Bmp
    } else if ct.contains("image/x-icon") || ct.contains("image/vnd.microsoft.icon") {
        ImageFormat::Ico
    } else {
        return None;
    };
    Some(Arc::new(Image::from_bytes(format, bytes.to_vec())))
}

pub fn build_diff_files(old_text: &str, new_text: &str) -> Vec<DiffFile> {
    let patch = storage::unified_text_diff("response.txt", old_text, new_text);
    if patch.is_empty() {
        return Vec::new();
    }
    DiffFile::parse(&patch).unwrap_or_default()
}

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
    key_context: &'static str,
    window: &Window,
    cx: &App,
) -> Option<AnyElement> {
    let kbd = Kbd::binding_for_action(action, Some(key_context), window)?;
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

pub fn render_response_inspector(
    props: ResponseInspectorProps<'_>,
    handlers: ResponseInspectorHandlers,
    window: &mut Window,
    cx: &App,
) -> AnyElement {
    let loaded_data: Option<&ResponseData> = match props.state {
        ResponseState::Loaded(data) => Some(data.as_ref()),
        _ => None,
    };

    let has_diff = props.diff_state.is_some();
    let on_select_tab = handlers.on_select_tab;
    let on_toggle_pretty = handlers.on_toggle_pretty;
    let on_fold_all = handlers.on_fold_all;
    let on_unfold_all = handlers.on_unfold_all;
    let on_save_file = handlers.on_save_file;
    let on_cancel = handlers.on_cancel;
    let on_retry = handlers.on_retry;

    v_flex()
        .size_full()
        .min_h_0()
        .bg(cx.theme().secondary)
        // Toolbar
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
                    let cookie_count = data.cookies.len();
                    let cookies_label = if cookie_count > 0 {
                        format!("Cookies ({cookie_count})")
                    } else {
                        "Cookies".to_string()
                    };

                    let mut tabs = TabBar::new("response-tabs")
                        .underline()
                        .small()
                        .selected_index(match props.tab {
                            ResponseTab::Body => 0,
                            ResponseTab::Headers => 1,
                            ResponseTab::Cookies => 2,
                            ResponseTab::Sent => 3,
                            ResponseTab::Diff => {
                                if has_diff {
                                    4
                                } else {
                                    0
                                }
                            }
                        })
                        .on_click(move |index, window, cx| {
                            let next = match *index {
                                0 => ResponseTab::Body,
                                1 => ResponseTab::Headers,
                                2 => ResponseTab::Cookies,
                                3 => ResponseTab::Sent,
                                _ => ResponseTab::Diff,
                            };
                            on_select_tab(next, window, cx);
                        })
                        .child(Tab::new().label("Body"))
                        .child(Tab::new().label(headers_label))
                        .child(Tab::new().label(cookies_label))
                        .child(Tab::new().label("Sent"));

                    if has_diff {
                        tabs = tabs.child(Tab::new().label("Diff"));
                    }
                    tabs.into_any_element()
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
                        let viewer = props.viewer.clone();
                        let is_body_tab = props.tab == ResponseTab::Body;
                        let show_fold =
                            is_body_tab && !data.is_large && !data.is_image && data.is_foldable();
                        let fold_cb = on_fold_all.clone();
                        let unfold_cb = on_unfold_all.clone();
                        let pretty_cb = on_toggle_pretty.clone();
                        let save_cb = on_save_file.clone();

                        this.child(status_tag(data.status_code, &data.status_reason))
                            .child(
                                Tag::secondary()
                                    .outline()
                                    .small()
                                    .child(data.detected_format()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "{} ms · {}",
                                        data.elapsed_ms,
                                        storage::format_size(data.size_bytes)
                                    )),
                            )
                            .when(show_fold, |this| {
                                this.child(
                                    Button::new("resp-fold-all")
                                        .ghost()
                                        .xsmall()
                                        .label("Fold")
                                        .on_click(move |_, window, cx| fold_cb(window, cx)),
                                )
                                .child(
                                    Button::new("resp-unfold-all")
                                        .ghost()
                                        .xsmall()
                                        .label("Unfold")
                                        .on_click(move |_, window, cx| unfold_cb(window, cx)),
                                )
                            })
                            .when(data.is_json && is_body_tab, |this| {
                                this.child(
                                    Button::new("toggle-pretty")
                                        .ghost()
                                        .xsmall()
                                        .label(if props.pretty { "Raw" } else { "Pretty" })
                                        .on_click(move |_, window, cx| pretty_cb(window, cx)),
                                )
                            })
                            .when(!data.is_large && !data.is_image, |this| {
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
                                    .on_click(move |_, window, cx| save_cb(window, cx)),
                            )
                    },
                )),
        )
        // Content body
        .child(match props.state {
            ResponseState::Idle => {
                let hints: Vec<AnyElement> = props
                    .shortcut_hints
                    .iter()
                    .filter_map(|(action, label)| {
                        render_shortcut_hint(*action, label, props.action_key_context, window, cx)
                    })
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
                        .on_click(move |_, window, cx| on_cancel(window, cx)),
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
                        .on_click(move |_, window, cx| on_retry(window, cx)),
                )
                .into_any_element(),
            ResponseState::Loaded(data) => match props.tab {
                ResponseTab::Body => {
                    if data.is_image
                        && let Some(image) = props.preview_image
                    {
                        div()
                            .id("response-image-preview")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .bg(cx.theme().background)
                            .child(
                                v_flex()
                                    .items_center()
                                    .justify_center()
                                    .p_6()
                                    .gap_3()
                                    .child(
                                        img(image.clone())
                                            .max_w_full()
                                            .max_h(rems(28.))
                                            .object_fit(ObjectFit::Contain),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!(
                                                "{} · {}",
                                                data.content_type.as_deref().unwrap_or("image"),
                                                storage::format_size(data.size_bytes)
                                            )),
                                    ),
                            )
                            .into_any_element()
                    } else if data.is_large {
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
                                        storage::format_size(data.size_bytes)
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
                                Editor::new(props.viewer)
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
                        render_empty_tab(
                            "response-headers-empty",
                            "No response headers returned",
                            cx,
                        )
                    } else {
                        div()
                            .id("response-headers-table-wrap")
                            .flex_1()
                            .min_h_0()
                            .bg(cx.theme().background)
                            .child(
                                DataTable::new(props.headers_table)
                                    .stripe(true)
                                    .bordered(false)
                                    .small()
                                    .accessibility_label("Response headers"),
                            )
                            .into_any_element()
                    }
                }
                ResponseTab::Cookies => {
                    if data.cookies.is_empty() {
                        render_empty_tab(
                            "response-cookies-empty",
                            "No Set-Cookie headers returned",
                            cx,
                        )
                    } else {
                        div()
                            .id("response-cookies-table-wrap")
                            .flex_1()
                            .min_h_0()
                            .bg(cx.theme().background)
                            .child(
                                DataTable::new(props.cookies_table)
                                    .stripe(true)
                                    .bordered(false)
                                    .small()
                                    .accessibility_label("Response cookies"),
                            )
                            .into_any_element()
                    }
                }
                ResponseTab::Sent => {
                    let sent = &data.sent_request;
                    v_flex()
                        .id("response-sent-wrap")
                        .flex_1()
                        .min_h_0()
                        .bg(cx.theme().background)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .px_4()
                                .py_2()
                                .border_b_1()
                                .border_color(cx.theme().border)
                                .child(
                                    Tag::secondary()
                                        .small()
                                        .child(SharedString::from(sent.method.as_str())),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_color(cx.theme().foreground)
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(sent.url.clone()),
                                ),
                        )
                        .child(
                            div().flex_1().min_h_0().child(
                                DataTable::new(props.sent_headers_table)
                                    .stripe(true)
                                    .bordered(false)
                                    .small()
                                    .accessibility_label("Sent request headers"),
                            ),
                        )
                        .when_some(sent.body_preview.clone(), |this, preview| {
                            this.child(
                                v_flex()
                                    .max_h(rems(10.))
                                    .border_t_1()
                                    .border_color(cx.theme().border)
                                    .child(
                                        div()
                                            .px_4()
                                            .py_1()
                                            .bg(cx.theme().secondary)
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(cx.theme().muted_foreground)
                                            .child("Sent payload"),
                                    )
                                    .child(
                                        div()
                                            .id("sent-payload-scroll")
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_y_scrollbar()
                                            .child(
                                                div()
                                                    .px_4()
                                                    .py_2()
                                                    .text_xs()
                                                    .font_family(
                                                        cx.theme().mono_font_family.clone(),
                                                    )
                                                    .text_color(cx.theme().foreground)
                                                    .child(preview),
                                            ),
                                    ),
                            )
                        })
                        .into_any_element()
                }
                ResponseTab::Diff => {
                    if let Some(diff_state) = props.diff_state {
                        div()
                            .id("response-diff-wrap")
                            .flex_1()
                            .min_h_0()
                            .bg(cx.theme().background)
                            .child(Diff::new(diff_state).soft_wrap(true).h_full())
                            .into_any_element()
                    } else {
                        render_empty_tab(
                            "response-diff-empty",
                            "Send a second request to compare responses",
                            cx,
                        )
                    }
                }
            },
        })
        .into_any_element()
}

fn render_empty_tab(id: &'static str, message: &'static str, cx: &App) -> AnyElement {
    div()
        .id(id)
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .bg(cx.theme().background)
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(message)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use api_core::types::{HttpMethod, ParsedCookie, SentRequestSnapshot};
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use gpui_kit::{
        AppContext, Bounds, Context, Render, TestAppContext, WindowBounds, WindowOptions, px, size,
    };

    struct ResponseHarness {
        state: ResponseState,
        tab: ResponseTab,
        pretty: bool,
        viewer: Entity<EditorState>,
        headers_table: Entity<TableState<KeyValueTableDelegate>>,
        cookies_table: Entity<TableState<KeyValueTableDelegate>>,
        sent_headers_table: Entity<TableState<KeyValueTableDelegate>>,
        diff_state: Option<Entity<DiffState>>,
        preview_image: Option<Arc<Image>>,
    }

    impl ResponseHarness {
        fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
            let viewer = cx.new(|cx| {
                let mut ed = EditorState::new(window, cx).language("json").folding(true);
                ed.set_readonly(true, cx);
                ed
            });
            let headers_table = cx.new(|cx| {
                TableState::new(
                    KeyValueTableDelegate::new_two_col("Header", "Value"),
                    window,
                    cx,
                )
                .sortable(true)
            });
            let cookies_table = cx.new(|cx| {
                TableState::new(
                    KeyValueTableDelegate::new_three_col("Name", "Value", "Attributes"),
                    window,
                    cx,
                )
                .sortable(true)
            });
            let sent_headers_table = cx.new(|cx| {
                TableState::new(
                    KeyValueTableDelegate::new_two_col("Header", "Value"),
                    window,
                    cx,
                )
            });
            Self {
                state: ResponseState::Idle,
                tab: ResponseTab::Body,
                pretty: true,
                viewer,
                headers_table,
                cookies_table,
                sent_headers_table,
                diff_state: None,
                preview_image: None,
            }
        }

        fn load_json(
            &mut self,
            raw: &str,
            prev_body: Option<&str>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let pretty = serde_json::from_str::<serde_json::Value>(raw)
                .ok()
                .and_then(|v| serde_json::to_string_pretty(&v).ok());
            let display = pretty.clone().unwrap_or_else(|| raw.to_string());
            self.viewer.update(cx, |ed, cx| {
                ed.set_value(&display, window, cx);
                ed.set_highlighter("json", cx);
            });
            self.headers_table.update(cx, |t, cx| {
                t.delegate_mut()
                    .set_rows(vec![vec!["content-type".into(), "application/json".into()]]);
                t.refresh(cx);
            });
            self.cookies_table.update(cx, |t, cx| {
                t.delegate_mut().set_rows(vec![vec![
                    "sid".into(),
                    "abc".into(),
                    "HttpOnly".into(),
                ]]);
                t.refresh(cx);
            });
            self.sent_headers_table.update(cx, |t, cx| {
                t.delegate_mut()
                    .set_rows(vec![vec!["Accept".into(), "application/json".into()]]);
                t.refresh(cx);
            });
            if let Some(old) = prev_body {
                let files = build_diff_files(old, &display);
                self.diff_state = Some(cx.new(|cx| DiffState::new(files, cx)));
            }
            let data = ResponseData::new(
                200,
                "OK",
                14,
                raw.len(),
                vec![("content-type".into(), "application/json".into())],
                vec![ParsedCookie::new("sid", "abc", "HttpOnly")],
                Some("application/json".into()),
                raw.as_bytes().to_vec(),
                Some(raw.to_string()),
                pretty,
                true,
                false,
                false,
                false,
                SentRequestSnapshot::new(
                    HttpMethod::Get,
                    "https://example.com/test",
                    vec![("Accept".into(), "application/json".into())],
                    None,
                ),
            );
            self.preview_image = None;
            self.state = ResponseState::Loaded(Box::new(data));
            cx.notify();
        }
    }

    impl Render for ResponseHarness {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let entity = cx.entity();
            let e_tab = entity.clone();
            let e_pretty = entity.clone();
            let v1 = self.viewer.clone();
            let v2 = self.viewer.clone();
            render_response_inspector(
                ResponseInspectorProps {
                    state: &self.state,
                    tab: self.tab,
                    pretty: self.pretty,
                    viewer: &self.viewer,
                    headers_table: &self.headers_table,
                    cookies_table: &self.cookies_table,
                    sent_headers_table: &self.sent_headers_table,
                    diff_state: self.diff_state.as_ref(),
                    preview_image: self.preview_image.as_ref(),
                    shortcut_hints: Vec::new(),
                    action_key_context: "ApiClient",
                },
                ResponseInspectorHandlers {
                    on_select_tab: Rc::new(move |tab, _, cx| {
                        e_tab.update(cx, |this, cx| {
                            this.tab = tab;
                            cx.notify();
                        });
                    }),
                    on_toggle_pretty: Rc::new(move |_, cx| {
                        e_pretty.update(cx, |this, cx| {
                            this.pretty = !this.pretty;
                            cx.notify();
                        });
                    }),
                    on_fold_all: Rc::new(move |_, cx| {
                        v1.update(cx, |s, cx| s.fold_all(cx));
                    }),
                    on_unfold_all: Rc::new(move |_, cx| {
                        v2.update(cx, |s, cx| s.unfold_all(cx));
                    }),
                    on_save_file: Rc::new(|_, _| {}),
                    on_cancel: Rc::new(|_, _| {}),
                    on_retry: Rc::new(|_, _| {}),
                },
                window,
                cx,
            )
        }
    }

    #[gpui_kit::test]
    fn response_inspector_renders_tables_diff_and_image_preview(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (handle, harness) = cx
            .update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            Default::default(),
                            size(px(900.), px(640.)),
                        ))),
                        ..Default::default()
                    },
                    cx,
                    |window, cx| cx.new(|cx| ResponseHarness::new(window, cx)),
                )
            })
            .expect("open window");

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            harness.update(cx, |h, cx| {
                h.load_json("{\"count\":1}", None, window, cx);
            });
            window.render_frame(cx);
            assert!(window.find("resp-fold-all").visible());
            assert!(window.find("toggle-pretty").visible());
            assert!(window.find("copy-response").visible());
            assert!(window.find("save-response").visible());

            // Second response populates Diff tab
            harness.update(cx, |h, cx| {
                h.load_json("{\"count\":2}", Some("{\n  \"count\": 1\n}"), window, cx);
            });
            window.render_frame(cx);
            window.within("response-tabs").click(1usize, cx);
            assert!(window.find_by_label("Response headers").visible());
            window.within("response-tabs").click(2usize, cx);
            assert!(window.find_by_label("Response cookies").visible());
            window.within("response-tabs").click(3usize, cx);
            assert!(window.find_by_label("Sent request headers").visible());
            window.within("response-tabs").click(4usize, cx);
            assert_eq!(harness.read(cx).tab, ResponseTab::Diff);

            // Image response switches Body tab to native image preview
            let png_1x1: &[u8] = &[
                0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
                0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
                0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
                0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
                0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
            ];
            harness.update(cx, |h, cx| {
                h.tab = ResponseTab::Body;
                h.preview_image = decode_preview_image(Some("image/png"), png_1x1);
                assert!(h.preview_image.is_some());
                let img_data = ResponseData::new(
                    200,
                    "OK",
                    5,
                    png_1x1.len(),
                    vec![("content-type".into(), "image/png".into())],
                    Vec::new(),
                    Some("image/png".into()),
                    png_1x1.to_vec(),
                    None,
                    None,
                    false,
                    true,
                    false,
                    false,
                    SentRequestSnapshot::new(
                        HttpMethod::Get,
                        "https://example.com/a.png",
                        Vec::new(),
                        None,
                    ),
                );
                h.state = ResponseState::Loaded(Box::new(img_data));
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.try_find("copy-response").is_none());
            assert!(window.find("save-response").visible());
        })
        .unwrap();
    }
}
