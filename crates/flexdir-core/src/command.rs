//! Every user-invokable action, the key map per focus zone, the toolbar and the app menus.
//! Spec 03 §9.2/§25, 04 §6.15/§13, 05 기능 요소·키보드 맵·툴바 접기.
//!
//! Single source: tooltips with shortcuts ("뒤로 (Alt+←)") are derived from `KEYMAP`;
//! toolbar, "···" overflow menu, tab/tree/sort/split menus are rows that name a `Command`.
//! `spec()` is an exhaustive match, so a new variant without a spec does not compile.
use crate::msg::Target;
use crate::policy;
use crate::sort::SortKey;
use crate::state::{App, OpenPhase, Opener, Scope, SidePanel};
use crate::viewmode::{self, Move, ViewMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    // navigation (active tab)
    GoBack,
    GoForward,
    GoUp,
    Refresh,
    EditAddress,
    /// Esc in the address box: back to the breadcrumb.
    EndAddressEdit,
    /// Row of the tab's known-folder list ("알려진 폴더" menu).
    OpenKnownFolder(u8),
    /// A part of the address by its place, root first (the `«` menu, spec 05 3-3).
    OpenCrumb(u8),
    /// `Ctrl+F`: the active pane's search box (spec 07 §2.3).
    FocusSearch,
    /// `Esc` in a results tab's list while it searches (spec 07 §5.6).
    StopSearch,
    /// `Esc` in the search box: stops this tab's search, or else gives the list focus.
    LeaveSearch,
    /// The location column's header of a results tab (spec 07 §5.3).
    SortByLocation,
    // selection and focus (list zone)
    MoveFocus(Move, Extend),
    ToggleFocused,
    OpenFocused,
    SelectAll,
    // file operations
    Copy,
    Cut,
    Paste,
    Delete,
    DeleteForGood,
    BeginRename,
    CancelRename,
    NewFolder,
    // view
    SortBy(SortKey),
    ViewAs(ViewMode),
    GroupBy(Option<SortKey>),
    // external tools
    OpenInEditor,
    OpenInTerminal,
    // panes and tabs
    NextPane,
    CopyToOther,
    MoveToOther,
    OpenOther,
    ActivateTab,
    NewTab,
    CloseTab,
    CloseOtherTabs,
    CloseTabsToRight,
    NextTab,
    PrevTab,
    ReopenTab,
    DuplicateTab,
    TogglePin,
    RenameTab,
    CancelTitleEdit,
    SendTab,
    SetSplit(u8),
    SplitOnce,
    ClosePane,
    // window-level
    ToggleTree,
    /// An icon of the activity bar: that side panel shows; pressed for the panel already
    /// showing, the panel folds away (the tree toggle).
    ShowPanel(SidePanel),
    PinCurrentFolder,
    OpenSettings,
    CollapseTree,
    Minimize,
    ToggleMaximize,
    /// The caption close button: hides the window, the process stays (spec 05 창 동작).
    CloseWindow,
    // tree favorites
    FavPin,
    FavRename,
    FavCancelRename,
    FavUp,
    FavDown,
    FavUnpin,
    // settings panel
    CloseSettings,
    CheckUpdate,
    OpenStateFolder,
    UseCurrentFolderAsStart,
    TestTerminal,
    // notice bars
    InstallUpdate,
    DismissUpdate,
    DismissCrash,
    // tray menu
    OpenWindow,
    Quit,
    /// Key consumed with no effect (rename editor swallow list, spec 03 §12.2).
    Swallow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extend {
    Move,
    Range,
    FocusOnly,
}

/// Where keyboard focus is. The bridge reports it with every key event the focused element
/// did not consume (a text box keeps Delete, Backspace, arrows and its own Ctrl+A/C/V/X);
/// routing then is a table lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Zone {
    /// Anywhere in the window; consulted after the specific zone.
    Window,
    /// Anywhere inside one pane (Ctrl+L / Alt+D, spec 05 페인 안).
    Pane,
    List,
    Address,
    /// The search box. In a pane.
    Search,
    /// Inline rename of a list item. In a pane.
    RenameEditor,
    /// Tab title editor in the tab strip, which is outside the pane root.
    TabTitleEditor,
    /// Favorite label editor in the tree.
    FavoriteEditor,
    Tree,
    Settings,
}

/// The three name editors share one key table (spec 05 이름 편집기).
pub const EDITORS: &[Zone] = &[
    Zone::RenameEditor,
    Zone::TabTitleEditor,
    Zone::FavoriteEditor,
];

/// A Windows virtual-key code. Shortcuts match on it, not on the character the key made: Slint
/// reports the produced text (`Ctrl+Shift+1` arrives as `!`), so the bridge reads the virtual
/// key from `WM_KEYDOWN`/`WM_SYSKEYDOWN` and keeps Slint's text for type-ahead (design 5.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Vk(pub u16);

