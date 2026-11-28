//! Pure projection of `App` into what Slint draws. The bridge diffs these against the
//! previous projection and sets Slint properties / replaces small `VecModel`s.
//!
//! 100k rows: the projection never contains the listing. `ItemAreaView::cells` holds only
//! the visible window (~40-120 cells). The listing stays in core as `Vec<Arc<Entry>>`.
use crate::command::{Command, Icon, MenuId};
use crate::item::Entry;
use crate::msg::Target;
use crate::settings::is_dark;
use crate::sort::SortKey;
use crate::state::{App, Nav, NodeId, Pane, PaneId, Status, Tab, TabId};
use crate::update::listing;
use crate::viewmode::{self, Grid, Rect, Slot, ViewMode};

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

#[derive(Clone, Debug, PartialEq)]
pub struct PaneView {
    pub id: PaneId,
    pub active: bool,
    pub tabs: Vec<TabChipView>,
    pub toolbar: Vec<ButtonView>,
    pub toolbar_folded: Vec<u8>,
    pub address: AddressView,
    /// Details column widths (name, size, type, modified); `None` in the other modes.
    pub columns: Option<[f32; 4]>,
    /// Details column carrying the sort arrow, and whether it points down.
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
    /// Breadcrumb cells, root first: (label, path a click opens, is the first cell).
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
    GroupHeader {
        label: String,
        count: usize,
        collapsed: bool,
    },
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
    pub node: NodeId,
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
    Radio {
        key: &'static str,
        options: Vec<(&'static str, &'static str, bool)>,
        enabled: bool,
    },
    Check {
        key: &'static str,
        label: &'static str,
        checked: bool,
    },
    Text {
        key: &'static str,
        text: String,
        enabled: bool,
        error: Option<String>,
    },
    Combo {
        key: &'static str,
        options: Vec<&'static str>,
        selected: usize,
    },
    Button {
        cmd: Command,
        label: &'static str,
        enabled: bool,
    },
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
    Item {
        cmd: Command,
        label: String,
        checked: bool,
        enabled: bool,
        image: Option<usize>,
    },
    Separator,
    Submenu {
        label: String,
        rows: Vec<MenuRowView>,
    },
}

/// Shown in the item area of an empty folder; the status bar says `빈 폴더` on its own.
const EMPTY_FOLDER_TEXT: &str = "이 폴더는 비어 있습니다.";

/// Title bar, toolbars, tab widths, tree rows, notice bars and the settings panel come
/// from the command and settings tables and are still empty here.
pub fn project(app: &App) -> AppView {
    let ws = &app.ws;
    AppView {
        dark: is_dark(app.settings.value.theme, app.settings.os_dark),
        title_bar: Vec::new(),
        tree: TreeView {
            visible: app.tree.visible,
            width: app.tree.width,
            rows: Vec::new(),
        },
        panes: ws
            .visible_panes()
            .iter()
            .map(|p| pane(p, p.id == ws.active))
            .collect(),
        split: ws.visible,
        col_ratio: ws.col_ratio as f32,
        row_ratio: ws.row_ratio as f32,
        status: status_bar(app),
        update_bar: None,
        crash_bar: None,
        settings: None,
    }
}

/// The window's status bar shows the active pane's active tab: its line, its drive's free
/// space, and whether the line is a failure reason.
pub fn status_bar(app: &App) -> StatusBarView {
    let tab = app.ws.active_pane().active_tab();
    StatusBarView {
        left: tab.chrome.message.clone().unwrap_or_default(),
        right: tab.nav.free_space.clone(),
        error: tab.chrome.status == Status::Error,
    }
}

pub fn menu(_app: &App, _id: MenuId, _target: Target) -> MenuView {
    todo!("spec 05 기능 요소 8")
}

fn pane(pane: &Pane, active: bool) -> PaneView {
    let tab = pane.active_tab();
    let view = &tab.content.view;
    let details = view.mode == ViewMode::Details;
    let sort = view.sort.primary();
    PaneView {
        id: pane.id,
        active,
        tabs: pane
            .tabs
            .iter()
            .map(|t| TabChipView {
                id: t.id,
                title: title(t),
                tooltip: None,
                active: t.id == pane.active,
                pinned: t.chrome.pinned,
                closable: pane.tabs.len() > 1 && !t.chrome.pinned,
                editing: t.chrome.title_editing,
                width: 0.0,
            })
            .collect(),
        toolbar: Vec::new(),
        toolbar_folded: Vec::new(),
        address: address(&tab.nav),
        columns: details.then(|| pane.columns.map(|w| w as f32)),
        sort_indicator: details.then_some((column_of(sort.key), sort.descending)),
        area: item_area(tab),
        empty_text: (tab.chrome.status == Status::Empty).then_some(EMPTY_FOLDER_TEXT),
    }
}

/// The user's title wins; else the folder's name, or the name of the folder a restored tab
/// has yet to open (spec 03 §23).
fn title(tab: &Tab) -> String {
    let folder = tab.nav.folder.as_ref().or(tab.nav.pending.as_ref());
    match (&tab.chrome.title, folder) {
        (Some(title), _) => title.clone(),
        (None, Some(folder)) => folder.name().to_display(),
        (None, None) => String::new(),
    }
}

fn address(nav: &Nav) -> AddressView {
    let segments = nav.folder.iter().flat_map(|f| f.segments());
    AddressView {
        editing: nav.address_editing,
        text: nav.address_edit.clone(),
        segments: segments
            .map(|s| (s.label.to_display(), s.path.to_display(), s.is_first))
            .collect(),
    }
}

fn column_of(key: SortKey) -> u8 {
    match key {
        SortKey::Name => 0,
        SortKey::Size => 1,
        SortKey::Type => 2,
        SortKey::Modified => 3,
    }
}

fn item_area(tab: &Tab) -> ItemAreaView {
    let viewport = &tab.inter.viewport;
    let grid = listing::grid(&tab.content, viewport);
    ItemAreaView {
        tab: tab.id,
        mode: tab.content.view.mode,
        content_size: grid.content,
        cells: viewmode::visible_window(&grid, viewport)
            .map(|slot| cell(tab, &grid, slot))
            .collect(),
        marquee: None,
    }
}

fn cell(tab: &Tab, grid: &Grid, slot: usize) -> CellView {
    let rect = viewmode::cell_rect(grid, slot);
    let grouped = tab.content.slots_cache.as_ref();
    match grouped.map_or(Slot::Entry(slot), |g| g.slots[slot]) {
        Slot::Entry(i) => entry_cell(tab, &tab.content.entries[i], rect),
        Slot::Header(i) => {
            let header = &grouped.expect("only a grouped list has headers").headers[i];
            CellView {
                kind: CellKind::GroupHeader {
                    label: header.label.to_display(),
                    count: header.count,
                    collapsed: header.collapsed,
                },
                rect,
                name: String::new(),
                size: String::new(),
                modified: String::new(),
                type_name: String::new(),
                selected: false,
                focused: false,
                renaming: false,
                image: None,
            }
        }
    }
}

fn entry_cell(tab: &Tab, entry: &Entry, rect: Rect) -> CellView {
    let inter = &tab.inter;
    CellView {
        kind: CellKind::Entry,
        rect,
        name: entry.name.raw().to_display(),
        size: entry.texts.size.to_string(),
        modified: entry.texts.modified.to_string(),
        type_name: entry.texts.type_name.to_string(),
        selected: inter.selection.contains(&entry.name),
        focused: inter.focus.as_ref() == Some(&entry.name),
        renaming: inter.renaming.as_ref() == Some(&entry.name),
        image: None,
    }
}
