//! The application state. One tree, one owner (the UI thread), one writer (`update::step`).
//! Fields are `pub(crate)`: the bridge reads through `view::project`, never pokes state.
//!
//! The C# `PaneViewModel` (3,400 lines) is split here by concern into sub-structs; reducer
//! functions take the sub-structs they need, not the whole `Tab`.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crate::command::Command;
use crate::effect::CancelKey;
use crate::history::History;
use crate::item::{ChangeBatch, Entry, FolderChange, UtcTicks};
use crate::layout::TREE_DEFAULT_WIDTH;
use crate::location::Location;
use crate::persist::{FolderView, GlobalViewState, WindowPlacement, DEFAULT_COLUMNS};
use crate::selection::Selection;
use crate::settings::{terminal_choice, Settings, TerminalChoice};
use crate::text::{Name, WStr};
use crate::viewmode::{GroupHeader, Point, Slot, Viewport};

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

#[expect(
    dead_code,
    reason = "fields read by update::lifecycle, settings, visuals and commands, not written yet"
)]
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
    pub(crate) last_saved: Option<GlobalViewState>,
    pub(crate) next_id: u64,
    pub(crate) window: WindowState,
}

impl App {
    /// One pane holding one tab that has opened nothing yet.
    pub fn new(settings: Settings) -> App {
        let (pane, tab) = (PaneId(1), TabId(2));
        App {
            ws: Workspace {
                panes: vec![Pane {
                    id: pane,
                    tabs: vec![Tab::new(tab)],
                    active: tab,
                    columns: DEFAULT_COLUMNS,
                    show_hidden: settings.show_hidden,
                    terminal: terminal_choice(&settings),
                    strip_offset: 0.0,
                    strip_revealed: None,
                }],
                visible: 1,
                active: pane,
                mru: vec![pane],
                col_ratio: 0.5,
                row_ratio: 0.5,
                closed: VecDeque::new(),
            },
            tree: Tree {
                visible: true,
                width: TREE_DEFAULT_WIDTH,
                favorites: Vec::new(),
                favorites_expanded: true,
                roots: Vec::new(),
                selected: None,
                show_hidden: settings.show_hidden,
            },
            settings: SettingsState {
                value: settings,
                os_dark: false,
                open: false,
                loading: false,
                start_folder_text: String::new(),
                start_folder_error: None,
                update_status: String::new(),
                terminal_test: None,
            },
            update: UpdateNotice::None,
            crash: CrashNotice {
                recovered_at: VecDeque::new(),
                message: None,
            },
            icons: HashMap::new(),
            busy: HashSet::new(),
            last_saved: None,
            next_id: 3,
            window: WindowState {
                placement: None,
                shown: false,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    Tab(TabId),
    Pane(PaneId),
    Workspace,
}

#[expect(
    dead_code,
    reason = "fields read by update::tabs and workspace, not written yet"
)]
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

impl Workspace {
    pub(crate) fn active_pane(&self) -> &Pane {
        self.panes
            .iter()
            .find(|p| p.id == self.active)
            .expect("the active pane is one of the panes")
    }
    pub(crate) fn visible_panes(&self) -> &[Pane] {
        &self.panes[..usize::from(self.visible).min(self.panes.len())]
    }
}

#[expect(dead_code, reason = "fields read by update::tabs, not written yet")]
pub struct ClosedTab {
    pub(crate) pane: PaneId,
    pub(crate) index: usize,
    pub(crate) folder: Location,
    pub(crate) pinned: bool,
    pub(crate) title: Option<String>,
}

/// A screen cell: a tab list plus what the pane owns for all its tabs (spec 04 §6.1).
#[expect(
    dead_code,
    reason = "fields read by update::tabs and tools, not written yet"
)]
pub struct Pane {
    pub(crate) id: PaneId,
    pub(crate) tabs: Vec<Tab>,
    pub(crate) active: TabId,
    /// Details column widths: name, size, type, modified.
    pub(crate) columns: [f64; 4],
    pub(crate) show_hidden: bool,
    pub(crate) terminal: TerminalChoice,
    /// Horizontal offset of the tab strip; reveal only when the active tab changed.
    pub(crate) strip_offset: f32,
    pub(crate) strip_revealed: Option<TabId>,
}

