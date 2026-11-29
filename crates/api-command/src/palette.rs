use api_core::types::HttpMethod;
use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::{IconName, IndexPath, WindowExt as _};
use gpui_kit::{
    App, AppContext as _, ParentElement as _, SharedString, Styled as _, Window, px, rems,
};
use std::path::PathBuf;
use std::rc::Rc;

/// Built-in global commands selectable from the command palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteCommand {
    NewRequest,
    SaveRequest,
    SendRequest,
    OpenFolder,
    ImportCurl,
    CopyAsCurl,
    ToggleSidebar,
    ToggleSplitLayout,
    ToggleTheme,
    OpenSettings,
    ZoomIn,
    ZoomOut,
    ResetZoom,
}

/// Collection request entry surfaced in the command palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteRequestItem {
    pub path: PathBuf,
    pub name: String,
    pub method: HttpMethod,
}

/// Environment profile entry surfaced in the command palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteEnvItem {
    pub name: Option<String>,
    pub label: String,
    pub active: bool,
}

/// Result selected from the command palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteSelection {
    OpenRequest(PathBuf),
    SelectEnv(Option<String>),
    RunCommand(PaletteCommand),
}

type SelectionCallback = Rc<dyn Fn(PaletteSelection, &mut Window, &mut App)>;

struct ActionSpec {
    label: &'static str,
    keywords: &'static [&'static str],
    icon: IconName,
    cmd: PaletteCommand,
}

const ACTION_SPECS: &[ActionSpec] = &[
    ActionSpec {
        label: "New Request Tab",
        keywords: &["tab", "new", "blank", "create"],
        icon: IconName::Plus,
        cmd: PaletteCommand::NewRequest,
    },
    ActionSpec {
        label: "Save Request",
        keywords: &["save", "write", "disk"],
        icon: IconName::File,
        cmd: PaletteCommand::SaveRequest,
    },
    ActionSpec {
        label: "Send Request",
        keywords: &["run", "execute", "http"],
        icon: IconName::ArrowRight,
        cmd: PaletteCommand::SendRequest,
    },
    ActionSpec {
        label: "Open Collection Folder…",
        keywords: &["folder", "directory", "workspace"],
        icon: IconName::FolderOpen,
        cmd: PaletteCommand::OpenFolder,
    },
    ActionSpec {
        label: "Import cURL…",
        keywords: &["curl", "paste", "import"],
        icon: IconName::Inbox,
        cmd: PaletteCommand::ImportCurl,
    },
    ActionSpec {
        label: "Copy Request as cURL",
        keywords: &["curl", "copy", "clipboard"],
        icon: IconName::Copy,
        cmd: PaletteCommand::CopyAsCurl,
    },
    ActionSpec {
        label: "Toggle Sidebar",
        keywords: &["panel", "sidebar", "hide", "show"],
        icon: IconName::PanelLeft,
        cmd: PaletteCommand::ToggleSidebar,
    },
    ActionSpec {
        label: "Toggle Split Layout",
        keywords: &["split", "horizontal", "vertical", "layout"],
        icon: IconName::LayoutDashboard,
        cmd: PaletteCommand::ToggleSplitLayout,
    },
    ActionSpec {
        label: "Toggle Theme",
        keywords: &["dark", "light", "appearance"],
        icon: IconName::Palette,
        cmd: PaletteCommand::ToggleTheme,
    },
    ActionSpec {
        label: "Settings…",
        keywords: &["preferences", "config", "options"],
        icon: IconName::Settings,
        cmd: PaletteCommand::OpenSettings,
    },
    ActionSpec {
        label: "Zoom In UI",
        keywords: &["zoom", "larger", "font"],
        icon: IconName::Plus,
        cmd: PaletteCommand::ZoomIn,
    },
    ActionSpec {
        label: "Zoom Out UI",
        keywords: &["zoom", "smaller", "font"],
        icon: IconName::Minus,
        cmd: PaletteCommand::ZoomOut,
    },
    ActionSpec {
        label: "Reset UI Zoom",
        keywords: &["zoom", "reset", "default"],
        icon: IconName::Undo,
        cmd: PaletteCommand::ResetZoom,
    },
];

