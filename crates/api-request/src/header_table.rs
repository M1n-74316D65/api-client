use gpui_kit::component::table::{Column, ColumnSort, TableDelegate, TableState};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::{
    App, Context, FontWeight, IntoElement, ParentElement as _, SharedString, Styled as _, Window,
    div,
};

/// Virtualized, sortable `TableDelegate` backing Response Headers and Cookies `DataTable`s.
pub struct KeyValueTableDelegate {
    columns: Vec<Column>,
    original_rows: Vec<Vec<SharedString>>,
    rows: Vec<Vec<SharedString>>,
}

impl KeyValueTableDelegate {
    pub fn new_two_col(col_a: impl Into<SharedString>, col_b: impl Into<SharedString>) -> Self {
        Self {
            columns: vec![
                Column::new("col-0", col_a).sortable(),
                Column::new("col-1", col_b).sortable(),
            ],
            original_rows: Vec::new(),
            rows: Vec::new(),
        }
    }

    pub fn new_three_col(
        col_a: impl Into<SharedString>,
        col_b: impl Into<SharedString>,
        col_c: impl Into<SharedString>,
    ) -> Self {
        Self {
            columns: vec![
                Column::new("col-0", col_a).sortable(),
                Column::new("col-1", col_b).sortable(),
                Column::new("col-2", col_c).sortable(),
            ],
            original_rows: Vec::new(),
            rows: Vec::new(),
        }
    }

    pub fn set_rows(&mut self, rows: Vec<Vec<SharedString>>) {
        self.original_rows = rows.clone();
        self.rows = rows;
        for col in &mut self.columns {
            col.sort = Some(ColumnSort::Default);
        }
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }
}

impl TableDelegate for KeyValueTableDelegate {
    fn columns_count(&self, _cx: &App) -> usize {
        self.columns.len()
    }

    fn rows_count(&self, _cx: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col_ix: usize, _cx: &App) -> Column {
        self.columns[col_ix].clone()
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        for (ix, col) in self.columns.iter_mut().enumerate() {
            col.sort = Some(if ix == col_ix {
                sort
            } else {
                ColumnSort::Default
            });
        }

        match sort {
            ColumnSort::Default => {
                self.rows = self.original_rows.clone();
            }
            ColumnSort::Ascending => {
                self.rows.sort_by(|a, b| {
                    let av = a
                        .get(col_ix)
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    let bv = b
                        .get(col_ix)
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    av.cmp(&bv)
                });
            }
            ColumnSort::Descending => {
                self.rows.sort_by(|a, b| {
                    let av = a
                        .get(col_ix)
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    let bv = b
                        .get(col_ix)
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    bv.cmp(&av)
                });
            }
        }
        cx.notify();
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let val = self
            .rows
            .get(row_ix)
            .and_then(|r| r.get(col_ix))
            .cloned()
            .unwrap_or_default();

        let is_key_col = col_ix == 0;
        div()
            .w_full()
            .min_w_0()
            .text_xs()
            .when_else(
                is_key_col,
                |d| {
                    d.font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                },
                |d| d.text_color(cx.theme().muted_foreground),
            )
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(val)
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _cx: &App) -> Option<SharedString> {
        self.rows.get(row_ix).and_then(|r| r.get(col_ix)).cloned()
    }
}

trait WhenElseExt: Sized {
    fn when_else(
        self,
        condition: bool,
        then: impl FnOnce(Self) -> Self,
        else_fn: impl FnOnce(Self) -> Self,
    ) -> Self {
        if condition { then(self) } else { else_fn(self) }
    }
}

impl<T> WhenElseExt for T {}