impl Vk {
    pub const BACK: Vk = Vk(0x08);
    pub const TAB: Vk = Vk(0x09);
    pub const RETURN: Vk = Vk(0x0D);
    pub const ESCAPE: Vk = Vk(0x1B);
    pub const SPACE: Vk = Vk(0x20);
    /// Page Up.
    pub const PRIOR: Vk = Vk(0x21);
    /// Page Down.
    pub const NEXT: Vk = Vk(0x22);
    pub const END: Vk = Vk(0x23);
    pub const HOME: Vk = Vk(0x24);
    pub const LEFT: Vk = Vk(0x25);
    pub const UP: Vk = Vk(0x26);
    pub const RIGHT: Vk = Vk(0x27);
    pub const DOWN: Vk = Vk(0x28);
    pub const DELETE: Vk = Vk(0x2E);

    /// `0`..`9` on the main row.
    pub const fn digit(n: u8) -> Vk {
        Vk(0x30 + n as u16)
    }
    /// `b'A'`..`b'Z'`.
    pub const fn letter(upper: u8) -> Vk {
        Vk(upper as u16)
    }
    /// `F1`..`F24`.
    pub const fn f(n: u8) -> Vk {
        Vk(0x6F + n as u16)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub vk: Vk,
    pub mods: Mods,
}

/// How a row matches the modifiers held with its key. Window, pane and list rows match
/// exactly (`Ctrl+Shift+L` is not `Ctrl+L`, spec 05 페인 안); the name editors swallow a key
/// whatever is held with it, and Space only with Ctrl (`RenameEditor.cs:97-111`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModsMatch {
    Exactly(Mods),
    Any,
    WithCtrl,
    /// Any chord but one held with Alt and without Ctrl. WPF reported such a key as the
    /// system key, which a name editor's key list never held: the editor neither acted on
    /// it nor swallowed it, and the window's own shortcut took it (`RenameEditor.cs:219-239`).
    NotWithAltAlone,
}

impl ModsMatch {
    pub fn matches(self, mods: Mods) -> bool {
        match self {
            ModsMatch::Exactly(m) => m == mods,
            ModsMatch::Any => true,
            ModsMatch::WithCtrl => mods.ctrl,
            ModsMatch::NotWithAltAlone => mods.ctrl || !mods.alt,
        }
    }
}

pub struct Binding {
    pub zones: &'static [Zone],
    pub key: Vk,
    pub mods: ModsMatch,
    pub cmd: Command,
}

const fn mods(ctrl: bool, shift: bool, alt: bool) -> ModsMatch {
    ModsMatch::Exactly(Mods { ctrl, shift, alt })
}
const NONE: ModsMatch = mods(false, false, false);
const CTRL: ModsMatch = mods(true, false, false);
const SHIFT: ModsMatch = mods(false, true, false);
const ALT: ModsMatch = mods(false, false, true);
const CTRL_SHIFT: ModsMatch = mods(true, true, false);
const CTRL_ALT: ModsMatch = mods(true, false, true);
const ANY: ModsMatch = ModsMatch::Any;
const EDITING: ModsMatch = ModsMatch::NotWithAltAlone;

const W: &[Zone] = &[Zone::Window];
const P: &[Zone] = &[Zone::Pane];
const L: &[Zone] = &[Zone::List];
const A: &[Zone] = &[Zone::Address];
const E: &[Zone] = EDITORS;

const fn b(zones: &'static [Zone], mods: ModsMatch, key: Vk, cmd: Command) -> Binding {
    Binding {
        zones,
        key,
        mods,
        cmd,
    }
}

const fn mv(m: Move, e: Extend) -> Command {
    Command::MoveFocus(m, e)
}

use self::Extend::{FocusOnly, Range};
use crate::viewmode::Move::{Down, End, Home, Left, PageDown, PageUp, Right, Up};

