use api_core::types::SavedKeyValue;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::list::{ListDelegate, ListItem, ListState};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::separator::Separator;
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Disableable as _, IconName, IndexPath, Sizable as _, h_flex, v_flex};
use gpui_kit::*;
use std::rc::Rc;

pub const COMMON_HTTP_HEADERS: &[&str] = &[
    "Accept",
    "Accept-Encoding",
    "Accept-Language",
    "Authorization",
    "Cache-Control",
    "Content-Type",
    "Cookie",
    "If-Match",
    "If-None-Match",
    "Origin",
    "Referer",
    "User-Agent",
    "X-API-Key",
    "X-Correlation-ID",
    "X-Request-ID",
];

pub const COMMON_MIME_TYPES: &[&str] = &[
    "application/json",
    "application/xml",
    "application/x-www-form-urlencoded",
    "application/octet-stream",
    "application/pdf",
    "multipart/form-data",
    "text/plain",
    "text/html",
    "text/csv",
    "*/*",
];

/// List delegate backing `Input::list(...)` autocomplete suggestions.
pub struct SuggestionDelegate {
    input: Entity<InputState>,
    all_items: Vec<SharedString>,
    filtered: Vec<SharedString>,
    selected_index: Option<IndexPath>,
}

impl SuggestionDelegate {
    pub fn new(input: Entity<InputState>, items: &[&str]) -> Self {
        let all_items: Vec<SharedString> = items.iter().map(|s| SharedString::from(*s)).collect();
        let filtered = all_items.clone();
        Self {
            input,
            all_items,
            filtered,
            selected_index: None,
        }
    }
}

impl ListDelegate for SuggestionDelegate {
    type Item = ListItem;

    fn perform_search(
        &mut self,
        query: &str,
        _window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Task<()> {
        let needle = query.trim().to_ascii_lowercase();
        self.filtered = if needle.is_empty() {
            self.all_items.clone()
        } else {
            self.all_items
                .iter()
                .filter(|item| item.to_ascii_lowercase().contains(&needle))
                .cloned()
                .collect()
        };
        self.selected_index = if self.filtered.is_empty() {
            None
        } else {
            Some(IndexPath::default())
        };
        cx.notify();
        Task::ready(())
    }

    fn items_count(&self, _section: usize, _cx: &App) -> usize {
        self.filtered.len()
    }

    fn render_item(
        &mut self,
        ix: IndexPath,
        _window: &mut Window,
        _cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let label = self.filtered.get(ix.row)?.clone();
        Some(
            ListItem::new(("suggestion", ix.row))
                .selected(self.selected_index == Some(ix))
                .child(label),
        )
    }

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        self.selected_index = ix;
        cx.notify();
    }

    fn confirm(
        &mut self,
        _secondary: bool,
        window: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        if let Some(ix) = self.selected_index
            && let Some(val) = self.filtered.get(ix.row).cloned()
        {
            self.input.update(cx, |input, cx| {
                input.set_value(val, window, cx);
            });
        }
    }
}

/// Retained key-value row with a stable domain ID for GPUI element identity.
#[derive(Clone)]
pub struct KeyValueRow {
    id: u64,
    key: Entity<InputState>,
    value: Entity<InputState>,
    enabled: bool,
    key_suggestions: Option<Entity<ListState<SuggestionDelegate>>>,
    value_suggestions: Option<Entity<ListState<SuggestionDelegate>>>,
}

