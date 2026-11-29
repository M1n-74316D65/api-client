use crate::kv_editor::{
    KeyValueRow, KvEditorLabels, RowCallback, RowToggleCallback, UiCallback, render_kv_editor,
};
use api_core::types::{BodyKind, HttpMethod, SavedMultipartField};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Editor, EditorState, Input, InputState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{Select, SelectState};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Disableable as _, IconName, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    SharedString, Styled as _, div, relative, rems,
};

/// Retained multipart form-data row with a stable domain ID.
#[derive(Clone)]
pub struct MultipartRow {
    id: u64,
    key: Entity<InputState>,
    value: Entity<InputState>,
    is_file: bool,
    enabled: bool,
}

impl MultipartRow {
    pub fn new(
        id: u64,
        key: Entity<InputState>,
        value: Entity<InputState>,
        is_file: bool,
        enabled: bool,
    ) -> Self {
        Self {
            id,
            key,
            value,
            is_file,
            enabled,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn key_input(&self) -> &Entity<InputState> {
        &self.key
    }

    pub fn value_input(&self) -> &Entity<InputState> {
        &self.value
    }

    pub fn is_file(&self) -> bool {
        self.is_file
    }

    pub fn set_is_file(&mut self, is_file: bool) {
        self.is_file = is_file;
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn to_saved(&self, cx: &App) -> SavedMultipartField {
        SavedMultipartField::new(
            self.key.read(cx).value().to_string(),
            self.value.read(cx).value().to_string(),
            self.is_file,
            self.enabled,
        )
    }
}

pub struct BodyEditorProps<'a> {
    pub method: HttpMethod,
    pub body_kind: BodyKind,
    pub body_kind_select: &'a Entity<SelectState<SearchableVec<SharedString>>>,
    pub body_editor: &'a Entity<EditorState>,
    pub graphql_vars_editor: &'a Entity<EditorState>,
    pub form_rows: &'a [KeyValueRow],
    pub multipart_rows: &'a [MultipartRow],
    pub binary_path_input: &'a Entity<InputState>,
}

pub struct BodyEditorHandlers {
    pub on_format_json: UiCallback,
    pub on_fold_all: UiCallback,
    pub on_unfold_all: UiCallback,
    pub on_form_toggle: RowToggleCallback,
    pub on_form_remove: RowCallback,
    pub on_form_add: UiCallback,
    pub on_mp_toggle_enabled: RowToggleCallback,
    pub on_mp_toggle_file: RowToggleCallback,
    pub on_mp_pick_file: RowCallback,
    pub on_mp_remove: RowCallback,
    pub on_mp_add: UiCallback,
    pub on_binary_pick_file: UiCallback,
}

pub fn render_body_editor(
    props: BodyEditorProps<'_>,
    handlers: BodyEditorHandlers,
    cx: &App,
) -> AnyElement {
    let is_foldable = props.body_kind.is_foldable();
    let is_json = props.body_kind == BodyKind::Json;
    let on_fmt = handlers.on_format_json.clone();
    let on_fold = handlers.on_fold_all.clone();
    let on_unfold = handlers.on_unfold_all.clone();

    v_flex()
        .size_full()
        .min_h_0()
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap_2()
                .px_4()
                .py_1p5()
                .border_b_1()
                .border_color(cx.theme().border)
                .bg(cx.theme().secondary)
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(cx.theme().muted_foreground)
                                .child("Body"),
                        )
                        .child(
                            div().w(rems(11.)).child(
                                Select::new(props.body_kind_select)
                                    .id("body-kind-select")
                                    .xsmall()
                                    .accessibility_label("Request body mode"),
                            ),
                        )
                        .when(!props.method.supports_body(), |this| {
                            this.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "{} requests do not send a body.",
                                        props.method.as_str()
                                    )),
                            )
                        }),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .when(is_foldable, |this| {
                            this.child(
                                Button::new("body-fold-all")
                                    .ghost()
                                    .xsmall()
                                    .label("Fold all")
                                    .on_click(move |_, window, cx| on_fold(window, cx)),
                            )
                            .child(
                                Button::new("body-unfold-all")
                                    .ghost()
                                    .xsmall()
                                    .label("Unfold all")
                                    .on_click(move |_, window, cx| on_unfold(window, cx)),
                            )
                        })
                        .when(is_json, |this| {
                            this.child(
                                Button::new("format-body")
                                    .ghost()
                                    .xsmall()
                                    .label("Format JSON")
                                    .on_click(move |_, window, cx| on_fmt(window, cx)),
                            )
                        }),
                ),
        )
        .child(match props.body_kind {
            BodyKind::None => div()
                .id("body-none")
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_4()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("This request has no body.")
                .into_any_element(),
            BodyKind::Json | BodyKind::Xml | BodyKind::Text => div()
                .id("body-code-wrap")
                .flex_1()
                .min_h_0()
                .p_3()
                .child(
                    div()
                        .size_full()
                        .min_h_0()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(cx.theme().border)
                        .overflow_hidden()
                        .child(
                            Editor::new(props.body_editor)
                                .appearance(false)
                                .aria_label("Request body")
                                .h(relative(1.)),
                        ),
                )
                .into_any_element(),
            BodyKind::GraphQl => v_flex()
                .id("body-graphql-wrap")
                .flex_1()
                .min_h_0()
                .gap_3()
                .p_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(cx.theme().muted_foreground)
                                .child("Query"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .rounded(cx.theme().radius)
                                .border_1()
                                .border_color(cx.theme().border)
                                .overflow_hidden()
                                .child(
                                    Editor::new(props.body_editor)
                                        .appearance(false)
                                        .aria_label("GraphQL query")
                                        .h(relative(1.)),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .h(rems(9.))
                        .min_h_0()
                        .gap_1()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(cx.theme().muted_foreground)
                                .child("Variables (JSON)"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .rounded(cx.theme().radius)
                                .border_1()
                                .border_color(cx.theme().border)
                                .overflow_hidden()
                                .child(
                                    Editor::new(props.graphql_vars_editor)
                                        .appearance(false)
                                        .aria_label("GraphQL variables")
                                        .h(relative(1.)),
                                ),
                        ),
                )
                .into_any_element(),
            BodyKind::FormUrlEncoded => render_kv_editor(
                props.form_rows,
                KvEditorLabels {
                    scroll_id: "form-body-scroll",
                    prefix: "form-field",
                    helper: "Fields are URL-encoded as application/x-www-form-urlencoded.",
                    key_header: "Field",
                    add_id: "add-form-field",
                    add_label: "Add field",
                    toggle_aria: "Enable form field",
                },
                handlers.on_form_toggle,
                handlers.on_form_remove,
                handlers.on_form_add,
                cx,
            ),
            BodyKind::Multipart => render_multipart_editor(props.multipart_rows, &handlers, cx),
            BodyKind::Binary => {
                let on_pick = handlers.on_binary_pick_file;
                v_flex()
                    .id("body-binary-wrap")
                    .flex_1()
                    .gap_3()
                    .p_4()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Select a local file to stream as the raw request body."),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(props.binary_path_input)
                                        .id("binary-file-input")
                                        .aria_label("Binary body file path")
                                        .small(),
                                ),
                            )
                            .child(
                                Button::new("pick-binary-file")
                                    .outline()
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .label("Browse…")
                                    .on_click(move |_, window, cx| on_pick(window, cx)),
                            ),
                    )
                    .into_any_element()
            }
        })
        .into_any_element()
}