/// Every row of spec 05 키보드 맵 (03 §9.2, 04 §13.1). Lookup order: focused zone, then Pane
/// (if inside a pane), then Window. The first row of a command in the Window or Pane zone is
/// the one its tooltip names.
#[rustfmt::skip]
pub const KEYMAP: &[Binding] = &[
    // 창 전역
    b(W, ALT, Vk::LEFT, Command::GoBack),
    b(W, ALT, Vk::RIGHT, Command::GoForward),
    b(W, ALT, Vk::UP, Command::GoUp),
    b(W, NONE, Vk::f(5), Command::Refresh),
    b(W, CTRL, Vk::letter(b'C'), Command::Copy),
    b(W, CTRL, Vk::letter(b'X'), Command::Cut),
    b(W, CTRL, Vk::letter(b'V'), Command::Paste),
    b(W, NONE, Vk::DELETE, Command::Delete),
    b(W, SHIFT, Vk::DELETE, Command::DeleteForGood),
    b(W, NONE, Vk::f(2), Command::BeginRename),
    b(W, CTRL_SHIFT, Vk::letter(b'N'), Command::NewFolder),
    b(W, NONE, Vk::TAB, Command::NextPane),
    b(W, NONE, Vk::f(6), Command::NextPane),
    b(W, CTRL_ALT, Vk::letter(b'C'), Command::CopyToOther),
    b(W, CTRL_ALT, Vk::letter(b'M'), Command::MoveToOther),
    b(W, CTRL_ALT, Vk::letter(b'O'), Command::OpenOther),
    b(W, CTRL, Vk::letter(b'T'), Command::NewTab),
    b(W, CTRL, Vk::letter(b'W'), Command::CloseTab),
    b(W, CTRL, Vk::TAB, Command::NextTab),
    b(W, CTRL, Vk::NEXT, Command::NextTab),
    b(W, CTRL_SHIFT, Vk::TAB, Command::PrevTab),
    b(W, CTRL, Vk::PRIOR, Command::PrevTab),
    b(W, CTRL_SHIFT, Vk::letter(b'T'), Command::ReopenTab),
    b(W, CTRL, Vk::digit(1), Command::SortBy(SortKey::Name)),
    b(W, CTRL, Vk::digit(2), Command::SortBy(SortKey::Size)),
    b(W, CTRL, Vk::digit(3), Command::SortBy(SortKey::Type)),
    b(W, CTRL, Vk::digit(4), Command::SortBy(SortKey::Modified)),
    b(W, CTRL_SHIFT, Vk::digit(1), Command::ViewAs(ViewMode::Details)),
    b(W, CTRL_SHIFT, Vk::digit(2), Command::ViewAs(ViewMode::List)),
    b(W, CTRL_SHIFT, Vk::digit(3), Command::ViewAs(ViewMode::Tiles)),
    b(W, CTRL_SHIFT, Vk::digit(4), Command::ViewAs(ViewMode::LargeIcons)),
    b(W, CTRL, Vk::letter(b'F'), Command::FocusSearch),
    // 페인 안
    b(P, CTRL, Vk::letter(b'L'), Command::EditAddress),
    b(P, ALT, Vk::letter(b'D'), Command::EditAddress),
    // 목록
    b(L, NONE, Vk::UP, mv(Up, Extend::Move)),
    b(L, NONE, Vk::DOWN, mv(Down, Extend::Move)),
    b(L, NONE, Vk::LEFT, mv(Left, Extend::Move)),
    b(L, NONE, Vk::RIGHT, mv(Right, Extend::Move)),
    b(L, NONE, Vk::HOME, mv(Home, Extend::Move)),
    b(L, NONE, Vk::END, mv(End, Extend::Move)),
    b(L, NONE, Vk::PRIOR, mv(PageUp, Extend::Move)),
    b(L, NONE, Vk::NEXT, mv(PageDown, Extend::Move)),
    b(L, SHIFT, Vk::UP, mv(Up, Range)),
    b(L, SHIFT, Vk::DOWN, mv(Down, Range)),
    b(L, SHIFT, Vk::LEFT, mv(Left, Range)),
    b(L, SHIFT, Vk::RIGHT, mv(Right, Range)),
    b(L, SHIFT, Vk::HOME, mv(Home, Range)),
    b(L, SHIFT, Vk::END, mv(End, Range)),
    b(L, SHIFT, Vk::PRIOR, mv(PageUp, Range)),
    b(L, SHIFT, Vk::NEXT, mv(PageDown, Range)),
    b(L, CTRL, Vk::UP, mv(Up, FocusOnly)),
    b(L, CTRL, Vk::DOWN, mv(Down, FocusOnly)),
    b(L, CTRL, Vk::LEFT, mv(Left, FocusOnly)),
    b(L, CTRL, Vk::RIGHT, mv(Right, FocusOnly)),
    b(L, CTRL, Vk::SPACE, Command::ToggleFocused),
    b(L, NONE, Vk::RETURN, Command::OpenFocused),
    b(L, CTRL, Vk::letter(b'A'), Command::SelectAll),
    b(L, NONE, Vk::ESCAPE, Command::StopSearch),
    // 주소 상자 (Enter arrives as `Input::AddressSubmit` from the box itself)
    b(A, ANY, Vk::ESCAPE, Command::EndAddressEdit),
    // 검색 상자 (Enter arrives as `Input::SearchSubmit` from the box itself)
    b(&[Zone::Search], ANY, Vk::ESCAPE, Command::LeaveSearch),
    // 이름 편집기: Enter arrives as the commit input from the box itself; the rest are swallowed
    b(&[Zone::RenameEditor], EDITING, Vk::ESCAPE, Command::CancelRename),
    b(&[Zone::TabTitleEditor], EDITING, Vk::ESCAPE, Command::CancelTitleEdit),
    b(&[Zone::FavoriteEditor], EDITING, Vk::ESCAPE, Command::FavCancelRename),
    b(E, EDITING, Vk::RETURN, Command::Swallow),
    b(E, EDITING, Vk::UP, Command::Swallow),
    b(E, EDITING, Vk::DOWN, Command::Swallow),
    b(E, EDITING, Vk::LEFT, Command::Swallow),
    b(E, EDITING, Vk::RIGHT, Command::Swallow),
    b(E, EDITING, Vk::HOME, Command::Swallow),
    b(E, EDITING, Vk::END, Command::Swallow),
    b(E, EDITING, Vk::PRIOR, Command::Swallow),
    b(E, EDITING, Vk::NEXT, Command::Swallow),
    b(E, EDITING, Vk::TAB, Command::Swallow),
    b(E, EDITING, Vk::DELETE, Command::Swallow),
    b(E, EDITING, Vk::BACK, Command::Swallow),
    b(E, EDITING, Vk::f(2), Command::Swallow),
    b(E, EDITING, Vk::f(5), Command::Swallow),
    b(E, ModsMatch::WithCtrl, Vk::SPACE, Command::Swallow),
    // 트리, 설정 화면: no rows (the tree widget's own keys; spec 05 트리·설정 화면)
];