impl Pane {
    pub(crate) fn active_tab(&self) -> &Tab {
        self.tabs
            .iter()
            .find(|t| t.id == self.active)
            .expect("the active tab is one of the pane's tabs")
    }
    pub(crate) fn active_tab_mut(&mut self) -> &mut Tab {
        let active = self.active;
        self.tabs
            .iter_mut()
            .find(|t| t.id == active)
            .expect("the active tab is one of the pane's tabs")
    }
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

impl Tab {
    pub(crate) fn new(id: TabId) -> Tab {
        Tab {
            id,
            nav: Nav {
                folder: None,
                pending: None,
                history: History::default(),
                gen: Gen::default(),
                phase: OpenPhase::Idle,
                climbed_from: None,
                awaiting_release: None,
                address_edit: String::new(),
                address_editing: false,
                free_space: String::new(),
            },
            content: Content {
                entries: Vec::new(),
                rev: 0,
                view: FolderView::default(),
                reread_buffer: Vec::new(),
                slots_cache: None,
            },
            inter: Interaction {
                selection: Selection::default(),
                focus: None,
                renaming: None,
                typeahead: TypeAhead {
                    prefix: Vec::new(),
                    last_ms: None,
                },
                viewport: Viewport::default(),
                pointer: PointerState::Idle,
                reveal_pending: None,
            },
            watch: Watch {
                active: false,
                held: Vec::new(),
                applying: None,
                overflow_count: 0,
                last_overflow_ms: None,
                throttled: false,
                reread_due: false,
            },
            visuals: Visuals {
                gen: 0,
                visible: Vec::new(),
                thumbs: HashMap::new(),
            },
            chrome: Chrome {
                title: None,
                title_editing: false,
                pinned: false,
                status: Status::Idle,
                message: None,
                known_folders: KnownFolders::NotAsked,
                tools: Tools {
                    editor: None,
                    terminal: None,
                    detected_once: false,
                    detect_gen: 0,
                },
            },
        }
    }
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
    /// Reason line of the vanished folder this open climbed up from (spec 03 §2.6). It
    /// replaces the count summary once the parent is listed, and stops a second climb.
    pub(crate) climbed_from: Option<String>,
    /// The watch a leaving tab let go of; this tab opens when its `Reply::Released` arrives
    /// (spec 03 §4.6).
    pub(crate) awaiting_release: Option<CancelKey>,
    pub(crate) address_edit: String,
    pub(crate) address_editing: bool,
    /// Frozen when the answer arrives; empty while unknown, never `0 B` (spec 03 §18.2).
    pub(crate) free_space: String,
}

/// Where the current open is. Each phase names the reply it waits for.
#[derive(Clone, Debug, PartialEq)]
pub enum OpenPhase {
    Idle,
    /// Waiting for the folder's view state; enumeration starts after it (spec 03 §2.3-3).
    LoadingView {
        target: Location,
        moving: bool,
        reason: OpenReason,
    },
    Enumerating {
        moving: bool,
        batches: u32,
        shown: usize,
    },
    /// The listing ended and its full sort (moving) or merge (same folder) runs on a worker;
    /// the open completes when that result is applied.
    Settling {
        moving: bool,
    },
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

pub struct Content {
    pub(crate) entries: Vec<Arc<Entry>>,
    /// Bumped on every list or order change; compute jobs carry it and are dropped when it moved.
    pub(crate) rev: u64,
    pub(crate) view: FolderView,
    /// Batches collected during a same-folder reread (merge path, spec 03 §2.4).
    pub(crate) reread_buffer: Vec<Arc<Entry>>,
    /// Headers and slots of grouped Details; `None` while the list is drawn flat.
    pub(crate) slots_cache: Option<GroupedSlots>,
}

pub struct GroupedSlots {
    pub(crate) headers: Vec<GroupHeader>,
    pub(crate) slots: Vec<Slot>,
}

#[expect(dead_code, reason = "fields read by update::input, not written yet")]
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

#[expect(dead_code, reason = "fields read by update::input, not written yet")]
pub struct TypeAhead {
    pub(crate) prefix: Vec<u16>,
    pub(crate) last_ms: Option<u64>,
}

/// Mouse state machine of the item area (spec 05 마우스 동작): deferred click, re-click
/// rename timer, marquee, drag-out threshold. Pure; timestamps come from `Env`.
pub enum PointerState {
    Idle,
    Pressed {
        at: Point,
        slot: Option<usize>,
        had_focus: bool,
        was_sole: bool,
        deferred: bool,
        t_ms: u64,
    },
    Marquee {
        origin: Point,
        original: Vec<Name>,
        drawn: bool,
    },
    RenameArmed {
        name: Name,
    },
}

pub struct Watch {
    /// A watch of the current generation is running and its changes may be applied.
    pub(crate) active: bool,
    /// Changes that arrived while enumerating or while a group is being applied; applied
    /// after, in order (spec 03 §4.3-1).
    pub(crate) held: Vec<FolderChange>,
    pub(crate) applying: Option<Applying>,
    pub(crate) overflow_count: u32,
    pub(crate) last_overflow_ms: Option<u64>,
    pub(crate) throttled: bool,
    /// An overflow reread waits for its backoff timer; that reread covers changes until then.
    pub(crate) reread_due: bool,
}

/// The change group between its single-entry reads and its merge (spec 03 §4.3-5..9).
pub enum Applying {
    Stat(ChangeBatch),
    Reconcile {
        reread: Vec<Arc<Entry>>,
        removals: Vec<WStr>,
        renames: Vec<(WStr, WStr)>,
    },
}

pub struct Visuals {
    /// Thumbnail replies of older gens are dropped. A folder change bumps it; a same-folder
    /// reread does not (spec 03 §2.3).
    pub(crate) gen: u32,
    pub(crate) visible: Vec<Name>,
    pub(crate) thumbs: HashMap<ThumbKey, ThumbState>,
}

/// A file whose content changed is asked again, so size and time are part of the key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ThumbKey {
    pub name: Name,
    pub size: i64,
    pub modified: Option<i64>,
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

#[expect(
    dead_code,
    reason = "fields read by update::nav (known folders), not written yet"
)]
pub struct Chrome {
    pub(crate) title: Option<String>,
    pub(crate) title_editing: bool,
    pub(crate) pinned: bool,
    pub(crate) status: Status,
    /// Status-bar line. Operation failures overwrite it without touching `status`; the next
    /// summary rebuild overwrites them (spec 03 §18.1).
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

#[expect(dead_code, reason = "fields read by update::tools, not written yet")]
pub struct Tools {
    pub(crate) editor: Option<String>,
    pub(crate) terminal: Option<String>,
    pub(crate) detected_once: bool,
    pub(crate) detect_gen: u32,
}

#[expect(dead_code, reason = "fields read by update::tree, not written yet")]
pub struct Tree {
    pub(crate) visible: bool,
    pub(crate) width: f32,
    pub(crate) favorites: Vec<Favorite>,
    pub(crate) favorites_expanded: bool,
    pub(crate) roots: Vec<TreeNode>,
    pub(crate) selected: Option<NodeId>,
    pub(crate) show_hidden: bool,
}

#[expect(dead_code, reason = "fields read by update::tree, not written yet")]
pub struct Favorite {
    pub(crate) path: Location,
    pub(crate) label: String,
    pub(crate) editing: Option<String>,
}

#[expect(dead_code, reason = "fields read by update::tree, not written yet")]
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

#[expect(dead_code, reason = "fields read by update::settings, not written yet")]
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

#[expect(
    dead_code,
    reason = "fields read by update::lifecycle, not written yet"
)]
pub struct CrashNotice {
    pub(crate) recovered_at: VecDeque<UtcTicks>,
    pub(crate) message: Option<String>,
}

#[expect(
    dead_code,
    reason = "fields read by update::lifecycle, not written yet"
)]
pub struct WindowState {
    pub(crate) placement: Option<WindowPlacement>,
    pub(crate) shown: bool,
}
