//! Every user-invokable action, the key map per focus zone, the toolbar and the app menus.
//! Spec 03 §9.2/§25, 04 §6.15/§13, 05 기능 요소·키보드 맵·툴바 접기.
//!
//! Single source: tooltips with shortcuts ("뒤로 (Alt+←)") are derived from `KEYMAP`;
//! toolbar, "···" overflow menu, tab/tree/sort/split menus are rows that name a `Command`.
//! `spec()` is an exhaustive match, so a new variant without a spec does not compile.
use crate::sort::SortKey;
use crate::state::App;
use crate::viewmode::{Move, ViewMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    // navigation (active tab)
    GoBack,
    GoForward,
    GoUp,
    Refresh,
    EditAddress,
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
    NewTab,
    CloseTab,
    NextTab,
    PrevTab,
    ReopenTab,
    DuplicateTab,
    TogglePin,
    RenameTab,
    SendTab,
    SetSplit(u8),
    SplitOnce,
    ClosePane,
    // window-level
    ToggleTree,
    PinCurrentFolder,
    OpenSettings,
    CollapseTree,
    // tree favorites
    FavPin,
    FavRename,
    FavUp,
    FavDown,
    FavUnpin,
    /// Key consumed with no effect (rename editor swallow list, spec 03 §12.2).
    Swallow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Extend {
    Move,
    Range,
    FocusOnly,
}

/// Where keyboard focus is. Slint reports it with every key event the focused element
/// did not consume; routing then is a table lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Zone {
    /// Anywhere in the window; consulted after the specific zone.
    Window,
    /// Anywhere inside one pane (Ctrl+L / Alt+D, spec 05 페인 안).
    Pane,
    List,
    Address,
    RenameEditor,
    TabTitleEditor,
    Tree,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Enter,
    Escape,
    Tab,
    Space,
    Delete,
    Backspace,
    F(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub key: Key,
    pub mods: Mods,
}

pub struct Binding {
    pub zone: Zone,
    pub chord: Chord,
    pub cmd: Command,
}

const fn k(key: Key) -> Chord {
    Chord {
        key,
        mods: Mods {
            ctrl: false,
            shift: false,
            alt: false,
        },
    }
}
const fn ctrl(key: Key) -> Chord {
    Chord {
        key,
        mods: Mods {
            ctrl: true,
            shift: false,
            alt: false,
        },
    }
}
const fn alt(key: Key) -> Chord {
    Chord {
        key,
        mods: Mods {
            ctrl: false,
            shift: false,
            alt: true,
        },
    }
}

/// Excerpt. The real table holds every row of spec 05 키보드 맵 and the rename-editor
/// swallow list. Lookup order: focused zone, then Pane (if inside a pane), then Window.
pub const KEYMAP: &[Binding] = &[
    Binding {
        zone: Zone::Window,
        chord: alt(Key::Left),
        cmd: Command::GoBack,
    },
    Binding {
        zone: Zone::Window,
        chord: alt(Key::Right),
        cmd: Command::GoForward,
    },
    Binding {
        zone: Zone::Window,
        chord: alt(Key::Up),
        cmd: Command::GoUp,
    },
    Binding {
        zone: Zone::Window,
        chord: k(Key::F(5)),
        cmd: Command::Refresh,
    },
    Binding {
        zone: Zone::Window,
        chord: ctrl(Key::Char('w')),
        cmd: Command::CloseTab,
    },
    Binding {
        zone: Zone::Window,
        chord: k(Key::Tab),
        cmd: Command::NextPane,
    },
    Binding {
        zone: Zone::Pane,
        chord: ctrl(Key::Char('l')),
        cmd: Command::EditAddress,
    },
    Binding {
        zone: Zone::List,
        chord: k(Key::Enter),
        cmd: Command::OpenFocused,
    },
    Binding {
        zone: Zone::RenameEditor,
        chord: k(Key::Tab),
        cmd: Command::Swallow,
    },
    Binding {
        zone: Zone::RenameEditor,
        chord: k(Key::Escape),
        cmd: Command::CancelRename,
    },
];

/// Text-producing keys are never in the map: they must reach the focused text box.
/// Returns `None` -> the bridge reports "not handled" so Slint keeps its default.
pub fn route(_zone: Zone, _in_pane: bool, _chord: Chord) -> Option<Command> {
    todo!()
}

/// Synchronous "did we take this key?" for Slint's accept/reject. `route` hit, or a
/// printable char in the List zone (type-ahead). Dispatch may only queue, so it cannot answer.
pub fn handles(zone: Zone, in_pane: bool, chord: Chord, text: Option<char>) -> bool {
    route(zone, in_pane, chord).is_some()
        || (zone == Zone::List && text.is_some_and(|c| !c.is_control()))
}

/// Tooltip text: label plus first window/pane chord, e.g. "뒤로 (Alt+←)".
pub fn tooltip(_cmd: Command) -> String {
    todo!()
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuId {
    Split,
    GroupBy,
    KnownFolders,
    More,
    Tab,
    TreeNode,
    Tray,
}

const fn tb(item: BarItem, fold_rank: u8) -> ToolbarEntry {
    ToolbarEntry {
        item,
        fold_rank,
        align_right: false,
    }
}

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
    ToolbarEntry {
        item: BarItem::Dropdown(MenuId::KnownFolders),
        fold_rank: 0,
        align_right: true,
    },
    // "···" is not a row: it appears when any rank folded (layout::fold_toolbar).
];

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
    /// Grey-out rule (spec 03 §25, 04 §13). Re-checked inside the handler at run time.
    pub enabled: fn(&App) -> bool,
    /// While its async chain runs, the command is disabled (AsyncRelayCommand default,
    /// spec 03 §2.8 / 04 §13). One flag per command; `BusySet` in state does the rest.
    pub non_reentrant: bool,
}

pub fn spec(_cmd: Command) -> CommandSpec {
    todo!("exhaustive match over Command")
}