fn lookup(zone: Zone, chord: Chord) -> Option<Command> {
    KEYMAP
        .iter()
        .find(|row| {
            row.zones.contains(&zone) && row.key == chord.vk && row.mods.matches(chord.mods)
        })
        .map(|row| row.cmd)
}

/// The zone whose row took the key, and its command. Window rows act on the active tab;
/// the others on the pane the key came from.
pub fn route_from(zone: Zone, in_pane: bool, chord: Chord) -> Option<(Zone, Command)> {
    let through = !EDITORS.contains(&zone) || policy::name_editor_lets_shortcuts_through();
    [
        Some(zone),
        (in_pane && through).then_some(Zone::Pane),
        through.then_some(Zone::Window),
    ]
    .into_iter()
    .flatten()
    .find_map(|z| lookup(z, chord).map(|cmd| (z, cmd)))
}

/// Text-producing keys are never in the map: they must reach the focused text box.
/// Returns `None` -> the bridge reports "not handled" so Slint keeps its default.
pub fn route(zone: Zone, in_pane: bool, chord: Chord) -> Option<Command> {
    route_from(zone, in_pane, chord).map(|(_, cmd)| cmd)
}

/// Synchronous "did we take this key?" for Slint's accept/reject. `route` hit, or a
/// printable char in the List zone (type-ahead). Dispatch may only queue, so it cannot answer.
pub fn handles(zone: Zone, in_pane: bool, chord: Chord, text: Option<char>) -> bool {
    route(zone, in_pane, chord).is_some()
        || (zone == Zone::List && text.is_some_and(|c| !c.is_control()))
}

fn key_name(vk: Vk) -> String {
    let name = match vk {
        Vk::LEFT => "←",
        Vk::RIGHT => "→",
        Vk::UP => "↑",
        Vk::DOWN => "↓",
        Vk::TAB => "Tab",
        Vk::RETURN => "Enter",
        Vk::ESCAPE => "Esc",
        Vk::SPACE => "Space",
        Vk::BACK => "Backspace",
        Vk::DELETE => "Delete",
        Vk::HOME => "Home",
        Vk::END => "End",
        Vk::PRIOR => "PageUp",
        Vk::NEXT => "PageDown",
        Vk(code @ 0x70..=0x87) => return format!("F{}", code - 0x6F),
        Vk(code) => return char::from_u32(u32::from(code)).map_or_else(String::new, String::from),
    };
    name.to_string()
}

/// `Ctrl+Shift+1`, `Alt+←`: modifiers in the order Ctrl, Shift, Alt.
pub fn chord_text(m: Mods, vk: Vk) -> String {
    let mut text = String::new();
    for (held, name) in [(m.ctrl, "Ctrl+"), (m.shift, "Shift+"), (m.alt, "Alt+")] {
        if held {
            text.push_str(name);
        }
    }
    text + &key_name(vk)
}

