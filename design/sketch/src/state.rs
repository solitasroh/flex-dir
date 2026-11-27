//! The application state. One tree, one owner (the UI thread), one writer (`update::step`).
//! Fields are `pub(crate)`: the bridge reads through `view::project`, never pokes state.
//!
//! The C# `PaneViewModel` (3,400 lines) is split here by concern into sub-structs; reducer
//! functions take the sub-structs they need, not the whole `Tab`.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crate::command::Command;
use crate::item::{Entry, UtcTicks};
use crate::location::Location;
use crate::settings::{Settings, TerminalChoice};
use crate::sort::{SortKey, SortSpec};
use crate::text::{Name, WStr};
use crate::viewmode::{Point, Viewport, ViewMode};

/// Never reused within a process. Tickets carry these; a reply for a closed tab finds nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaneId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub u64);

/// Generation of a tab's open. Bumped first on every open (spec 01 §10.1, 03 §2.3-1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Gen(pub u32);

pub struct App {
    pub(crate) ws: Workspace,
    pub(crate) tree: Tree,
    pub(crate) settings: SettingsState,
    pub(crate) update: UpdateNotice,
    pub(crate) crash: CrashNotice,
    /// (ext, is_dir, px) -> icon; shared by all tabs, survives folder changes (spec 03 §17.2).
    pub(crate) icons: HashMap<(WStr, bool, u32), IconState>,
    /// Non-reentrant commands whose async chain is still running.
    pub(crate) busy: HashSet<(Scope, Command)>,
    /// Last successfully written global state, for persist-if-changed (spec 04 §4.2).
    pub(crate) last_saved: Option<crate::persist::GlobalViewState>,
    pub(crate) next_id: u64,
    pub(crate) window: WindowState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Tab(TabId),
    Pane(PaneId),
    Workspace,
}

pub struct Workspace {
    /// Slot order = screen slots; longer than `visible` when panes are folded (spec 04 §1.4).
    pub(crate) panes: Vec<Pane>,
    pub(crate) visible: u8,
    pub(crate) active: PaneId,
    /// Most recent last; new panes go to the front (spec 04 §2.3).
    pub(crate) mru: Vec<PaneId>,
    pub(crate) col_ratio: f64,
    pub(crate) row_ratio: f64,
    /// Depth 10, process lifetime (spec 04 §6.10).
    pub(crate) closed: VecDeque<ClosedTab>,
}

pub struct ClosedTab {
    pub(crate) pane: PaneId,
    pub(crate) index: usize,
    pub(crate) folder: Location,
    pub(crate) pinned: bool,
    pub(crate) title: Option<String>,
}

/// A screen cell: a tab list plus what the pane owns for all its tabs (spec 04 §6.1).
pub struct Pane {
    pub(crate) id: PaneId,
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active: TabId,
    pub(crate) columns: [f32; 4],
    pub(crate) show_hidden: bool,
    pub(crate) terminal: TerminalChoice,
    /// Horizontal offset of the tab strip; reveal only when the active tab changed.
    pub(crate) strip_offset: f32,
    pub(crate) strip_revealed: Option<TabId>,
}

/// One folder view (the C# PaneViewModel), grouped by concern.
pub struct Tab {
    pub(crate) id: TabId,
    pub(crate) nav: Nav,
    pub(crate) content: Content,
    pub(crate) inter: Interaction,
    pub(crate) watch: Watch,
    pub(crate) visuals: Visuals,
    pub(crate) chrome: Chrome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Idle,
    Enumerating,
    Empty,
    Error,
}

pub struct Nav {
    pub(crate) folder: Option<Location>,
    pub(crate) pending: Option<Location>,
    pub(crate) history: History,
    pub(crate) gen: Gen,
    pub(crate) phase: OpenPhase,
    pub(crate) address_edit: String,
    pub(crate) address_editing: bool,
    pub(crate) free_space: Option<(u64, u64)>,
}

