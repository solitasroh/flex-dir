//! Everything that can happen to the app, as data. Nested by area so `update::step`
//! is a router and each area module matches only its own sub-enum.
use crate::command::{Chord, Command, Zone};
use crate::effect::IoReply;
use crate::state::{NodeId, PaneId, TabId};
use crate::viewmode::{Point, Viewport};

pub enum Msg {
    /// A command from a key, button or menu row. `target` says which tab/pane/node.
    Command {
        cmd: Command,
        target: Target,
    },
    Input(Input),
    Io(IoReply),
    Life(Life),
    Timer(TimerId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Active pane's active tab (keyboard, title bar).
    Active,
    Pane(PaneId),
    Tab(TabId),
    Node(NodeId),
}

/// Raw-ish input the bridge forwards. Interpretation (click vs. deferred click vs. marquee,
/// double-click counting, drag threshold) is core logic and tested from the spec tables.
pub enum Input {
    Key {
        zone: Zone,
        in_pane: Option<PaneId>,
        chord: Chord,
        text: Option<char>,
    },
    Pointer {
        tab: TabId,
        ev: PointerEv,
    },
    Viewport {
        tab: TabId,
        viewport: Viewport,
    },
    /// Every keystroke in the address box (two-way text); never opens anything.
    AddressEdit {
        tab: TabId,
        text: String,
    },
    /// Enter in the address box or a breadcrumb click: the one path that opens a typed address.
    AddressSubmit {
        tab: TabId,
        text: String,
    },
    RenameCommit {
        tab: TabId,
        text: String,
    },
    TitleCommit {
        tab: TabId,
        text: String,
    },
    FavLabelCommit {
        node: NodeId,
        text: String,
    },
    ColumnDrag {
        pane: PaneId,
        column: u8,
        width: f32,
    },
    ColumnAutofit {
        pane: PaneId,
        column: u8,
        measured: Vec<f32>,
    },
    SplitterDragEnd {
        axis: Axis,
        before: f32,
        after: f32,
    },
    TreeWidth(f32),
    TreeExpand {
        node: NodeId,
        expanded: bool,
    },
    TreeSelect(NodeId),
    TabStripWheel {
        pane: PaneId,
        delta: i32,
    },
    TabDrop {
        tab: TabId,
        onto: PaneId,
        gap: Option<usize>,
    },
    /// OLE drop on the window; zone rects were read from Slint at DragEnter.
    FilesDropped {
        paths: Vec<Vec<u16>>,
        at: DropPoint,
        effect: DropEffect,
    },
    SettingText {
        key: &'static str,
        text: String,
    },
    SettingPick {
        key: &'static str,
        value: &'static str,
    },
    WindowPlacement {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        maximized: bool,
        minimized: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Axis {
    Columns,
    Rows,
}

pub enum PointerEv {
    Down {
        at: Point,
        button: Button,
        mods: crate::command::Mods,
        list_had_focus: bool,
        on_header: Option<usize>,
    },
    Up {
        at: Point,
        button: Button,
        mods: crate::command::Mods,
    },
    Move {
        at: Point,
        left_down: bool,
        mods: crate::command::Mods,
    },
    CaptureLost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

pub enum DropPoint {
    Item { tab: TabId, slot: Option<usize> },
    TabStrip(PaneId),
    Tree,
    Nowhere,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropEffect {
    Copy,
    Move,
    Link,
    None,
}

pub enum Life {
    /// First run, second instance, tray "창 열기" (spec 06 §5).
    Activate {
        args: Vec<String>,
    },
    WindowShown,
    WindowDeactivated,
    CloseRequested,
    SessionEnding,
    Quit,
    SystemThemeChanged,
    /// A caught panic during a step; decides recover vs. fatal (spec 04 §12, 06 §11).
    Panicked {
        what: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimerId {
    Backoff(TabId, u32),
    RenameClick(TabId),
}