/// Tooltip text: label plus first window/pane chord, e.g. "뒤로 (Alt+←)". Empty for the caption
/// buttons, which have none (spec 05 툴팁과 접근성 이름).
pub fn tooltip(cmd: Command) -> String {
    let label = match cmd {
        Command::Minimize | Command::ToggleMaximize | Command::CloseWindow => return String::new(),
        Command::CollapseTree => "펼친 폴더를 모두 접습니다.",
        _ => spec(cmd).label,
    };
    let chord = KEYMAP.iter().find_map(|row| match row.mods {
        ModsMatch::Exactly(m)
            if row.cmd == cmd
                && (row.zones.contains(&Zone::Window) || row.zones.contains(&Zone::Pane)) =>
        {
            Some(chord_text(m, row.key))
        }
        _ => None,
    });
    match chord {
        Some(chord) => format!("{label} ({chord})"),
        None => label.to_string(),
    }
}

/// Toolbar row; `fold_rank` 0 never folds, smaller ranks fold first (spec 05 툴바 접기).
pub struct ToolbarEntry {
    pub item: BarItem,
    pub fold_rank: u8,
    pub align_right: bool,
}

/// One toolbar or menu slot. Group items expand from their own tables at projection time,
/// so a new view mode or sort key needs no toolbar/menu row (no hand-synced list).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarItem {
    Cmd(Command),
    /// A menu row whose text is not the command's label (the tab menu's `닫기`).
    Named(&'static str, Command),
    Separator,
    /// Dropdown button that opens an app menu.
    Dropdown(MenuId),
    /// One `ViewAs(mode)` per `viewmode::VIEW_MODES` row (toolbar buttons, "보기 모드" submenu).
    ViewModes,
    /// `GroupBy(None)` + one `GroupBy(Some(key))` per sort key ("분류 방법" menu).
    GroupKeys,
    /// Folders from the tab's known-folder list ("알려진 폴더" menu).
    KnownFolders,
    /// A submenu whose rows are another slice.
    Submenu(&'static str, &'static [BarItem]),
}

/// Overflow "···" menu: rows show only when their toolbar group is folded (spec 05 3-2).
pub const MORE_MENU: &[(u8, BarItem)] = &[
    (1, BarItem::Cmd(Command::OpenInEditor)),
    (1, BarItem::Cmd(Command::OpenInTerminal)),
    (3, BarItem::Submenu("보기 모드", &[BarItem::ViewModes])),
    (2, BarItem::Submenu("분류 방법", &[BarItem::GroupKeys])),
];

/// Tab right-click menu (spec 05 3-1). Which rows show is the projection's: `여기서 분할` and
/// `이 페인 닫기` hide when they cannot act, and the pin row names the next action.
pub const TAB_MENU: &[BarItem] = &[
    BarItem::Named("닫기", Command::CloseTab),
    BarItem::Cmd(Command::CloseOtherTabs),
    BarItem::Cmd(Command::CloseTabsToRight),
    BarItem::Separator,
    BarItem::Cmd(Command::DuplicateTab),
    BarItem::Cmd(Command::TogglePin),
    BarItem::Cmd(Command::RenameTab),
    BarItem::Separator,
    BarItem::Cmd(Command::SendTab),
    BarItem::Separator,
    BarItem::Cmd(Command::SplitOnce),
    BarItem::Cmd(Command::ClosePane),
];

/// Tree node menus (spec 05 2): a plain node, a favorite; a favorites group has none.
pub const TREE_NODE_MENU: &[BarItem] = &[BarItem::Cmd(Command::FavPin)];
pub const FAVORITE_MENU: &[BarItem] = &[
    BarItem::Cmd(Command::FavRename),
    BarItem::Cmd(Command::FavUp),
    BarItem::Cmd(Command::FavDown),
    BarItem::Separator,
    BarItem::Cmd(Command::FavUnpin),
];

/// Title bar split menu (spec 05 8): the current count is checked.
pub const SPLIT_MENU: &[BarItem] = &[
    BarItem::Cmd(Command::SetSplit(1)),
    BarItem::Cmd(Command::SetSplit(2)),
    BarItem::Cmd(Command::SetSplit(3)),
    BarItem::Cmd(Command::SetSplit(4)),
];

