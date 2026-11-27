//! Pure projection of `App` into what Slint draws. The bridge diffs these against the
//! previous projection and sets Slint properties / replaces small `VecModel`s.
//!
//! 100k rows: the projection never contains the listing. `ItemAreaView::cells` holds only
//! the visible window (~40-120 cells). The listing stays in core as `Vec<Arc<Entry>>`.
use crate::command::{Command, Icon, MenuId};
use crate::state::{App, PaneId, TabId};
use crate::viewmode::{Rect, ViewMode};

#[derive(Clone, Debug, PartialEq)]
pub struct AppView {
    pub dark: bool,
    pub title_bar: Vec<ButtonView>,
    pub tree: TreeView,
    pub panes: Vec<PaneView>,
    pub split: u8,
    pub col_ratio: f32,
    pub row_ratio: f32,
    pub status: StatusBarView,
    pub update_bar: Option<String>,
    pub crash_bar: Option<String>,
    pub settings: Option<SettingsPanelView>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ButtonView {
    pub cmd: Command,
    pub icon: Icon,
    pub tooltip: String,
    pub enabled: bool,
    pub checked: bool,
    pub menu: Option<MenuId>,
}

impl PartialEq for Icon {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Icon::Glyph(a), Icon::Glyph(b)) => a == b,
            (Icon::Path(a), Icon::Path(b)) => a == b,
            (Icon::None, Icon::None) => true,
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaneView {
    pub id: PaneId,
    pub active: bool,
    pub tabs: Vec<TabChipView>,
    pub toolbar: Vec<ButtonView>,
    pub toolbar_folded: Vec<u8>,
    pub address: AddressView,
    pub columns: Option<[f32; 4]>,
    pub sort_indicator: Option<(u8, bool)>,
    pub area: ItemAreaView,
    pub empty_text: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabChipView {
    pub id: TabId,
    pub title: String,
    pub tooltip: Option<String>,
    pub active: bool,
    pub pinned: bool,
    pub closable: bool,
    pub editing: bool,
    pub width: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AddressView {
    pub editing: bool,
    pub text: String,
    pub segments: Vec<(String, String, bool)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemAreaView {
    pub tab: TabId,
    pub mode: ViewMode,
    pub content_size: (f32, f32),
    pub cells: Vec<CellView>,
    pub marquee: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CellKind {
    Entry,
    GroupHeader { label: String, count: usize, collapsed: bool },
}

/// Strings are cloned `Arc<str>` from the entry: no reformatting per frame.
#[derive(Clone, Debug, PartialEq)]
pub struct CellView {
    pub kind: CellKind,
    pub rect: Rect,
    pub name: String,
    pub size: String,
    pub modified: String,
    pub type_name: String,
    pub selected: bool,
    pub focused: bool,
    pub renaming: bool,
    /// Key into the bridge's image cache (pointer identity of `Pixels`).
    pub image: Option<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatusBarView {
    pub left: String,
    pub right: String,
    pub error: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeView {
    pub visible: bool,
    pub width: f32,
    /// Flattened visible rows (depth, label, glyph, expandable, expanded, selected, editing).
    pub rows: Vec<TreeRowView>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TreeRowView {
    pub node: crate::state::NodeId,
    pub depth: u16,
    pub label: String,
    pub glyph: char,
    pub accent: bool,
    pub bold: bool,
    pub expandable: bool,
    pub expanded: bool,
    pub selected: bool,
    pub editing: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsPanelView {
    pub rows: Vec<SettingRowView>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettingRowView {
    Heading(&'static str),
    Radio { key: &'static str, options: Vec<(&'static str, &'static str, bool)>, enabled: bool },
    Check { key: &'static str, label: &'static str, checked: bool },
    Text { key: &'static str, text: String, enabled: bool, error: Option<String> },
    Combo { key: &'static str, options: Vec<&'static str>, selected: usize },
    Button { cmd: Command, label: &'static str, enabled: bool },
    Note(String),
}

/// Native popup content. Rows are commands; the bridge maps the picked row back.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuView {
    pub id: MenuId,
    pub rows: Vec<MenuRowView>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuRowView {
    Item { cmd: Command, label: String, checked: bool, enabled: bool, image: Option<usize> },
    Separator,
    Submenu { label: String, rows: Vec<MenuRowView> },
}

pub fn project(app: &App) -> AppView {
    todo!()
}

/// Window status bar. 04 불확실 1 (current app shows nothing because of a binding error)
/// is decided here and only here: render the active tab's line, or render empty.
pub fn status_bar(app: &App) -> StatusBarView {
    todo!()
}

pub fn menu(app: &App, id: MenuId, target: crate::msg::Target) -> MenuView {
    todo!()
}
