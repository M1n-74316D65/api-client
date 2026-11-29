use api_core::curl::parse_curl_command;
use api_core::types::SavedRequest;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Styled as _, Subscription, TestSupportExt as _, Window, div, px,
};
use std::rc::Rc;

type ImportCallback = Rc<dyn Fn(SavedRequest, &mut Window, &mut App)>;

struct ImportCurlContent {
    textarea: Entity<TextareaState>,
    parse_error: Option<String>,
    _sub: Subscription,
}

impl ImportCurlContent {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let textarea = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(6)
                .placeholder("Paste a cURL command, e.g. curl -X POST https://api.example.com/items -H \"Content-Type: application/json\" -d '{\"ok\":true}'")
        });
        let _sub = cx.subscribe(&textarea, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) && this.parse_error.take().is_some() {
                cx.notify();
            }
        });
        Self {
            textarea,
            parse_error: None,
            _sub,
        }
    }

    fn try_parse(&mut self, cx: &mut Context<Self>) -> Option<SavedRequest> {
        let raw = self.textarea.read(cx).value().to_string();
        match parse_curl_command(&raw) {
            Ok(parsed) => {
                self.parse_error = None;
                cx.notify();
                Some(parsed)
            }
            Err(err) => {
                self.parse_error = Some(err.to_string());
                cx.notify();
                None
            }
        }
    }
}

impl Render for ImportCurlContent {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .child(
                Textarea::new(&self.textarea)
                    .accessibility_id("import-curl-input")
                    .aria_label("cURL command"),
            )
            .when_some(self.parse_error.clone(), |this, msg| {
                this.child(div().id("import-curl-error").test_support().child(
                    Alert::error("import-curl-error-alert", msg).title("Invalid cURL command"),
                ))
            })
    }
}

/// Open a modal dialog to paste and validate a `curl ...` command into a new request.
pub fn open_import_curl_dialog(
    on_import: impl Fn(SavedRequest, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let content = cx.new(|cx| ImportCurlContent::new(window, cx));
    let content_for_focus = content.clone();
    let cb: ImportCallback = Rc::new(on_import);

    window.open_dialog(cx, move |dialog, _, _| {
        let content_for_body = content.clone();
        let content_for_submit = content.clone();
        let cb_for_submit = cb.clone();

        dialog
            .w(px(560.))
            .title("Import cURL")
            .child(content_for_body)
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("import-curl-cancel")
                            .ghost()
                            .label("Cancel")
                            .on_click(|_, window, cx| {
                                window.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("import-curl-submit")
                            .primary()
                            .label("Import")
                            .on_click(move |_, window, cx| {
                                if let Some(parsed) =
                                    content_for_submit.update(cx, |body, cx| body.try_parse(cx))
                                {
                                    window.close_dialog(cx);
                                    cb_for_submit(parsed, window, cx);
                                }
                            }),
                    ),
            )
    });
    window.defer(cx, move |window, cx| {
        content_for_focus
            .read(cx)
            .textarea
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Bounds, TestAppContext, WindowBounds, WindowOptions, div, px, size};
    use std::cell::RefCell;

    struct ImportHost;
    impl Render for ImportHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().id("import-host").size_full()
        }
    }

    #[gpui_kit::test]
    fn import_curl_validates_and_emits_parsed_request(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let imported: Rc<RefCell<Option<SavedRequest>>> = Rc::new(RefCell::new(None));
        let imported_ref = imported.clone();

        let (handle, _) = cx
            .update(|cx| {
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                            Default::default(),
                            size(px(800.), px(600.)),
                        ))),
                        ..Default::default()
                    },
                    cx,
                    |_, cx| cx.new(|_| ImportHost),
                )
            })
            .expect("open window");

        cx.update_window(handle, |_, window, cx| {
            open_import_curl_dialog(
                move |req, _, _| {
                    *imported_ref.borrow_mut() = Some(req);
                },
                window,
                cx,
            );
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx));

            // Empty command produces error Alert without closing dialog
            window.click("import-curl-submit", cx);
        })
        .unwrap();
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx));
            assert!(window.try_find("import-curl-error").is_some());

            window.click("input-state", cx);
            window.input(
                "curl -X POST https://example.com/items -d '{\"ok\":true}'",
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("import-curl-submit", cx);
        })
        .unwrap();
        cx.run_until_parked();

        let req = imported.borrow().clone().expect("imported request");
        assert_eq!(req.method, "POST");
        assert_eq!(req.url, "https://example.com/items");
    }
}