/// Tray icon menu (spec 06 §8).
pub const TRAY_MENU: &[BarItem] = &[
    BarItem::Cmd(Command::OpenWindow),
    BarItem::Separator,
    BarItem::Cmd(Command::Quit),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuId {
    Split,
    GroupBy,
    KnownFolders,
    More,
    Tab,
    TreeNode,
    Tray,
    /// The address's parent folders, nearest first (spec 05 3-3).
    Crumbs,
}

/// Glyph and tooltip of the button that opens a menu.
pub fn menu_button(id: MenuId) -> (Icon, &'static str) {
    match id {
        MenuId::Split => (Icon::Glyph('\u{E8A9}'), "분할"),
        MenuId::GroupBy => (Icon::Glyph('\u{E8EC}'), "분류 방법"),
        MenuId::KnownFolders => (Icon::Glyph('\u{E8B7}'), "알려진 폴더"),
        MenuId::More => (Icon::Glyph('\u{E712}'), "더 보기"),
        MenuId::Tab | MenuId::TreeNode | MenuId::Tray | MenuId::Crumbs => (Icon::None, ""),
    }
}

const fn tb(item: BarItem, fold_rank: u8) -> ToolbarEntry {
    ToolbarEntry {
        item,
        fold_rank,
        align_right: false,
    }
}

const fn right(item: BarItem) -> ToolbarEntry {
    ToolbarEntry {
        item,
        fold_rank: 0,
        align_right: true,
    }
}

/// Spec 05 3-2. The separator before a group carries the group's rank so they fold together.
pub const TOOLBAR: &[ToolbarEntry] = &[
    tb(BarItem::Cmd(Command::GoBack), 0),
    tb(BarItem::Cmd(Command::GoForward), 0),
    tb(BarItem::Cmd(Command::GoUp), 0),
    tb(BarItem::Separator, 0),
    tb(BarItem::Cmd(Command::Refresh), 0),
    tb(BarItem::Separator, 1),
    tb(BarItem::Cmd(Command::OpenInEditor), 1),
    tb(BarItem::Cmd(Command::OpenInTerminal), 1),
    tb(BarItem::Separator, 3),
    tb(BarItem::ViewModes, 3),
    tb(BarItem::Separator, 2),
    tb(BarItem::Dropdown(MenuId::GroupBy), 2),
    right(BarItem::Dropdown(MenuId::KnownFolders)),
    // "···" is not a row: it appears when any rank folded (layout::fold_toolbar).
];

/// Title bar, left to right (spec 05 1; the caption buttons are drawn apart).
pub const TITLE_BAR: &[BarItem] = &[
    BarItem::Cmd(Command::ToggleTree),
    BarItem::Cmd(Command::PinCurrentFolder),
    BarItem::Dropdown(MenuId::Split),
    BarItem::Cmd(Command::OpenSettings),
];

const EDITOR_ICON: &str = "M70.9 99.3a6.2 6.2 0 0 0 4.9-.2l20.4-9.8a6.2 6.2 0 0 0 3.5-5.6V16.3a6.2 6.2 0 0 0-3.5-5.6L75.8.9a6.2 6.2 0 0 0-7.1 1.2L29.6 37.8 12.6 24.9a4.1 4.1 0 0 0-5.3.2l-5.5 5a4.1 4.1 0 0 0 0 6.1L16.5 50 1.8 63.8a4.1 4.1 0 0 0 0 6.1l5.5 5a4.1 4.1 0 0 0 5.3.2l17-12.9 39.1 35.7a6.2 6.2 0 0 0 2.2 1.4ZM75.2 27.3 45.5 50l29.7 22.7V27.3Z";
const TERMINAL_ICON: &str =
    "M3.4,2.4 L9,8 L3.4,13.6 L1,13.6 L6.6,8 L1,2.4 Z M9.6,12 L15,12 L15,13.7 L9.6,13.7 Z";

/// Icon of a command: a Segoe Fluent glyph or a vector path (VS Code, `>_`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Icon {
    Glyph(char),
    Path(&'static str),
    None,
}

pub struct CommandSpec {
    pub label: &'static str,
    pub icon: Icon,
    /// Grey-out rule for the tab, pane or node `Target` names (spec 03 §25, 04 §13). Re-checked
    /// when the command runs: a watch update can land between the two.
    pub enabled: fn(&App, Target) -> bool,
    /// While its async chain runs, the command is disabled (AsyncRelayCommand default,
    /// spec 03 §2.8 / 04 §13). One flag per command; `App::busy` holds the running ones.
    pub non_reentrant: bool,
}

fn always(_: &App, _: Target) -> bool {
    true
}
fn can_go_back(app: &App, t: Target) -> bool {
    app.tab(t).is_some_and(|tab| tab.nav.history.can_go_back())
}
fn can_go_forward(app: &App, t: Target) -> bool {
    app.tab(t)
        .is_some_and(|tab| tab.nav.history.can_go_forward())
}
fn can_go_up(app: &App, t: Target) -> bool {
    app.tab(t).is_some_and(|tab| {
        tab.results.is_some()
            || tab
                .nav
                .folder
                .as_ref()
                .is_some_and(|f| f.parent().is_some())
    })
}
/// Spec 07 §2.2: a folder to start from, or results to search again.
fn can_search(app: &App, t: Target) -> bool {
    app.tab(t).is_some_and(crate::update::search::box_enabled)
}
fn has_results(app: &App, t: Target) -> bool {
    app.tab(t).is_some_and(|tab| tab.results.is_some())
}
fn searching(app: &App, t: Target) -> bool {
    app.tab(t).is_some_and(crate::update::search::is_searching)
}
fn has_selection(app: &App, t: Target) -> bool {
    app.tab(t)
        .is_some_and(|tab| !tab.inter.selection.is_empty())
}
fn single_selection(app: &App, t: Target) -> bool {
    app.tab(t).is_some_and(|tab| tab.inter.selection.len() == 1)
}
/// Spec 03 §22.2: the executable was found and the folder is not a server root.
fn tool_ready(app: &App, t: Target, terminal: bool) -> bool {
    app.tab(t).is_some_and(|tab| {
        let tools = &tab.chrome.tools;
        let found = if terminal {
            tools.terminal.is_some()
        } else {
            tools.editor.is_some()
        };
        found && tab.here().is_some_and(|f| f.caps().can_run_tools)
    })
}
fn editor_ready(app: &App, t: Target) -> bool {
    tool_ready(app, t, false)
}
fn terminal_ready(app: &App, t: Target) -> bool {
    tool_ready(app, t, true)
}

fn sort_label(key: SortKey) -> &'static str {
    match key {
        SortKey::Name => "이름",
        SortKey::Size => "크기",
        SortKey::Type => "유형",
        SortKey::Modified => "수정한 날짜",
    }
}

