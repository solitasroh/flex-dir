//! Pure projection of `App` into what Slint draws. The bridge diffs these against the
//! previous projection and sets Slint properties / replaces small `VecModel`s.
//!
//! 100k rows: the projection never contains the listing. `ItemAreaView::cells` holds only
//! the visible window (~40-120 cells). The listing stays in core as `Vec<Arc<Entry>>`.
use crate::command::{
    self, BarItem, Command, Icon, MenuId, MORE_MENU, SPLIT_MENU, TAB_MENU, TITLE_BAR, TOOLBAR,
    TRAY_MENU,
};
use crate::item::Entry;
use crate::layout::{self, TOOL_BUTTON_WIDTH, TOOL_SEPARATOR_WIDTH};
use crate::msg::Target;
use crate::settings::is_dark;
use crate::sort::SortKey;
use crate::state::{App, KnownFolders, Nav, NodeId, Pane, PaneId, Press, Status, Tab, TabId};
use crate::update::{files, listing};
use crate::viewmode::{self, Grid, Rect, Slot, ViewMode, VIEW_MODES};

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

/// What a button does: run a command, or open a menu (`Input::OpenMenu`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    Run(Command),
    Open(MenuId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ButtonView {
    pub action: ButtonAction,
    pub icon: Icon,
    pub tooltip: String,
    pub enabled: bool,
    pub checked: bool,
}

/// One drawn toolbar item, left flow first, then the right-aligned group in its order.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolItemView {
    Button {
        button: ButtonView,
        align_right: bool,
    },
    Separator,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaneView {
    pub id: PaneId,
    pub active: bool,
    pub tabs: Vec<TabChipView>,
    /// The items that did not fold, plus `···` when any did.
    pub toolbar: Vec<ToolItemView>,
    /// Fold ranks that folded, smallest first.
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
    /// Scroll offset the screen shows. Core moves it (focus follows, scroll keeping); the
    /// screen sets its scroll view to it whenever it differs from what it reported.
    pub offset: (f32, f32),
    pub cells: Vec<CellView>,
    /// The marquee as drawn, clipped to the item area (viewport coordinates).
    pub marquee: Option<Rect>,
    /// The rename editor, once its item is in the list.
    pub rename: Option<RenameView>,
}

/// What the rename editor is filled with when it opens (spec 05 포커스 규칙).
#[derive(Clone, Debug, PartialEq)]
pub struct RenameView {
    pub text: String,
    /// Initially selected range of `text` as UTF-8 byte offsets (start, end), as Slint's
    /// text input takes them.
    pub select: (usize, usize),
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

/// Native popup content. Rows are commands; the bridge maps the picked row back to
/// `Msg::Command { cmd, target }`.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuView {
    pub id: MenuId,
    pub target: Target,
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

/// Tab widths, tree rows, notice bars and the settings panel come from their own tables and
/// are still empty here.
pub fn project(app: &App) -> AppView {
    let ws = &app.ws;
    AppView {
        dark: is_dark(app.settings.value.theme, app.settings.os_dark),
        title_bar: title_bar(app),
        tree: TreeView {
            visible: app.tree.visible,
            width: app.tree.width,
            rows: Vec::new(),
        },
        panes: ws
            .visible_panes()
            .iter()
            .map(|p| pane(app, p, p.id == ws.active))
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

fn button(app: &App, cmd: Command, target: Target) -> ButtonView {
    ButtonView {
        action: ButtonAction::Run(cmd),
        icon: command::spec(cmd).icon,
        tooltip: command::tooltip(cmd),
        enabled: command::enabled(app, cmd, target),
        checked: false,
    }
}

fn is_details(app: &App, target: Target) -> bool {
    app.tab(target)
        .is_some_and(|t| t.content.view.mode == ViewMode::Details)
}

fn dropdown(app: &App, id: MenuId, target: Target) -> ButtonView {
    let (icon, tooltip) = command::menu_button(id);
    ButtonView {
        action: ButtonAction::Open(id),
        icon,
        tooltip: tooltip.to_string(),
        // Grouping is a Details thing (spec 05 3-2 분류 방법).
        enabled: id != MenuId::GroupBy || is_details(app, target),
        checked: false,
    }
}

/// Spec 05 1. The tree toggle's tooltip says what a click does now.
fn title_bar(app: &App) -> Vec<ButtonView> {
    TITLE_BAR
        .iter()
        .filter_map(|item| match *item {
            BarItem::Cmd(Command::ToggleTree) => {
                let mut b = button(app, Command::ToggleTree, Target::Active);
                b.tooltip = if app.tree.visible {
                    "폴더 트리 접기"
                } else {
                    "폴더 트리 펴기"
                }
                .to_string();
                Some(b)
            }
            BarItem::Cmd(cmd) => Some(button(app, cmd, Target::Active)),
            BarItem::Dropdown(id) => Some(dropdown(app, id, Target::Active)),
            _ => None,
        })
        .collect()
}

/// Spec 05 3-2 and 툴바 접기: the toolbar items with their fold rank and natural width, the
/// fold decided over them, `···` added when any rank folded.
fn toolbar(app: &App, pane: &Pane) -> (Vec<ToolItemView>, Vec<u8>) {
    let target = Target::Pane(pane.id);
    let mode = pane.active_tab().content.view.mode;
    let mut items: Vec<(u8, f32, ToolItemView)> = Vec::new();
    for entry in TOOLBAR {
        let shown = |button| ToolItemView::Button {
            button,
            align_right: entry.align_right,
        };
        match entry.item {
            BarItem::Cmd(cmd) | BarItem::Named(_, cmd) => items.push((
                entry.fold_rank,
                TOOL_BUTTON_WIDTH,
                shown(button(app, cmd, target)),
            )),
            BarItem::Separator => items.push((
                entry.fold_rank,
                TOOL_SEPARATOR_WIDTH,
                ToolItemView::Separator,
            )),
            BarItem::Dropdown(id) => items.push((
                entry.fold_rank,
                TOOL_BUTTON_WIDTH,
                shown(dropdown(app, id, target)),
            )),
            BarItem::ViewModes => {
                for row in VIEW_MODES {
                    let mut b = button(app, Command::ViewAs(row.mode), target);
                    b.checked = row.mode == mode;
                    items.push((entry.fold_rank, TOOL_BUTTON_WIDTH, shown(b)));
                }
            }
            BarItem::GroupKeys | BarItem::KnownFolders | BarItem::Submenu(..) => {}
        }
    }
    let widths: Vec<(u8, f32)> = items.iter().map(|&(rank, w, _)| (rank, w)).collect();
    let folded = layout::fold_toolbar(&widths, pane.toolbar_width, TOOL_BUTTON_WIDTH);
    let mut ranks: Vec<u8> = Vec::new();
    let mut shown = Vec::new();
    for (fold, (rank, _, item)) in folded.into_iter().zip(items) {
        if fold {
            if !ranks.contains(&rank) {
                ranks.push(rank);
            }
        } else {
            shown.push(item);
        }
    }
    ranks.sort_unstable();
    if !ranks.is_empty() {
        shown.push(ToolItemView::Button {
            button: dropdown(app, MenuId::More, target),
            align_right: true,
        });
    }
    (shown, ranks)
}

/// A menu row for `cmd`, or `None` when the row hides (spec 04 §13: `여기서 분할` and
/// `이 페인 닫기` are hidden, not greyed, when they cannot act).
fn command_row(app: &App, cmd: Command, label: &str, target: Target) -> Option<MenuRowView> {
    let tab = app.tab(target);
    let split = app.ws.visible;
    let (label, checked, enabled) = match cmd {
        Command::SplitOnce if split >= 4 => return None,
        Command::ClosePane if split <= 1 => return None,
        Command::TogglePin if tab.is_some_and(|t| t.chrome.pinned) => ("탭 고정 해제", false, true),
        Command::SetSplit(n) => (label, n == split, true),
        Command::GroupBy(key) => (
            label,
            tab.is_some_and(|t| t.content.view.group == key),
            is_details(app, target) && command::enabled(app, cmd, target),
        ),
        _ => (label, false, command::enabled(app, cmd, target)),
    };
    Some(MenuRowView::Item {
        cmd,
        label: label.to_string(),
        checked,
        enabled,
        image: None,
    })
}

const GROUP_KEYS: [Option<SortKey>; 5] = [
    None,
    Some(SortKey::Name),
    Some(SortKey::Size),
    Some(SortKey::Type),
    Some(SortKey::Modified),
];

fn rows(app: &App, items: &[BarItem], target: Target) -> Vec<MenuRowView> {
    let mut out = Vec::new();
    for item in items {
        match *item {
            BarItem::Cmd(cmd) => {
                out.extend(command_row(app, cmd, command::spec(cmd).label, target))
            }
            BarItem::Named(label, cmd) => out.extend(command_row(app, cmd, label, target)),
            BarItem::Separator => out.push(MenuRowView::Separator),
            // The "보기 모드" submenu has no check marks (spec 05 3-2).
            BarItem::ViewModes => out.extend(VIEW_MODES.iter().filter_map(|row| {
                let cmd = Command::ViewAs(row.mode);
                command_row(app, cmd, row.label, target)
            })),
            BarItem::GroupKeys => out.extend(GROUP_KEYS.iter().filter_map(|&key| {
                let cmd = Command::GroupBy(key);
                command_row(app, cmd, command::spec(cmd).label, target)
            })),
            BarItem::KnownFolders => out.extend(known_folders(app, target)),
            BarItem::Submenu(label, inner) => out.push(MenuRowView::Submenu {
                label: label.to_string(),
                rows: rows(app, inner, target),
            }),
            BarItem::Dropdown(_) => {}
        }
    }
    out
}

/// Spec 05 3-2 알려진 폴더: icon and label per folder; a row whose icon has not come yet is
/// still there and works.
fn known_folders(app: &App, target: Target) -> Vec<MenuRowView> {
    let Some(KnownFolders::Ready(list)) = app.tab(target).map(|t| &t.chrome.known_folders) else {
        return Vec::new();
    };
    list.iter()
        .enumerate()
        .map(|(i, (label, _, icon))| MenuRowView::Item {
            cmd: Command::OpenKnownFolder(u8::try_from(i).unwrap_or(u8::MAX)),
            label: label.clone(),
            checked: false,
            enabled: true,
            image: icon
                .as_ref()
                .map(|p| std::sync::Arc::as_ptr(&p.rgba).cast::<u8>() as usize),
        })
        .collect()
}

/// Spec 05 8: the rows of an app menu for `target` (the pane or tab it was opened on).
pub fn menu(app: &App, id: MenuId, target: Target) -> MenuView {
    let rows = match id {
        MenuId::Split => rows(app, SPLIT_MENU, target),
        MenuId::GroupBy => rows(app, &[BarItem::GroupKeys], target),
        MenuId::KnownFolders => rows(app, &[BarItem::KnownFolders], target),
        MenuId::More => {
            let folded = app
                .pane_of(target)
                .and_then(|id| app.ws.panes.iter().find(|p| p.id == id))
                .map_or_else(Vec::new, |pane| toolbar(app, pane).1);
            let shown: Vec<BarItem> = MORE_MENU
                .iter()
                .filter(|(rank, _)| folded.contains(rank))
                .map(|&(_, item)| item)
                .collect();
            rows(app, &shown, target)
        }
        MenuId::Tab => rows(app, TAB_MENU, target),
        MenuId::Tray => rows(app, TRAY_MENU, target),
        MenuId::TreeNode => todo!("spec 04 §8: a favorite, a plain node or a group"),
    };
    MenuView { id, target, rows }
}

fn pane(app: &App, pane: &Pane, active: bool) -> PaneView {
    let tab = pane.active_tab();
    let view = &tab.content.view;
    let details = view.mode == ViewMode::Details;
    let sort = view.sort.primary();
    let (toolbar, toolbar_folded) = toolbar(app, pane);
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
        toolbar,
        toolbar_folded,
        address: address(&tab.nav),
        columns: details.then(|| pane.columns.map(|w| w as f32)),
        sort_indicator: details.then_some((column_of(sort.key), sort.descending)),
        area: item_area(app, tab),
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

fn item_area(app: &App, tab: &Tab) -> ItemAreaView {
    let viewport = &tab.inter.viewport;
    let grid = listing::grid(&tab.content, viewport);
    let marquee = match &app.pointer.press {
        Press::Marquee {
            tab: id,
            drawn: Some(rect),
            ..
        } if *id == tab.id => viewmode::marquee_clip(*rect, viewport.size),
        _ => None,
    };
    ItemAreaView {
        tab: tab.id,
        mode: tab.content.view.mode,
        content_size: grid.content,
        offset: viewport.offset,
        cells: viewmode::visible_window(&grid, viewport)
            .map(|slot| cell(tab, &grid, slot))
            .collect(),
        marquee,
        rename: rename(tab),
    }
}

fn rename(tab: &Tab) -> Option<RenameView> {
    let name = tab.inter.renaming.as_ref()?;
    let entry = tab.content.entries.iter().find(|e| e.name == *name)?;
    let units = entry.name.raw().units();
    let (_, len) = files::rename_selection(units, entry.is_dir());
    Some(RenameView {
        text: entry.name.raw().to_display(),
        select: (0, String::from_utf16_lossy(&units[..len]).len()),
    })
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