impl KeyValueRow {
    pub fn new(
        id: u64,
        key: Entity<InputState>,
        value: Entity<InputState>,
        enabled: bool,
        with_header_suggestions: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let (key_suggestions, value_suggestions) = if with_header_suggestions {
            let k_input = key.clone();
            let v_input = value.clone();
            let ks = cx.new(|cx| {
                ListState::new(
                    SuggestionDelegate::new(k_input, COMMON_HTTP_HEADERS),
                    window,
                    cx,
                )
            });
            let vs = cx.new(|cx| {
                ListState::new(
                    SuggestionDelegate::new(v_input, COMMON_MIME_TYPES),
                    window,
                    cx,
                )
            });
            (Some(ks), Some(vs))
        } else {
            (None, None)
        };

        Self {
            id,
            key,
            value,
            enabled,
            key_suggestions,
            value_suggestions,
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

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn key_value(&self, cx: &App) -> SharedString {
        self.key.read(cx).value()
    }

    pub fn value_value(&self, cx: &App) -> SharedString {
        self.value.read(cx).value()
    }
}

pub fn collect_kv_saved(rows: &[KeyValueRow], cx: &App) -> Vec<SavedKeyValue> {
    rows.iter()
        .filter_map(|row| {
            let key = row.key_value(cx).to_string();
            let value = row.value_value(cx).to_string();
            if key.trim().is_empty() && value.trim().is_empty() {
                None
            } else {
                Some(SavedKeyValue::new(key, value, row.is_enabled()))
            }
        })
        .collect()
}

pub fn enabled_kv_pairs(rows: &[KeyValueRow], cx: &App) -> Vec<(String, String)> {
    rows.iter()
        .filter(|row| row.is_enabled())
        .map(|row| {
            (
                row.key_value(cx).to_string(),
                row.value_value(cx).to_string(),
            )
        })
        .filter(|(k, _)| !k.trim().is_empty())
        .collect()
}

pub type UiCallback = Rc<dyn Fn(&mut Window, &mut App)>;
pub type RowCallback = Rc<dyn Fn(u64, &mut Window, &mut App)>;
pub type RowToggleCallback = Rc<dyn Fn(u64, bool, &mut Window, &mut App)>;

#[derive(Clone, Copy)]
pub struct KvEditorLabels {
    pub scroll_id: &'static str,
    pub prefix: &'static str,
    pub helper: &'static str,
    pub key_header: &'static str,
    pub add_id: &'static str,
    pub add_label: &'static str,
    pub toggle_aria: &'static str,
}

pub fn render_kv_editor(
    rows: &[KeyValueRow],
    labels: KvEditorLabels,
    on_toggle: RowToggleCallback,
    on_remove: RowCallback,
    on_add: UiCallback,
    cx: &App,
) -> AnyElement {
    let can_delete = rows.len() > 1;
    let mut row_elements = Vec::with_capacity(rows.len());

    for row in rows {
        let row_id = row.id();
        let on_toggle_row = on_toggle.clone();
        let on_remove_row = on_remove.clone();

        let mut key_el = Input::new(row.key_input()).appearance(false).small();
        if let Some(list) = &row.key_suggestions {
            key_el = key_el.list(list);
        }

        let mut val_el = Input::new(row.value_input()).appearance(false).small();
        if let Some(list) = &row.value_suggestions {
            val_el = val_el.list(list);
        }

        row_elements.push(
            h_flex()
                .id((labels.prefix, row_id))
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
                    Checkbox::new(ElementId::Name(
                        format!("{}-enabled-{row_id}", labels.prefix).into(),
                    ))
                    .checked(row.is_enabled())
                    .accessibility_label(labels.toggle_aria)
                    .on_change(move |next, window, cx| {
                        on_toggle_row(row_id, *next, window, cx);
                    }),
                )
                .child(div().flex_1().min_w_0().child(key_el))
                .child(Separator::vertical().h_4())
                .child(div().flex_1().min_w_0().child(val_el))
                .child(
                    Button::new(ElementId::Name(
                        format!("{}-delete-{row_id}", labels.prefix).into(),
                    ))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Delete)
                    .disabled(!can_delete)
                    .tooltip("Remove row")
                    .accessibility_label("Remove row")
                    .on_click(move |_, window, cx| {
                        on_remove_row(row_id, window, cx);
                    }),
                )
                .into_any_element(),
        );
    }

    div()
        .id(labels.scroll_id)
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
                        .child(labels.helper),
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
                                        .child(labels.key_header),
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
                        Button::new(labels.add_id)
                            .ghost()
                            .small()
                            .icon(IconName::Plus)
                            .label(labels.add_label)
                            .on_click(move |_, window, cx| {
                                on_add(window, cx);
                            }),
                    ),
                ),
        )
        .into_any_element()
}