fn split_label(n: u8) -> &'static str {
    match n {
        1 => "1분할",
        2 => "2분할",
        3 => "3분할",
        _ => "4분할",
    }
}

const fn s(
    label: &'static str,
    icon: Icon,
    enabled: fn(&App, Target) -> bool,
    non_reentrant: bool,
) -> CommandSpec {
    CommandSpec {
        label,
        icon,
        enabled,
        non_reentrant,
    }
}

const fn g(c: char) -> Icon {
    Icon::Glyph(c)
}

/// `non_reentrant` is the "비동기" column of spec 03 §25 and the list in 04 §13.
pub fn spec(cmd: Command) -> CommandSpec {
    use Command as C;
    use Icon::None as N;
    match cmd {
        C::GoBack => s("뒤로", g('\u{E72B}'), can_go_back, true),
        C::GoForward => s("앞으로", g('\u{E72A}'), can_go_forward, true),
        C::GoUp => s("상위 폴더", g('\u{E74A}'), can_go_up, true),
        C::Refresh => s("새로 고침", g('\u{E72C}'), always, true),
        C::EditAddress => s("주소 편집", N, always, false),
        C::EndAddressEdit => s("주소 편집 끝내기", N, always, false),
        C::FocusSearch => s("검색", N, can_search, false),
        C::StopSearch => s("검색 멈춤", N, searching, false),
        C::LeaveSearch => s("검색 상자 나가기", N, always, false),
        C::SortByLocation => s("위치", N, has_results, false),
        C::OpenKnownFolder(_) => s("알려진 폴더 열기", N, always, true),
        C::OpenCrumb(_) => s("상위 폴더 열기", N, always, true),
        C::MoveFocus(..) => s("포커스 이동", N, always, false),
        C::ToggleFocused => s("선택 토글", N, always, false),
        C::OpenFocused => s("열기", N, always, true),
        C::SelectAll => s("모두 선택", N, always, false),
        C::Copy => s("복사", N, has_selection, false),
        C::Cut => s("잘라내기", N, has_selection, false),
        C::Paste => s("붙여넣기", N, always, true),
        C::Delete => s("삭제", N, has_selection, true),
        C::DeleteForGood => s("영구 삭제", N, has_selection, true),
        C::BeginRename => s("이름 바꾸기", N, single_selection, false),
        C::CancelRename => s("이름 바꾸기 취소", N, always, false),
        C::NewFolder => s("새 폴더", N, always, true),
        C::SortBy(key) => s(sort_label(key), N, always, true),
        C::ViewAs(mode) => {
            let row = viewmode::spec(mode);
            s(row.label, g(row.glyph), always, true)
        }
        C::GroupBy(None) => s("없음", N, always, true),
        C::GroupBy(Some(key)) => s(sort_label(key), N, always, true),
        C::OpenInEditor => s(
            "VS Code 로 열기",
            Icon::Path(EDITOR_ICON),
            editor_ready,
            true,
        ),
        C::OpenInTerminal => s(
            "터미널로 열기",
            Icon::Path(TERMINAL_ICON),
            terminal_ready,
            true,
        ),
        C::NextPane => s("페인 전환", N, always, false),
        C::CopyToOther => s("다른 페인으로 복사", N, always, true),
        C::MoveToOther => s("다른 페인으로 이동", N, always, true),
        C::OpenOther => s("다른 페인의 위치 열기", N, always, true),
        C::ActivateTab => s("탭 활성", N, always, false),
        C::NewTab => s("새 탭", g('\u{E710}'), always, false),
        C::CloseTab => s("탭 닫기", g('\u{E8BB}'), always, true),
        C::CloseOtherTabs => s("다른 탭 모두 닫기", N, always, true),
        C::CloseTabsToRight => s("오른쪽 탭 닫기", N, always, true),
        C::NextTab => s("다음 탭", N, always, false),
        C::PrevTab => s("이전 탭", N, always, false),
        C::ReopenTab => s("닫은 탭 다시 열기", N, always, false),
        C::DuplicateTab => s("복제", N, always, false),
        C::TogglePin => s("탭 고정", N, always, false),
        C::RenameTab => s("이름 바꾸기", N, always, false),
        C::CancelTitleEdit => s("이름 바꾸기 취소", N, always, false),
        C::SendTab => s("다른 페인으로 보내기", N, always, true),
        C::SetSplit(n) => s(split_label(n), N, always, false),
        C::SplitOnce => s("여기서 분할", N, always, false),
        C::ClosePane => s("이 페인 닫기", N, always, false),
        C::ToggleTree => s("폴더 트리 접기", g('\u{E700}'), always, false),
        C::ShowPanel(SidePanel::Tree) => s("폴더 트리", g('\u{E8B7}'), always, false),
        C::ShowPanel(SidePanel::Favorites) => s("즐겨찾기", g('\u{E735}'), always, false),
        C::PinCurrentFolder => s("현재 폴더를 즐겨찾기에 추가", g('\u{E735}'), always, true),
        C::OpenSettings => s("설정", g('\u{E713}'), always, false),
        C::CollapseTree => s("모두 접기", N, always, false),
        C::Minimize => s("최소화", g('\u{E921}'), always, false),
        C::ToggleMaximize => s("최대화", g('\u{E922}'), always, false),
        C::CloseWindow => s("닫기", g('\u{E8BB}'), always, false),
        C::FavPin => s("즐겨찾기에 추가", N, always, true),
        C::FavRename => s("이름 바꾸기", N, always, false),
        C::FavCancelRename => s("이름 바꾸기 취소", N, always, false),
        C::FavUp => s("위로", N, always, true),
        C::FavDown => s("아래로", N, always, true),
        C::FavUnpin => s("즐겨찾기에서 제거", N, always, true),
        C::CloseSettings => s("닫기", g('\u{E8BB}'), always, false),
        C::CheckUpdate => s("업데이트 확인", N, always, true),
        C::OpenStateFolder => s("상태 폴더 열기", N, always, false),
        C::UseCurrentFolderAsStart => s("현재 폴더로", N, always, false),
        C::TestTerminal => s("실행해 보기", N, always, true),
        C::InstallUpdate => s("지금 설치", N, always, false),
        C::DismissUpdate => s("나중에", N, always, false),
        C::DismissCrash => s("닫기", N, always, false),
        C::OpenWindow => s("창 열기", N, always, false),
        C::Quit => s("완전 종료", N, always, false),
        C::Swallow => s("", N, always, false),
    }
}

