//! Pure projection of `App` into what Slint draws. The bridge diffs these against the
//! previous projection and sets Slint properties / replaces small `VecModel`s.
//!
//! 100k rows: the projection never contains the listing. `ItemAreaView::cells` holds only
//! the visible window (~40-120 cells). The listing stays in core as `Vec<Arc<Entry>>`.
use crate::command::{
    self, BarItem, Command, Icon, MenuId, FAVORITE_MENU, MORE_MENU, SPLIT_MENU, TAB_MENU,
    TITLE_BAR, TOOLBAR, TRAY_MENU, TREE_NODE_MENU,
};
use crate::git::{GitChipView, RowMark};
use crate::item::Entry;
use crate::layout::{self, Cell, TOOL_BUTTON_WIDTH, TOOL_SEPARATOR_WIDTH};
use crate::location::Location;
use crate::msg::Target;
use crate::persist::json::Value;
use crate::persist::WindowPlacement;
use crate::settings::{self, is_dark, PanelRow, Shown, Widget, PANEL};
use crate::sort::SortKey;
use crate::state::{
    App, GroupKind, IconState, KnownFolders, NodeId, Pane, PaneId, Pixels, Press, SidePanel,
    Status, Tab, TabId, ThumbKey, ThumbState, TreeNode, UpdateNotice,
};
use crate::update::settings::update_bar_text;
use crate::update::tree::GROUP_LABEL;
use crate::update::workspace::LOCATION_COLUMN;
use crate::update::{files, listing, nav as navigation, search, tabs, tree, visuals};
use crate::viewmode::{self, Grid, Rect, Slot, ViewMode, VIEW_MODES};

#[derive(Clone, Debug, PartialEq)]
pub struct AppView {
    pub dark: bool,
    pub title_bar: Vec<ButtonView>,
    /// Whether the window is maximized: the caption button then restores.
    pub maximized: bool,
    /// Where the window belongs; `UiAction::ApplyPlacement` asks the screen to put it there.
    pub placement: Option<WindowPlacement>,
    /// The activity bar: one button per side panel, the showing one checked.
    pub activity: Vec<ButtonView>,
    /// The side panel that is open; `None` when it is folded away.
    pub side: Option<SidePanel>,
    pub tree: TreeView,
    /// The favorites panel: the favorites group's rows again, without the group row.
    pub favorites: Vec<TreeRowView>,
    /// Widths of the side panel's column and of its splitter; both 0 when it is folded.
    pub side_columns: (f32, f32),
    pub panes: Vec<PaneView>,
    pub split: u8,
    pub col_ratio: f32,
    pub row_ratio: f32,
    /// Where the two splitters between panes sit on the 3×3 grid; `None` is hidden.
    pub columns_splitter: Option<Cell>,
    pub rows_splitter: Option<Cell>,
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
    /// The folder the active tab shows: a file drop over the pane is weighed against its
    /// volume (`files::drop_effect`).
    pub folder: Option<Location>,
    pub active: bool,
    /// Place on the 3×3 pane grid for the current split.
    pub cell: Cell,
    /// In drawing order: pinned tabs first.
    pub tabs: Vec<TabChipView>,
    /// The items that did not fold, plus `···` when any did.
    pub toolbar: Vec<ToolItemView>,
    /// Fold ranks that folded, smallest first.
    pub toolbar_folded: Vec<u8>,
    pub address: AddressView,
    pub search: SearchBoxView,
    /// The location column's width: Details of search results only (spec 07 §5.3).
    pub location_column: Option<f32>,
    /// Details column widths (name, size, type, modified); `None` in the other modes.
    pub columns: Option<[f32; 4]>,
    /// Details column carrying the sort arrow, and whether it points down.
    pub sort_indicator: Option<(u8, bool)>,
    pub area: ItemAreaView,
    pub empty_text: Option<&'static str>,
    /// The pane's own status bar: its active tab's line, free space and view mode.
    pub status: StatusBarView,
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
    /// Left edge on screen, the strip's scroll offset taken off; tabs beyond the strip's
    /// width are clipped.
    pub x: f32,
}

