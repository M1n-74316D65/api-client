use gpui_kit::component::diff::{Diff, DiffFile, DiffState};
use gpui_kit::component::empty::{
    Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle,
};
use gpui_kit::component::theme::ActiveTheme as _;
use gpui_kit::component::{Icon, IconName, WindowExt as _};
use gpui_kit::{
    App, AppContext as _, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, Window, div, rems,
};
use std::path::Path;

/// Opens a right-hand `Sheet` displaying the parsed unified Git diff for `path`.
pub fn open_git_diff_sheet(
    path: &Path,
    staged: bool,
    patch: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let title = format!(
        "{} ({})",
        path.display(),
        if staged { "Staged" } else { "Working tree" }
    );
    let parsed_files = if patch.trim().is_empty() {
        Vec::new()
    } else {
        DiffFile::parse(patch).unwrap_or_default()
    };

    let diff_state: Option<Entity<DiffState>> = if parsed_files.is_empty() {
        None
    } else {
        Some(cx.new(|cx| DiffState::new(parsed_files, cx)))
    };

    let fallback = patch.to_string();
    window.open_sheet(cx, move |sheet, _, cx| {
        let content = if let Some(state) = &diff_state {
            div()
                .id("git-diff-sheet-body")
                .size_full()
                .min_h_0()
                .child(Diff::new(state).soft_wrap(true).h_full())
                .into_any_element()
        } else if fallback.trim().is_empty() {
            div()
                .id("git-diff-empty")
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(
                    Empty::new().header(
                        EmptyHeader::new()
                            .media(
                                EmptyMedia::new()
                                    .with_variant(EmptyMediaVariant::Icon)
                                    .child(Icon::new(IconName::FileText)),
                            )
                            .title(EmptyTitle::new().child("No line diff available"))
                            .description(
                                EmptyDescription::new()
                                    .child("This file has no textual changes to display."),
                            ),
                    ),
                )
                .into_any_element()
        } else {
            div()
                .p_4()
                .text_xs()
                .font_family(cx.theme().mono_font_family.clone())
                .child(fallback.clone())
                .into_any_element()
        };

        sheet.title(title.clone()).size(rems(46.)).child(content)
    });
}