fn render_multipart_editor(
    rows: &[MultipartRow],
    handlers: &BodyEditorHandlers,
    cx: &App,
) -> AnyElement {
    let can_delete = rows.len() > 1;
    let mut row_elements = Vec::with_capacity(rows.len());

    for row in rows {
        let row_id = row.id();
        let on_toggle = handlers.on_mp_toggle_enabled.clone();
        let on_file_mode = handlers.on_mp_toggle_file.clone();
        let on_pick = handlers.on_mp_pick_file.clone();
        let on_remove = handlers.on_mp_remove.clone();
        let is_file = row.is_file();

        row_elements.push(
            h_flex()
                .id(("mp-row", row_id))
                .w_full()
                .min_w_0()
                .items_center()
                .gap_2()
                .px_3()
                .py_1()
                .border_b_1()
                .border_color(cx.theme().border)
                .child(
                    Checkbox::new(("mp-enabled", row_id))
                        .checked(row.is_enabled())
                        .accessibility_label("Enable multipart field")
                        .on_change(move |next, window, cx| on_toggle(row_id, *next, window, cx)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(row.key_input()).appearance(false).small()),
                )
                .child(Separator::vertical().h_4())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(row.value_input()).appearance(false).small()),
                )
                .child(
                    Button::new(("mp-kind", row_id))
                        .ghost()
                        .xsmall()
                        .label(if is_file { "File" } else { "Text" })
                        .on_click(move |_, window, cx| {
                            on_file_mode(row_id, !is_file, window, cx);
                        }),
                )
                .when(is_file, |this| {
                    this.child(
                        Button::new(("mp-pick", row_id))
                            .outline()
                            .xsmall()
                            .label("File…")
                            .on_click(move |_, window, cx| on_pick(row_id, window, cx)),
                    )
                })
                .child(
                    Button::new(("mp-delete", row_id))
                        .ghost()
                        .xsmall()
                        .icon(IconName::Delete)
                        .disabled(!can_delete)
                        .accessibility_label("Remove multipart field")
                        .on_click(move |_, window, cx| on_remove(row_id, window, cx)),
                )
                .into_any_element(),
        );
    }

    let on_add = handlers.on_mp_add.clone();
    div()
        .id("multipart-scroll")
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
                        .child("Fields are sent as multipart/form-data."),
                )
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .rounded(cx.theme().radius)
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().background)
                        .overflow_hidden()
                        .children(row_elements),
                )
                .child(
                    h_flex().pt_1().child(
                        Button::new("add-multipart-field")
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .label("Add field")
                            .on_click(move |_, window, cx| on_add(window, cx)),
                    ),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::IndexPath;
    use gpui_kit::component::searchable_list::SearchableVec;
    use gpui_kit::test::{TestQueryExt, TestWindowExt};
    use gpui_kit::{
        AppContext, Bounds, Context, Render, Subscription, TestAppContext, Window, WindowBounds,
        WindowOptions, px, size,
    };
    use std::rc::Rc;

    struct BodyHarness {
        kind: BodyKind,
        kind_select: Entity<SelectState<SearchableVec<SharedString>>>,
        body_editor: Entity<EditorState>,
        graphql_vars: Entity<EditorState>,
        binary_input: Entity<InputState>,
        _sub: Subscription,
    }

    impl BodyHarness {
        fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
            let items = SearchableVec::new(
                BodyKind::ALL
                    .iter()
                    .map(|k| SharedString::from(k.label()))
                    .collect::<Vec<_>>(),
            );
            let kind_select =
                cx.new(|cx| SelectState::new(items, Some(IndexPath::new(0)), window, cx));
            let body_editor = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language("json")
                    .folding(true)
                    .default_value("{\n  \"a\": 1\n}")
            });
            let graphql_vars = cx.new(|cx| EditorState::new(window, cx).language("json"));
            let binary_input = cx.new(|cx| InputState::new(window, cx));
            let _sub = cx.subscribe_in(
                &kind_select,
                window,
                |this,
                 state,
                 event: &gpui_kit::component::select::SelectEvent<SearchableVec<SharedString>>,
                 _,
                 cx| {
                    if matches!(event, gpui_kit::component::select::SelectEvent::Confirm(_))
                        && let Some(ix) = state.read(cx).selected_index(cx)
                    {
                        this.kind = BodyKind::from_index(ix.row);
                        let lang = this.kind.editor_language();
                        this.body_editor
                            .update(cx, |ed, cx| ed.set_highlighter(lang, cx));
                        cx.notify();
                    }
                },
            );
            Self {
                kind: BodyKind::None,
                kind_select,
                body_editor,
                graphql_vars,
                binary_input,
                _sub,
            }
        }
    }

    impl Render for BodyHarness {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let ed = self.body_editor.clone();
            let ed2 = self.body_editor.clone();
            render_body_editor(
                BodyEditorProps {
                    method: HttpMethod::Post,
                    body_kind: self.kind,
                    body_kind_select: &self.kind_select,
                    body_editor: &self.body_editor,
                    graphql_vars_editor: &self.graphql_vars,
                    form_rows: &[],
                    multipart_rows: &[],
                    binary_path_input: &self.binary_input,
                },
                BodyEditorHandlers {
                    on_format_json: Rc::new(|_, _| {}),
                    on_fold_all: Rc::new(move |_, cx| {
                        ed.update(cx, |s, cx| s.fold_all(cx));
                    }),
                    on_unfold_all: Rc::new(move |_, cx| {
                        ed2.update(cx, |s, cx| s.unfold_all(cx));
                    }),
                    on_form_toggle: Rc::new(|_, _, _, _| {}),
                    on_form_remove: Rc::new(|_, _, _| {}),
                    on_form_add: Rc::new(|_, _| {}),
                    on_mp_toggle_enabled: Rc::new(|_, _, _, _| {}),
                    on_mp_toggle_file: Rc::new(|_, _, _, _| {}),
                    on_mp_pick_file: Rc::new(|_, _, _| {}),
                    on_mp_remove: Rc::new(|_, _, _| {}),
                    on_mp_add: Rc::new(|_, _| {}),
                    on_binary_pick_file: Rc::new(|_, _| {}),
                },
                cx,
            )
        }
    }

    #[gpui_kit::test]
    fn body_editor_switches_modes_and_toggles_fold_controls(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (handle, harness) = cx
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
                    |window, cx| cx.new(|cx| BodyHarness::new(window, cx)),
                )
            })
            .expect("open window");

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("body-kind-select").visible());
            assert!(window.try_find("body-fold-all").is_none());
            assert!(window.try_find("format-body").is_none());

            // Switch to JSON mode
            harness.update(cx, |h, cx| {
                h.kind = BodyKind::Json;
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.find("body-fold-all").visible());
            assert!(window.find("body-unfold-all").visible());
            assert!(window.find("format-body").visible());
            window.click("body-fold-all", cx);
            window.click("body-unfold-all", cx);

            // Switch to GraphQL mode
            harness.update(cx, |h, cx| {
                h.kind = BodyKind::GraphQl;
                cx.notify();
            });
            window.render_frame(cx);
            assert!(window.find_by_label("GraphQL query").visible());
            assert!(window.find_by_label("GraphQL variables").visible());
            assert!(window.try_find("format-body").is_none());
        })
        .unwrap();
    }
}