/// Where the current open is. Each phase names the reply it waits for.
#[derive(Clone, Debug, PartialEq)]
pub enum OpenPhase {
    Idle,
    /// Waiting for the folder's view state; enumeration starts after it (spec 03 §2.3-3).
    LoadingView { target: Location, moving: bool, reason: OpenReason },
    Enumerating { moving: bool, batches: u32, shown: usize },
    /// NotFound climbs once; keeps the vanished folder's message (spec 03 §2.6).
    Climbing { vanished_message: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenReason {
    Navigate,
    History,
    Refresh,
    OverflowRefresh,
    TabActivated,
    PolicyChanged,
}

pub struct History {
    pub(crate) items: Vec<Location>,
    pub(crate) index: usize,
}

pub struct Content {
    pub(crate) entries: Vec<Arc<Entry>>,
    /// Bumped on every list change; compute jobs carry it and are dropped when it moved.
    pub(crate) rev: u64,
    pub(crate) view: FolderView,
    /// Batches collected during a same-folder reread (merge path, spec 03 §2.4).
    pub(crate) reread_buffer: Vec<Arc<Entry>>,
    /// Derived slot list for Details+grouping (headers + entries); rebuilt lazily.
    pub(crate) slots_cache: Option<Vec<crate::viewmode::Slot>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FolderView {
    pub(crate) mode: ViewMode,
    pub(crate) sort: SortSpec,
    pub(crate) group: Option<SortKey>,
    pub(crate) collapsed: Vec<WStr>,
}

pub struct Interaction {
    pub(crate) selection: Selection,
    pub(crate) focus: Option<Name>,
    pub(crate) renaming: Option<Name>,
    pub(crate) typeahead: TypeAhead,
    pub(crate) viewport: Viewport,
    pub(crate) pointer: PointerState,
    /// Name waiting to be scrolled into view once it appears (spec 05 포커스 따라 스크롤).
    pub(crate) reveal_pending: Option<Name>,
}

pub struct Selection {
    pub(crate) names: Vec<Name>,
    pub(crate) anchor: Option<Name>,
}

pub struct TypeAhead {
    pub(crate) prefix: Vec<u16>,
    pub(crate) last_ms: Option<u64>,
}

/// Mouse state machine of the item area (spec 05 마우스 동작): deferred click, re-click
/// rename timer, marquee, drag-out threshold. Pure; timestamps come from `Env`.
pub enum PointerState {
    Idle,
    Pressed { at: Point, slot: Option<usize>, had_focus: bool, was_sole: bool, deferred: bool, t_ms: u64 },
    Marquee { origin: Point, original: Vec<Name>, drawn: bool },
    RenameArmed { name: Name },
}

pub struct Watch {
    pub(crate) active: bool,
    /// Changes received while enumerating; applied after (spec 03 §4.3-1).
    pub(crate) held: Vec<crate::item::FolderChange>,
    pub(crate) overflow_count: u32,
    pub(crate) last_overflow_ms: Option<u64>,
    pub(crate) throttled: bool,
}

pub struct Visuals {
    /// Bumped whenever the visible window changes; thumbnail replies of older gens are dropped.
    pub(crate) gen: u32,
    pub(crate) visible: Vec<Name>,
    pub(crate) thumbs: HashMap<Name, ThumbState>,
}

pub enum ThumbState {
    Asked,
    Done(Option<Pixels>),
}

pub enum IconState {
    Pending,
    Done(Option<Pixels>),
}

/// RGBA8 premultiplied, converted from shell BGRA once in the executor.
#[derive(Clone, Debug)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<[u8]>,
}

pub struct Chrome {
    pub(crate) title: Option<String>,
    pub(crate) title_editing: bool,
    pub(crate) pinned: bool,
    pub(crate) status: Status,
    pub(crate) message: Option<String>,
    pub(crate) known_folders: KnownFolders,
    pub(crate) tools: Tools,
}

pub enum KnownFolders {
    NotAsked,
    Asking,
    Ready(Vec<(String, Location, Option<Pixels>)>),
    Failed,
}

pub struct Tools {
    pub(crate) editor: Option<String>,
    pub(crate) terminal: Option<String>,
    pub(crate) detected_once: bool,
    pub(crate) detect_gen: u32,
}

pub struct Tree {
    pub(crate) visible: bool,
    pub(crate) width: f32,
    pub(crate) favorites: Vec<Favorite>,
    pub(crate) favorites_expanded: bool,
    pub(crate) roots: Vec<TreeNode>,
    pub(crate) selected: Option<NodeId>,
    pub(crate) show_hidden: bool,
}

pub struct Favorite {
    pub(crate) path: Location,
    pub(crate) label: String,
    pub(crate) editing: Option<String>,
}

pub struct TreeNode {
    pub(crate) id: NodeId,
    pub(crate) label: String,
    pub(crate) location: Location,
    pub(crate) network: bool,
    pub(crate) expanded: bool,
    pub(crate) children: Children,
}

pub enum Children {
    Unread,
    Reading,
    Read(Vec<TreeNode>),
}

pub struct SettingsState {
    pub(crate) value: Settings,
    pub(crate) os_dark: bool,
    pub(crate) open: bool,
    pub(crate) loading: bool,
    pub(crate) start_folder_text: String,
    pub(crate) start_folder_error: Option<String>,
    pub(crate) update_status: String,
    pub(crate) terminal_test: Option<String>,
}

pub enum UpdateNotice {
    None,
    Ready { version: String },
}

pub struct CrashNotice {
    pub(crate) recovered_at: VecDeque<UtcTicks>,
    pub(crate) message: Option<String>,
}

pub struct WindowState {
    pub(crate) placement: Option<crate::persist::WindowPlacement>,
    pub(crate) shown: bool,
}
