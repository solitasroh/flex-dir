//! Everything that can happen to the app, as data. Nested by area so `update::step`
//! is a router and each area module matches only its own sub-enum.
use crate::command::{Chord, Command, MenuId, Mods, Zone};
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
    /// A key the focused element did not consume. `chord` is the virtual key and modifiers;
    /// `text` the first character the key produced, for type-ahead only.
    Key {
        zone: Zone,
        in_pane: Option<PaneId>,
        chord: Chord,
        text: Option<char>,
    },
    /// The item area of `tab`, in its viewport coordinates (0,0 = the visible top-left).
    ///
    /// Only presses on the item area itself come here. The scroll bars are the scroll view's
    /// own, beside the viewport, and a press on them never arrives: scrolling by its thumb
    /// keeps the selection and starts no marquee (`design/behavior-decisions.md` A-2). So
    /// does a press on the rename editor, which is a text box drawn over its cell. A point
    /// outside the viewport is not an item-area press and is ignored.
    Pointer {
        tab: TabId,
        ev: PointerEv,
    },
    /// The mouse back/forward buttons, anywhere in the window: the pane under the pointer, if
    /// any, becomes active and its active tab moves (spec 04 §2.5).
    NavButton {
        pane: Option<PaneId>,
        forward: bool,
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
    /// Every keystroke in the search box (spec 07 §2).
    SearchEdit {
        tab: TabId,
        text: String,
    },
    /// Enter in the search box.
    SearchSubmit {
        tab: TabId,
    },
    /// Esc in the search box: stops this tab's search, or else gives the list focus.
    SearchEscape {
        tab: TabId,
    },
    /// The `.*` button: one setting for the window (spec 07 §3.2).
    SearchRegex {
        tab: TabId,
        on: bool,
    },
    /// The address box lost focus: back to the breadcrumb, the typed text kept.
    AddressBlur {
        tab: TabId,
    },
    /// Enter in the rename editor, with its text.
    RenameCommit {
        tab: TabId,
        text: String,
    },
    /// The rename editor lost focus: the rename is cancelled (spec 05 포커스 규칙).
    RenameFocusLost {
        tab: TabId,
    },
    /// A dropdown button, the column header's right click or the tray icon: open that menu
    /// at a screen point (physical pixels).
    OpenMenu {
        menu: MenuId,
        target: Target,
        at: (i32, i32),
    },
    /// Width the pane's toolbar row has for its items, after its own padding.
    ToolbarWidth {
        pane: PaneId,
        width: f32,
    },
    /// Width the pane's tab strip has for its tabs.
    TabStripWidth {
        pane: PaneId,
        width: f32,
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
    /// A text box of the settings panel lost focus with this text.
    SettingText {
        key: &'static str,
        text: String,
    },
    /// A check box of the settings panel was set.
    SettingCheck {
        key: &'static str,
        checked: bool,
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
    /// Physical pixels per logical pixel on the window's monitor.
    DisplayScale {
        scale: f32,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum Axis {
    Columns,
    Rows,
}

/// Group headers, entries and empty space are told apart by core's hit test, not here.
pub enum PointerEv {
    Down {
        at: Point,
        button: Button,
        mods: Mods,
        /// Whether the list had keyboard focus before this press.
        list_had_focus: bool,
    },
    Up {
        at: Point,
        button: Button,
        mods: Mods,
        /// The same point on the screen in physical pixels, for the shell context menu.
        screen: (i32, i32),
    },
    Move {
        at: Point,
        left_down: bool,
        mods: Mods,
    },
    /// The item area itself lost the mouse capture; a child losing it does not count.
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
    /// Over a pane's item area, in its viewport coordinates; core hit-tests the folder under it.
    Item {
        tab: TabId,
        at: Point,
    },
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
    /// `WM_SETTINGCHANGE` named `ImmersiveColorSet`: the OS theme is read again.
    SystemThemeChanged,
    /// A caught panic during a step; decides recover vs. fatal (spec 04 §12, 06 §11).
    Panicked {
        what: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TimerId {
    Backoff(TabId, u32),
    /// The re-click rename wait, numbered: there is no cancelling a timer, so a later click
    /// supersedes it by number.
    RenameClick(TabId, u32),
}