/// Where a running non-reentrant command is recorded: the tab a tab command acts on, else
/// the workspace (one command object for the window in the C# app).
pub fn scope(app: &App, cmd: Command, target: Target) -> Scope {
    match cmd {
        Command::CopyToOther
        | Command::MoveToOther
        | Command::OpenOther
        | Command::PinCurrentFolder
        | Command::CheckUpdate
        | Command::TestTerminal => Scope::Workspace,
        Command::CloseTab
        | Command::CloseOtherTabs
        | Command::CloseTabsToRight
        | Command::SendTab => app.pane_of(target).map_or(Scope::Workspace, Scope::Pane),
        _ => app
            .tab(target)
            .map_or(Scope::Workspace, |tab| Scope::Tab(tab.id)),
    }
}

/// Whether the command's previous run is still going: a job of its own has not answered, or
/// the open it started has not ended.
fn running(app: &App, cmd: Command, target: Target) -> bool {
    let opening = |tab: &crate::state::Tab| {
        tab.nav.opened_by == Some(Opener::Command(cmd)) && tab.nav.phase != OpenPhase::Idle
    };
    app.busy.contains(&(scope(app, cmd, target), cmd)) || app.tab(target).is_some_and(opening)
}

/// The grey-out rule, plus "not while its previous run is still going".
pub fn enabled(app: &App, cmd: Command, target: Target) -> bool {
    let spec = spec(cmd);
    let held = spec.non_reentrant
        && policy::running_command_is_not_taken_again()
        && running(app, cmd, target);
    (spec.enabled)(app, target) && !held
}