/// The pane's search box (spec 07 §2).
#[derive(Clone, Debug, PartialEq)]
pub struct SearchBoxView {
    pub text: String,
    /// A text box with focus while true; the text alone otherwise.
    pub editing: bool,
    /// The `.*` toggle, one for the window.
    pub regex: bool,
    /// `정규식 오류: …` for the tooltip; the box is drawn in the error colour while set.
    pub error: Option<String>,
    pub enabled: bool,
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
    /// Search results: the folder below the start folder; empty elsewhere (spec 07 §5.3).
    pub location: String,
    /// Search results: the full path of the row's folder in Details (shown over the location
    /// column), of the row itself in the other views; empty elsewhere.
    pub tip: String,
    pub size: String,
    pub modified: String,
    pub type_name: String,
    pub selected: bool,
    pub focused: bool,
    pub renaming: bool,
    /// Key into the bridge's image cache (pointer identity of `Pixels`).
    pub image: Option<usize>,
    /// The row's git status (spec 08 §5.1); none in search results.
    pub git: Option<RowMark>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatusBarView {
    pub left: String,
    pub right: String,
    pub error: bool,
    /// The tab's view mode, read only.
    pub view_mode: &'static str,
    /// The repository chip; `None` outside a repository (spec 08 §3).
    pub git: Option<GitChipView>,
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
    /// The line above a section that has no title.
    Rule,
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

pub fn project(app: &App) -> AppView {
    let ws = &app.ws;
    let split = layout::split(i32::from(ws.visible));
    let panes = ws.visible_panes().iter().zip(split.panes);
    let side = tree::panel(app);
    AppView {
        dark: is_dark(app.settings.value.theme, app.settings.os_dark),
        title_bar: title_bar(app),
        maximized: app.window.placement.as_ref().is_some_and(|p| p.maximized),
        placement: app.window.placement.clone(),
        activity: activity_bar(app),
        side,
        tree: TreeView {
            visible: side == Some(SidePanel::Tree),
            width: app.tree.width,
            rows: tree_rows(app),
        },
        favorites: favorite_rows(app),
        side_columns: layout::tree_columns(app.tree.visible, app.tree.width),
        panes: panes
            .filter_map(|(p, cell)| Some(pane(app, p, p.id == ws.active, cell?)))
            .collect(),
        split: ws.visible,
        col_ratio: ws.col_ratio as f32,
        row_ratio: ws.row_ratio as f32,
        columns_splitter: split.columns_splitter,
        rows_splitter: split.rows_splitter,
        update_bar: match &app.update {
            UpdateNotice::Ready { version } => Some(update_bar_text(version)),
            UpdateNotice::None => None,
        },
        crash_bar: app.crash.message.clone(),
        settings: app.settings.open.then(|| settings_panel(app)),
    }
}

/// A pane's status bar speaks for its active tab: its line, its drive's free space, and
/// whether the line is a failure reason.
fn status_bar(tab: &Tab) -> StatusBarView {
    StatusBarView {
        left: tab.chrome.message.clone().unwrap_or_default(),
        right: tab.nav.free_space.clone(),
        error: tab.chrome.status == Status::Error,
        view_mode: viewmode::spec(tab.content.view.mode).label,
        git: tab.nav.git_chip.clone(),
    }
}

/// One button per side panel; the one whose panel shows is checked, and pressing it folds
/// the panel.
fn activity_bar(app: &App) -> Vec<ButtonView> {
    let shown = tree::panel(app);
    [SidePanel::Tree, SidePanel::Favorites]
        .into_iter()
        .map(|panel| {
            let mut b = button(app, Command::ShowPanel(panel), Target::Active);
            b.checked = shown == Some(panel);
            b
        })
        .collect()
}

// ---- tree (spec 04 §8.1, 05 2) ----

const FOLDER_GLYPH: char = '\u{E8B7}';
const NETWORK_GLYPH: char = '\u{E704}';
const SERVER_GLYPH: char = '\u{E968}';
const FAVORITE_GLYPH: char = '\u{E735}';
const THIS_PC_GLYPH: char = '\u{E7F4}';
const LINUX_GLYPH: char = '\u{E756}';

/// A node and, while it is open, what is under it, one row each.
fn node_rows(
    app: &App,
    node: &TreeNode,
    depth: u16,
    favorite: Option<bool>,
    out: &mut Vec<TreeRowView>,
) {
    let glyph = match (favorite, node.location.is_server(), node.network) {
        (Some(_), _, _) => FAVORITE_GLYPH,
        (None, true, _) => SERVER_GLYPH,
        (None, false, true) => NETWORK_GLYPH,
        (None, false, false) => FOLDER_GLYPH,
    };
    out.push(TreeRowView {
        node: node.id,
        depth,
        label: node.label.clone(),
        glyph,
        accent: favorite.is_some(),
        bold: false,
        expandable: node.can_expand(),
        expanded: node.expanded,
        selected: app.tree.selected == Some(node.id),
        editing: (favorite == Some(true)).then(|| node.label.clone()),
    });
    if node.expanded {
        for kid in node.kids() {
            node_rows(app, kid, depth + 1, None, out);
        }
    }
}

/// The favorites with what is open under them, `depth` being the favorites' own.
fn favorites_at(app: &App, depth: u16) -> Vec<TreeRowView> {
    let mut rows = Vec::new();
    for f in &app.tree.favorites {
        node_rows(app, &f.node, depth, Some(f.editing), &mut rows);
    }
    rows
}

/// The tree as flat rows: the favorites group (always there, bold, open only when it has
/// favorites), then `내 PC` (always there) and `네트워크` and `Linux` when they hold anything,
/// each bold with its roots one step in.
fn tree_rows(app: &App) -> Vec<TreeRowView> {
    let tree = &app.tree;
    let mut rows = vec![TreeRowView {
        node: tree.group,
        depth: 0,
        label: GROUP_LABEL.to_string(),
        glyph: FAVORITE_GLYPH,
        accent: true,
        bold: true,
        expandable: !tree.favorites.is_empty(),
        expanded: tree.favorites_expanded,
        selected: tree.selected == Some(tree.group),
        editing: None,
    }];
    if tree.favorites_expanded {
        rows.extend(favorites_at(app, 1));
    }
    for group in &tree.groups {
        let (label, glyph) = match group.kind {
            GroupKind::ThisPc => ("내 PC", THIS_PC_GLYPH),
            GroupKind::Network => ("네트워크", SERVER_GLYPH),
            GroupKind::Linux => ("Linux", LINUX_GLYPH),
        };
        if group.nodes.is_empty() && group.kind != GroupKind::ThisPc {
            continue;
        }
        rows.push(TreeRowView {
            node: group.id,
            depth: 0,
            label: label.to_string(),
            glyph,
            accent: false,
            bold: true,
            expandable: !group.nodes.is_empty(),
            expanded: group.expanded,
            selected: tree.selected == Some(group.id),
            editing: None,
        });
        if group.expanded {
            for root in &group.nodes {
                node_rows(app, root, 1, None, &mut rows);
            }
        }
    }
    rows
}

fn favorite_rows(app: &App) -> Vec<TreeRowView> {
    favorites_at(app, 0)
}

// ---- settings panel (spec 04 §9.3) ----

fn settings_panel(app: &App) -> SettingsPanelView {
    let s = &app.settings;
    let note = |text: &str| (!text.is_empty()).then(|| SettingRowView::Note(text.to_string()));
    let rows = PANEL.iter().filter_map(|row| match *row {
        PanelRow::Heading(text) => Some(SettingRowView::Heading(text)),
        PanelRow::Rule => Some(SettingRowView::Rule),
        PanelRow::Note(text) => note(text),
        PanelRow::Button(cmd) => Some(SettingRowView::Button {
            cmd,
            label: command::spec(cmd).label,
            enabled: command::enabled(app, cmd, Target::Active),
        }),
        PanelRow::Shown(Shown::Version) => note(&format!("버전 {}", s.version)),
        PanelRow::Shown(Shown::UpdateStatus) => note(&s.update_status),
        PanelRow::Shown(Shown::StateFolder) => note(&s.state_folder_text),
        PanelRow::Shown(Shown::TerminalTest) => note(s.terminal_test.as_deref().unwrap_or("")),
        PanelRow::Setting(key) => setting_row(app, key),
    });
    SettingsPanelView {
        rows: rows.collect(),
    }
}

fn setting_row(app: &App, key: &'static str) -> Option<SettingRowView> {
    let s = &app.settings;
    let spec = settings::setting(key)?;
    let current = (spec.encode)(&s.value);
    let chosen = |json: &str| current == Value::String(json.encode_utf16().collect());
    Some(match &spec.widget {
        Widget::Radio(options) => SettingRowView::Radio {
            key,
            options: options()
                .into_iter()
                .map(|(json, label)| (json, label, chosen(json)))
                .collect(),
            enabled: true,
        },
        Widget::Combo(options) => {
            let options = options();
            SettingRowView::Combo {
                key,
                selected: options
                    .iter()
                    .position(|(json, _)| chosen(json))
                    .unwrap_or(0),
                options: options.into_iter().map(|(_, label)| label).collect(),
            }
        }
        Widget::Check(label) => SettingRowView::Check {
            key,
            label,
            checked: current == Value::Bool(true),
        },
        Widget::Text { enabled_when } => {
            let (text, error) = match key {
                "startFolder" => (&s.start_folder_text, s.start_folder_error.clone()),
                "terminalExecutable" => (&s.terminal_exe_text, None),
                _ => (&s.terminal_args_text, None),
            };
            SettingRowView::Text {
                key,
                text: text.clone(),
                enabled: enabled_when(&s.value),
                error,
            }
        }
    })
}

// ---- pictures (spec 03 §17.1) ----

fn image_key(p: &Pixels) -> usize {
    std::sync::Arc::as_ptr(&p.rgba).cast::<u8>() as usize
}

/// What a row draws: its thumbnail, else its type's icon, else nothing yet.
fn row_image<'a>(app: &'a App, tab: &'a Tab, entry: &Entry) -> Option<&'a Pixels> {
    let key = ThumbKey {
        name: entry.name.clone(),
        size: entry.size,
        modified: entry.modified.map(|t| t.0),
    };
    if let Some(ThumbState::Done(Some(thumb))) = tab.visuals.thumbs.get(&key) {
        return Some(thumb);
    }
    let px = viewmode::picture_px(tab.content.view.mode, app.window.scale);
    match app.icons.get(&visuals::icon_key(entry, px)) {
        Some(IconState::Done(icon)) => icon.as_ref(),
        _ => None,
    }
}

/// The pixels behind an `image` key of the current projection, for the bridge's cache.
pub fn pixels(app: &App, key: usize) -> Option<Pixels> {
    let found = |p: &&Pixels| image_key(p) == key;
    let icons = app.icons.values().filter_map(|s| match s {
        IconState::Done(icon) => icon.as_ref(),
        IconState::Pending => None,
    });
    let tabs = || app.ws.panes.iter().flat_map(|p| &p.tabs);
    let thumbs = tabs()
        .flat_map(|t| t.visuals.thumbs.values())
        .filter_map(|s| match s {
            ThumbState::Done(thumb) => thumb.as_ref(),
            ThumbState::Asked => None,
        });
    let known = tabs().flat_map(|t| match &t.chrome.known_folders {
        KnownFolders::Ready(rows, _) => rows.iter().filter_map(|r| r.2.as_ref()).collect(),
        _ => Vec::new(),
    });
    icons.chain(thumbs).chain(known).find(found).cloned()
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
                b.tooltip = if tree::panel(app) == Some(SidePanel::Tree) {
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
    let Some(KnownFolders::Ready(list, _)) = app.tab(target).map(|t| &t.chrome.known_folders)
    else {
        return Vec::new();
    };
    list.iter()
        .enumerate()
        .map(|(i, (label, _, icon))| MenuRowView::Item {
            cmd: Command::OpenKnownFolder(u8::try_from(i).unwrap_or(u8::MAX)),
            label: label.clone(),
            checked: false,
            enabled: true,
            image: icon.as_ref().map(image_key),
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
        MenuId::Crumbs => crumb_rows(app, target),
        // A favorite, a plain node, or the favorites group, which has no menu.
        MenuId::TreeNode => match target {
            Target::Node(id) if app.tree.favorite_index(id).is_some() => {
                rows(app, FAVORITE_MENU, target)
            }
            Target::Node(id) if app.tree.node(id).is_some() => rows(app, TREE_NODE_MENU, target),
            _ => Vec::new(),
        },
    };
    MenuView { id, target, rows }
}

/// Spec 04 §6.16: the chips in drawing order with the width each gets and where it starts.
/// The `×` is there only for a tab that can be closed now: not the last one, not a pinned
/// one, and not while a close in this pane is still running.
fn tab_chips(app: &App, pane: &Pane) -> Vec<TabChipView> {
    let (drawn, strip) = tabs::strip(pane);
    let closing = !command::enabled(app, Command::CloseTab, Target::Pane(pane.id));
    let chips = drawn.iter().zip(strip.widths.iter().zip(&strip.starts));
    chips
        .map(|(&at, (&width, &start))| {
            let t = &pane.tabs[at];
            let address = match &t.results {
                Some(r) => Some(format!(
                    "{}에서 {}{}",
                    r.start.display().to_display(),
                    r.text,
                    if r.regex { " (정규식)" } else { "" }
                )),
                None => t.nav.folder.as_ref().map(|f| f.display().to_display()),
            };
            TabChipView {
                id: t.id,
                title: title(t),
                tooltip: address.filter(|a| !a.is_empty()),
                active: t.id == pane.active,
                pinned: t.chrome.pinned,
                closable: pane.tabs.len() > 1 && !t.chrome.pinned && !closing,
                editing: t.chrome.title_editing,
                width,
                x: start - pane.strip_offset,
            }
        })
        .collect()
}

fn pane(app: &App, pane: &Pane, active: bool, cell: Cell) -> PaneView {
    let tab = pane.active_tab();
    let view = &tab.content.view;
    let details = view.mode == ViewMode::Details;
    let sort = view.sort.primary();
    let (toolbar, toolbar_folded) = toolbar(app, pane);
    PaneView {
        id: pane.id,
        folder: tab.nav.folder.clone(),
        active,
        cell,
        tabs: tab_chips(app, pane),
        toolbar,
        toolbar_folded,
        address: address(tab),
        search: SearchBoxView {
            text: tab.search.text.clone(),
            editing: tab.search.editing,
            regex: app.search_regex,
            error: tab.search.error.clone(),
            enabled: search::box_enabled(tab),
        },
        columns: details.then(|| pane.columns.map(|w| w as f32)),
        location_column: (details && tab.results.is_some()).then_some(pane.location_width as f32),
        sort_indicator: details.then_some(match tab.content.by_location {
            Some(descending) => (LOCATION_COLUMN, descending),
            None => (column_of(sort.key), sort.descending),
        }),
        area: item_area(app, tab),
        empty_text: (tab.chrome.status == Status::Empty).then_some(if tab.results.is_some() {
            search::NOTHING_FOUND
        } else {
            EMPTY_FOLDER_TEXT
        }),
        status: status_bar(tab),
    }
}

/// The user's title wins; else the folder's name, or the name of the folder a restored tab
/// has yet to open (spec 03 §23).
fn title(tab: &Tab) -> String {
    let folder = tab.nav.folder.as_ref().or(tab.nav.pending.as_ref());
    match (&tab.chrome.title, folder) {
        (Some(title), _) => title.clone(),
        (None, _) if tab.results.is_some() && folder.is_none() => {
            let r = tab.results.as_ref().expect("checked");
            format!("검색: {}", r.text)
        }
        (None, Some(folder)) => folder.name().to_display(),
        (None, None) => String::new(),
    }
}

/// A results tab shows its start folder's breadcrumb (spec 07 §5.2).
fn address(tab: &Tab) -> AddressView {
    let nav = &tab.nav;
    AddressView {
        editing: nav.address_editing,
        text: nav.address_edit.clone(),
        segments: navigation::crumbs(tab)
            .into_iter()
            .map(|s| (s.label.to_display(), s.path.to_display(), s.is_first))
            .collect(),
    }
}

/// Spec 05 3-3: the `«` menu lists the address's parent folders, nearest first.
fn crumb_rows(app: &App, target: Target) -> Vec<MenuRowView> {
    let Some(pane) = app.pane_of(target) else {
        return Vec::new();
    };
    let Some(pane) = app.ws.panes.iter().find(|p| p.id == pane) else {
        return Vec::new();
    };
    let parts = navigation::crumbs(pane.active_tab());
    let parents = parts.len().saturating_sub(1);
    parts[..parents]
        .iter()
        .enumerate()
        .rev()
        .map(|(i, part)| MenuRowView::Item {
            cmd: Command::OpenCrumb(u8::try_from(i).unwrap_or(u8::MAX)),
            label: part.label.to_display(),
            checked: false,
            enabled: true,
            image: None,
        })
        .collect()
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
            .map(|slot| cell(app, tab, &grid, slot))
            .collect(),
        marquee,
        rename: rename(tab),
    }
}

fn rename(tab: &Tab) -> Option<RenameView> {
    let name = tab.inter.renaming.as_ref()?;
    let entry = tab.content.entries.iter().find(|e| e.name == *name)?;
    let units = entry.leaf.raw().units();
    let (_, len) = files::rename_selection(units, entry.is_dir());
    Some(RenameView {
        text: entry.leaf.raw().to_display(),
        select: (0, String::from_utf16_lossy(&units[..len]).len()),
    })
}

fn cell(app: &App, tab: &Tab, grid: &Grid, slot: usize) -> CellView {
    let rect = viewmode::cell_rect(grid, slot);
    let grouped = tab.content.slots_cache.as_ref();
    match grouped.map_or(Slot::Entry(slot), |g| g.slots[slot]) {
        Slot::Entry(i) => entry_cell(app, tab, &tab.content.entries[i], rect),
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
                location: String::new(),
                tip: String::new(),
                size: String::new(),
                modified: String::new(),
                type_name: String::new(),
                selected: false,
                focused: false,
                renaming: false,
                image: None,
                git: None,
            }
        }
    }
}

fn entry_cell(app: &App, tab: &Tab, entry: &Entry, rect: Rect) -> CellView {
    let inter = &tab.inter;
    let path = tab
        .content
        .start_based()
        .then(|| tab.content.path(&entry.name));
    let shown = match path.flatten() {
        Some(at) if tab.content.view.mode == ViewMode::Details => at.parent(),
        other => other,
    };
    CellView {
        kind: CellKind::Entry,
        rect,
        name: entry.leaf.raw().to_display(),
        location: String::from_utf16_lossy(entry.folder_part()),
        tip: shown
            .map(|at| at.display().to_display())
            .unwrap_or_default(),
        size: entry.texts.size.to_string(),
        modified: entry.texts.modified.to_string(),
        type_name: entry.texts.type_name.to_string(),
        selected: inter.selection.contains(&entry.name),
        focused: inter.focus.as_ref() == Some(&entry.name),
        renaming: inter.renaming.as_ref() == Some(&entry.name),
        image: row_image(app, tab, entry).map(image_key),
        git: tab
            .nav
            .git_marks
            .as_ref()
            .filter(|marks| tab.content.folder() == Some(&marks.folder))
            .and_then(|marks| marks.of(&entry.name)),
    }
}
