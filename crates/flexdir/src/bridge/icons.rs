//! How mockup d1 draws a toolbar button: its own 16x16 line icon instead of the core's icon
//! font glyph, and the name tests and UI Automation find the button by.
use flexdir_core::command::{Command, Icon, MenuId};
use flexdir_core::view::{ButtonAction, ButtonView};
use flexdir_core::viewmode::ViewMode;

use crate::ui;

struct Face {
    id: &'static str,
    path: &'static str,
    filled: bool,
}

const fn line(id: &'static str, path: &'static str) -> Option<Face> {
    Some(Face {
        id,
        path,
        filled: false,
    })
}

const fn solid(id: &'static str, path: &'static str) -> Option<Face> {
    Some(Face {
        id,
        path,
        filled: true,
    })
}

fn face(action: ButtonAction) -> Option<Face> {
    use ButtonAction::{Open, Run};
    match action {
        Run(Command::GoBack) => line("nav-back", "M13 8 H3.5 M7.5 4 L3.5 8 l4 4"),
        Run(Command::GoForward) => line("nav-forward", "M3 8 h9.5 M8.5 4 l4 4 -4 4"),
        Run(Command::GoUp) => line("nav-up", "M8 13 V3.5 M4 7.5 l4 -4 4 4"),
        Run(Command::Refresh) => line(
            "nav-refresh",
            "M13 9 a5 5 0 1 1 -1.3 -4.4 M12.2 2 v3.2 H9",
        ),
        Run(Command::OpenInEditor) => solid(
            "tool-editor",
            "M11.4 1.4 L5.5 6.8 3 4.9 1.8 5.5 v5 l1.2 0.6 2.5 -1.9 5.9 5.4 2.8 -1.3 V2.7 z M11.4 5 v6 L7.4 8 z",
        ),
        Run(Command::OpenInTerminal) => line("tool-terminal", "M3 4.5 L6.5 8 3 11.5 M8 12 h5"),
        Run(Command::ViewAs(ViewMode::Details)) => line(
            "view-details",
            "M5.5 4 h8 M5.5 8 h8 M5.5 12 h8 M2.5 4 h0.6 M2.5 8 h0.6 M2.5 12 h0.6",
        ),
        Run(Command::ViewAs(ViewMode::List)) => line(
            "view-list",
            "M2.5 4.5 h4 M2.5 8 h4 M2.5 11.5 h4 M9.5 4.5 h4 M9.5 8 h4 M9.5 11.5 h4",
        ),
        Run(Command::ViewAs(ViewMode::Tiles)) => line(
            "view-tiles",
            "M2 2.5 h4.5 v4.5 h-4.5 z M2 9 h4.5 v4.5 h-4.5 z M8.5 3.8 h5 M8.5 5.8 h3 M8.5 10.3 h5 M8.5 12.3 h3",
        ),
        Run(Command::ViewAs(ViewMode::LargeIcons)) => {
            line("view-large", "M2.5 2 h11 v8.5 h-11 z M5 13.2 h6")
        }
        Open(MenuId::GroupBy) => line(
            "tool-group",
            "M2.5 3 h5 M4.5 5.5 h9 M4.5 8 h9 M2.5 10.5 h5 M4.5 13 h9",
        ),
        Open(MenuId::KnownFolders) => line(
            "tool-known",
            "M1.8 4.2 c0 -0.6 0.4 -1 1 -1 h3.1 l1.4 1.5 h5.9 c0.6 0 1 0.4 1 1 v6.6 c0 0.6 -0.4 1 -1 1 H2.8 c-0.6 0 -1 -0.4 -1 -1 z",
        ),
        Open(MenuId::More) => solid(
            "tool-more",
            "M2.5 8 a1 1 0 1 0 2 0 a1 1 0 1 0 -2 0 z M7 8 a1 1 0 1 0 2 0 a1 1 0 1 0 -2 0 z M11.5 8 a1 1 0 1 0 2 0 a1 1 0 1 0 -2 0 z",
        ),
        _ => None,
    }
}

/// The `index`-th item of the projected toolbar as a button. One the mockup has no icon for
/// is drawn with the core's own.
pub(super) fn button(index: usize, button: &ButtonView) -> ui::ToolItem {
    let mut item = ui::ToolItem {
        index: i32::try_from(index).unwrap_or(i32::MAX),
        id: "tool".into(),
        tooltip: button.tooltip.as_str().into(),
        enabled: button.enabled,
        checked: button.checked,
        // The mockup marks these two with a chevron; `···` opens a menu without one.
        dropdown: matches!(
            button.action,
            ButtonAction::Open(MenuId::GroupBy | MenuId::KnownFolders)
        ),
        ..Default::default()
    };
    match (face(button.action), button.icon) {
        (Some(face), _) => {
            item.id = face.id.into();
            item.path = face.path.into();
            item.filled = face.filled;
        }
        (None, Icon::Glyph(c)) => item.glyph = String::from(c).into(),
        (None, Icon::Path(path)) => {
            item.path = path.into();
            item.filled = true;
            item.fitted = true;
        }
        (None, Icon::None) => {}
    }
    item
}

pub(super) fn separator(index: usize) -> ui::ToolItem {
    ui::ToolItem {
        index: i32::try_from(index).unwrap_or(i32::MAX),
        separator: true,
        ..Default::default()
    }
}