/// Open the modal Command Palette dialog (`Cmd/Ctrl+K`).
pub fn open_command_palette(
    requests: Vec<PaletteRequestItem>,
    environments: Vec<PaletteEnvItem>,
    on_select: impl Fn(PaletteSelection, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let command_state = cx.new(|cx| CommandState::new(window, cx));
    let state_for_focus = command_state.clone();
    let callback: SelectionCallback = Rc::new(on_select);

    // Precompute index-to-selection mapping mirroring the groups below.
    let mut sections: Vec<Vec<PaletteSelection>> = Vec::new();
    if !requests.is_empty() {
        sections.push(
            requests
                .iter()
                .map(|r| PaletteSelection::OpenRequest(r.path.clone()))
                .collect(),
        );
    }
    if !environments.is_empty() {
        sections.push(
            environments
                .iter()
                .map(|e| PaletteSelection::SelectEnv(e.name.clone()))
                .collect(),
        );
    }
    sections.push(
        ACTION_SPECS
            .iter()
            .map(|spec| PaletteSelection::RunCommand(spec.cmd))
            .collect(),
    );

    let sections = Rc::new(sections);

    window.open_dialog(cx, move |dialog, _, _| {
        let mut cmd = Command::new(&command_state)
            .bordered(false)
            .highlight_matches(true)
            .max_h(rems(22.0))
            .placeholder("Type a command, request name, or environment…");

        if !requests.is_empty() {
            let mut req_group = CommandGroup::new().label("Requests");
            for req in &requests {
                let label: SharedString = format!("{}  {}", req.method.as_str(), req.name).into();
                req_group = req_group.item(
                    CommandItem::new()
                        .label(label)
                        .keywords([req.method.as_str(), req.path.to_string_lossy().as_ref()])
                        .icon(IconName::File),
                );
            }
            cmd = cmd.group(req_group);
        }

        if !environments.is_empty() {
            let mut env_group = CommandGroup::new().label("Environments");
            for env in &environments {
                env_group = env_group.item(
                    CommandItem::new()
                        .label(env.label.clone())
                        .keywords(["env", "environment"])
                        .icon(IconName::Globe)
                        .checked(env.active),
                );
            }
            cmd = cmd.group(env_group);
        }

        let mut action_group = CommandGroup::new().label("Actions");
        for spec in ACTION_SPECS {
            action_group = action_group.item(
                CommandItem::new()
                    .label(spec.label)
                    .keywords(spec.keywords.iter().copied())
                    .icon(spec.icon.clone()),
            );
        }
        cmd = cmd.group(action_group);

        let sections_for_confirm = sections.clone();
        let cb = callback.clone();
        cmd = cmd
            .on_confirm(move |ix: IndexPath, window, cx| {
                window.close_dialog(cx);
                if let Some(selection) = sections_for_confirm
                    .get(ix.section)
                    .and_then(|rows| rows.get(ix.row))
                {
                    cb(selection.clone(), window, cx);
                }
            })
            .on_cancel(|window, cx| {
                window.close_dialog(cx);
            });

        dialog.w(px(560.)).p_0().child(cmd)
    });
    window.defer(cx, move |window, cx| {
        state_for_focus.update(cx, |state, cx| state.focus(window, cx));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        Bounds, InteractiveElement as _, Render, TestAppContext, WindowBounds, WindowOptions, div,
        px, size,
    };
    use std::cell::RefCell;

    struct PaletteHost;
    impl Render for PaletteHost {
        fn render(
            &mut self,
            _: &mut Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            div().id("palette-host").size_full()
        }
    }

    #[gpui_kit::test]
    fn palette_filters_confirms_and_cancels(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let picked: Rc<RefCell<Option<PaletteSelection>>> = Rc::new(RefCell::new(None));
        let picked_ref = picked.clone();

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
                    |_, cx| cx.new(|_| PaletteHost),
                )
            })
            .expect("open window");

        cx.update_window(handle, |_, window, cx| {
            open_command_palette(
                vec![PaletteRequestItem {
                    path: PathBuf::from("users/list.json"),
                    name: "List Users".into(),
                    method: HttpMethod::Get,
                }],
                vec![PaletteEnvItem {
                    name: Some("staging".into()),
                    label: "staging (.env.staging)".into(),
                    active: false,
                }],
                move |sel, _, _| {
                    *picked_ref.borrow_mut() = Some(sel);
                },
                window,
                cx,
            );
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx));
        })
        .unwrap();
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.input("Toggle Sidebar", cx);
        })
        .unwrap();
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press("enter", cx);
        })
        .unwrap();
        cx.run_until_parked();

        assert_eq!(
            *picked.borrow(),
            Some(PaletteSelection::RunCommand(PaletteCommand::ToggleSidebar))
        );

        cx.update_window(handle, |_, window, cx| {
            assert!(!window.has_active_dialog(cx));
            open_command_palette(Vec::new(), Vec::new(), |_, _, _| {}, window, cx);
            window.render_frame(cx);
            assert!(window.has_active_dialog(cx));
        })
        .unwrap();
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press("escape", cx);
        })
        .unwrap();
        cx.run_until_parked();

        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(!window.has_active_dialog(cx));
        })
        .unwrap();
    }
}
