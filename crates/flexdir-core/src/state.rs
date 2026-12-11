//! The application state. One tree, one owner (the UI thread), one writer (`update::step`).
//! Fields are `pub(crate)`: the bridge reads through `view::project`, never pokes state.
//!
//! The C# `PaneViewModel` (3,400 lines) is split here by concern into sub-structs; reducer
//! functions take the sub-structs they need, not the whole `Tab`.
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use crate::command::Command;
use crate::effect::{CancelKey, Drive};
use crate::git::{GitChipView, GitMarks, GitShown};
use crate::history::{History, Visit};
use crate::item::{ChangeBatch, Entry, FolderChange, UtcTicks};
use crate::layout::TREE_DEFAULT_WIDTH;
use crate::location::{ChildNameError, Location};
use crate::msg::Target;
use crate::persist::{FolderView, GlobalViewState, WindowPlacement, DEFAULT_COLUMNS};
use crate::search::Counts;
use crate::selection::Selection;
use crate::settings::{terminal_choice, Settings, TerminalChoice};
use crate::sort::SortKey;
use crate::text::{Name, WStr};
use crate::viewmode::{GroupHeader, Point, Rect, Slot, ViewMode, Viewport};

/// Never reused within a process. Tickets carry these; a reply for a closed tab finds nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaneId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub u64);

/// The tab every process starts with.
pub const FIRST_TAB: TabId = TabId(2);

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
    pub(crate) last_saved: Option<GlobalViewState>,
    pub(crate) next_id: u64,
    pub(crate) window: WindowState,
    pub(crate) pointer: Pointer,
    /// File operations, clipboard and shell-menu requests still waiting for their last reply.
    pub(crate) inflight: HashMap<CancelKey, Pending>,
    /// Key generation for the next such request; their replies are told apart by it.
    pub(crate) next_op: u32,
    /// Which side panel the activity bar shows; `tree.visible` says whether it is open.
    pub(crate) side: SidePanel,
    pub(crate) startup: Startup,
    /// The search box's regex toggle: one for the window, never saved (spec 07 §3.2).
    pub(crate) search_regex: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SidePanel {
    Tree,
    Favorites,
}

/// Where the process is between its first activation and a laid-out workspace (spec 04 §3).
pub enum Startup {
    /// Nothing was read yet; the first activation starts the restore.
    Cold,
    /// The saved state, the settings and the OS theme are being read. The layout waits for
    /// all three, and the activations that came meanwhile wait for the layout, in order.
    Restoring {
        global: Option<GlobalViewState>,
        settings: bool,
        theme: bool,
        activations: Vec<Vec<String>>,
    },
    Running,
}

/// What a waiting file request owes when its last reply arrives.
pub struct Pending {
    /// The non-reentrant command it keeps disabled.
    pub(crate) busy: Option<(Scope, Command)>,
    pub(crate) then: FollowUp,
}

pub enum FollowUp {
    None,
    /// A clipboard read for paste: the folder that was current when paste was pressed.
    PasteInto(Location),
    /// A shell menu: what its own `즐겨찾기에 추가` row pins (spec 03 §16), and the item its
    /// `들어 있는 폴더 열기` row shows when it has that row first (spec 07 §6.3).
    Menu {
        pins: Vec<Location>,
        reveal: Option<Location>,
    },
    /// Only the command it keeps disabled is owed; a failure is not shown.
    Silent,
    /// A save of the global state: what was written, remembered once the write succeeded.
    Saved(GlobalViewState),
    /// Which of these are folders was asked; those become favorites.
    Favorites(Vec<Location>),
    /// A type icon for the shared cache, by its key.
    Icon((WStr, bool, u32)),
    /// A tool started from a tab's toolbar; its name is for the failure line.
    Launched {
        tab: TabId,
        tool: String,
    },
    /// The settings panel's terminal test: the search for the program, then its start.
    TerminalFound {
        label: String,
        args: String,
    },
    TerminalTried {
        label: String,
    },
    /// An update check, then the download of what it found. Only one asked for in the
    /// settings panel says how it went.
    UpdateChecked {
        manual: bool,
    },
    UpdateDownloaded {
        version: String,
        manual: bool,
    },
    /// A file operation from a results tab: the rows to look for once it ends (spec 07 §5.8).
    Recheck(Vec<Recheck>),
    /// That look: one answer per path `Recheck::paths` gave, in order.
    Rechecked(Vec<Recheck>),
}

/// A results row a file operation touched, and the name a rename gave it.
#[derive(Clone, Debug)]
pub struct Recheck {
    pub(crate) row: Name,
    pub(crate) renamed: Option<Vec<u16>>,
}

impl App {
    /// The tab a command or menu row acts on: the active pane's active tab, a pane's active tab,
    /// or that tab. A node names none.
    pub(crate) fn tab(&self, target: Target) -> Option<&Tab> {
        let pane = match target {
            Target::Active => Some(self.ws.active_pane()),
            Target::Pane(id) => self.ws.panes.iter().find(|p| p.id == id),
            Target::Tab(id) => {
                return self
                    .ws
                    .panes
                    .iter()
                    .flat_map(|p| &p.tabs)
                    .find(|t| t.id == id);
            }
            Target::Node(_) => None,
        };
        pane.map(Pane::active_tab)
    }

    pub(crate) fn tab_mut(&mut self, target: Target) -> Option<&mut Tab> {
        let id = self.tab(target)?.id;
        self.ws
            .panes
            .iter_mut()
            .flat_map(|p| &mut p.tabs)
            .find(|t| t.id == id)
    }

    pub(crate) fn pane_of(&self, target: Target) -> Option<PaneId> {
        match target {
            Target::Active => Some(self.ws.active),
            Target::Pane(id) => Some(id),
            Target::Tab(id) => self
                .ws
                .panes
                .iter()
                .find(|p| p.tabs.iter().any(|t| t.id == id))
                .map(|p| p.id),
            Target::Node(_) => None,
        }
    }

    /// One pane holding one tab that has opened nothing yet.
    pub fn new(settings: Settings) -> App {
        let (pane, tab) = (PaneId(1), FIRST_TAB);
        App {
            ws: Workspace {
                panes: vec![Pane {
                    id: pane,
                    tabs: vec![Tab::new(tab)],
                    active: tab,
                    columns: DEFAULT_COLUMNS,
                    location_width: LOCATION_WIDTH,
                    show_hidden: settings.show_hidden,
                    terminal: terminal_choice(&settings),
                    strip_offset: 0.0,
                    strip_revealed: None,
                    strip_width: f32::INFINITY,
                    toolbar_width: f32::INFINITY,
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
                favorites_expanded: false,
                group: NodeId(3),
                groups: [
                    (GroupKind::ThisPc, 4, true),
                    (GroupKind::Network, 5, false),
                    (GroupKind::Linux, 6, false),
                ]
                .map(|(kind, id, expanded)| Group {
                    kind,
                    id: NodeId(id),
                    expanded,
                    nodes: Vec::new(),
                }),
                loading: None,
                selected: None,
                show_hidden: settings.show_hidden,
            },
            settings: SettingsState {
                value: settings,
                os_dark: false,
                open: false,
                start_folder_text: String::new(),
                start_folder_error: None,
                terminal_exe_text: String::new(),
                terminal_args_text: String::new(),
                update_status: String::new(),
                terminal_test: None,
                version: String::new(),
                state_folder_text: String::new(),
            },
            update: UpdateNotice::None,
            crash: CrashNotice {
                recovered_at: VecDeque::new(),
                message: None,
            },
            icons: HashMap::new(),
            busy: HashSet::new(),
            last_saved: None,
            next_id: 7,
            window: WindowState {
                placement: None,
                minimized: false,
                scale: 1.0,
            },
            pointer: Pointer {
                press: Press::Idle,
                last_down: None,
                deferred: None,
                rename: None,
                seq: 0,
            },
            inflight: HashMap::new(),
            next_op: 1,
            side: SidePanel::Tree,
            startup: Startup::Cold,
            search_regex: false,
        }
    }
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
    /// Spec 04 §2.3: the most recently used visible pane that is not the active one; none in
    /// a single split, never the active pane itself.
    pub(crate) fn other_pane(&self) -> Option<&Pane> {
        let visible = self.visible_panes();
        self.mru
            .iter()
            .rev()
            .filter(|&&id| id != self.active)
            .find_map(|&id| visible.iter().find(|p| p.id == id))
    }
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
    /// Details column widths: name, size, type, modified.
    pub(crate) columns: [f64; 4],
    /// The results tab's location column; not saved (spec 07 §5.3).
    pub(crate) location_width: f64,
    pub(crate) show_hidden: bool,
    pub(crate) terminal: TerminalChoice,
    /// Horizontal offset of the tab strip; reveal only when the active tab changed.
    pub(crate) strip_offset: f32,
    pub(crate) strip_revealed: Option<TabId>,
    /// Width the strip has for its tabs; infinite until the screen reports one.
    pub(crate) strip_width: f32,
    /// Width the toolbar row has for its items; infinite until the screen reports one.
    pub(crate) toolbar_width: f32,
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
    pub(crate) search: SearchBox,
    /// Set while the tab shows search results (spec 07 §5).
    pub(crate) results: Option<Results>,
    /// The results screen the tab left for a folder, shown again by going back (spec 07 §6.2).
    pub(crate) kept: Option<Kept>,
}

impl Tab {
    /// The folder this tab is about: its own, or the start folder of its results.
    pub(crate) fn here(&self) -> Option<&Location> {
        self.nav
            .folder
            .as_ref()
            .or(self.results.as_ref().map(|r| &r.start))
    }
}

/// A results screen put aside: its search and its list as they were.
pub struct Kept {
    pub(crate) results: Results,
    pub(crate) entries: Vec<Arc<Entry>>,
    pub(crate) view: FolderView,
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
                opened_by: None,
                select_after: None,
                first_item_since: None,
                address_edit: String::new(),
                address_editing: false,
                free_space: String::new(),
                git: None,
                git_chip: None,
                git_marks: None,
                git_work: GitWork::default(),
            },
            content: Content {
                of: None,
                entries: Vec::new(),
                rev: 0,
                view: FolderView::default(),
                reread_buffer: Vec::new(),
                slots_cache: None,
                groups: Groups::default(),
                by_location: None,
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
                px: 0,
                visible: Vec::new(),
                drawn_from: None,
                thumbs: HashMap::new(),
                held: None,
            },
            search: SearchBox::default(),
            results: None,
            kept: None,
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

/// Spec 07 §5.3.
pub(crate) const LOCATION_WIDTH: f64 = 240.0;

/// The search box of a tab (spec 07 §2).
#[derive(Default)]
pub struct SearchBox {
    pub(crate) text: String,
    /// The box is a text box only while edited, as the address box is: a box that is always
    /// there would take the keyboard whenever focus falls back to the first element.
    pub(crate) editing: bool,
    /// `정규식 오류: …` until the text is edited (spec 07 §3.3).
    pub(crate) error: Option<String>,
}

/// A results screen: what was searched for, from where, and how far it got (spec 07 §5.1).
#[derive(Clone, Debug)]
pub struct Results {
    pub(crate) start: Location,
    pub(crate) text: String,
    pub(crate) regex: bool,
    /// Generation of the search request; a reply from an older one is dropped.
    pub(crate) gen: u32,
    pub(crate) phase: SearchPhase,
    pub(crate) counts: Counts,
    /// The hidden-items policy the walk ran under.
    pub(crate) show_hidden: bool,
    /// The rows were filtered out of an earlier search's rows, not read (spec 07 §5.5).
    pub(crate) narrowed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchPhase {
    Searching,
    Done,
    Stopped,
    Failed,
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
    pub(crate) history: History<Visit>,
    pub(crate) gen: Gen,
    pub(crate) phase: OpenPhase,
    /// Reason line of the vanished folder this open climbed up from (spec 03 §2.6). It
    /// replaces the count summary once the parent is listed, and stops a second climb.
    pub(crate) climbed_from: Option<String>,
    /// The watch a leaving tab let go of; this tab opens when its `Reply::Released` arrives
    /// (spec 03 §4.6).
    pub(crate) awaiting_release: Option<CancelKey>,
    /// What started the open still running; it is not taken again until that open ends or
    /// a later one replaces it (spec 03 §2.8).
    pub(crate) opened_by: Option<Opener>,
    /// The item to select once the folder is listed (spec 07 §6.3).
    pub(crate) select_after: Option<Name>,
    /// When the folder changed, for the first-item timing; cleared by the first list change
    /// after it (spec 06 §12.4).
    pub(crate) first_item_since: Option<u64>,
    pub(crate) address_edit: String,
    pub(crate) address_editing: bool,
    /// Frozen when the answer arrives; empty while unknown, never `0 B` (spec 03 §18.2).
    pub(crate) free_space: String,
    /// The folder's repository, `None` outside one (spec 08), and its chip, made when either
    /// answer arrives.
    pub(crate) git: Option<GitShown>,
    pub(crate) git_chip: Option<GitChipView>,
    /// The marks of the rows of the folder last read; none outside a repository and after
    /// the read gave up (spec 08 §5.1, §6.3).
    pub(crate) git_marks: Option<GitMarks>,
    pub(crate) git_work: GitWork,
}

/// The tab's git reads and its `.git` watch in this generation (spec 08 §6).
#[derive(Default)]
pub struct GitWork {
    /// The folder the last read was asked for; a re-read asks for it again.
    pub(crate) asked: Option<Location>,
    /// A read is running.
    pub(crate) busy: bool,
    /// Something changed while it ran: one more read when it ends.
    pub(crate) due: bool,
    /// The `.git` folder being watched.
    pub(crate) watching: Option<Location>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opener {
    Command(Command),
    /// Enter in the address box or a breadcrumb click.
    Address,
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
    /// Where `entries` were read from. While another folder is being opened it is not the
    /// tab's folder: the previous rows stay on screen until the first batch arrives.
    /// Private, so a row's path can only be made through this list (spec 03 §2.3-4).
    of: Option<Listing>,
    pub(crate) entries: Vec<Arc<Entry>>,
    /// Bumped on every list or order change; compute jobs carry it and are dropped when it moved.
    pub(crate) rev: u64,
    pub(crate) view: FolderView,
    /// Batches collected during a same-folder reread (merge path, spec 03 §2.4).
    pub(crate) reread_buffer: Vec<Arc<Entry>>,
    /// Headers and slots of grouped Details; `None` while the list is drawn flat.
    pub(crate) slots_cache: Option<GroupedSlots>,
    pub(crate) groups: Groups,
    /// Search results sorted by location first, descending when true; not saved.
    pub(crate) by_location: Option<bool>,
}

/// What a list's row keys are relative to.
#[derive(Clone, Debug, PartialEq)]
enum Listing {
    /// A folder listing: a key is a name in this folder.
    Folder(Location),
    /// Search results: a key is a path below this start folder (spec 07 §5.1).
    Below(Location),
}

impl Content {
    /// What row keys are relative to: the folder of a listing, the start folder of results.
    /// A shell menu is made there, naming its rows by their keys (spec 07 §5.7).
    pub(crate) fn base(&self) -> Option<&Location> {
        match self.of.as_ref()? {
            Listing::Folder(f) | Listing::Below(f) => Some(f),
        }
    }

    /// Whether the rows on screen are search results, keyed below a start folder.
    pub(crate) fn start_based(&self) -> bool {
        matches!(self.of, Some(Listing::Below(_)))
    }

    /// The one folder the rows on screen belong to; none before the first list, and none for
    /// search results, whose rows each live in a folder of their own.
    pub(crate) fn folder(&self) -> Option<&Location> {
        match self.of.as_ref()? {
            Listing::Folder(f) => Some(f),
            Listing::Below(_) => None,
        }
    }

    /// Where the row called `name` is. The one way from a row to a path.
    pub(crate) fn path(&self, name: &Name) -> Option<Location> {
        match self.of.as_ref()? {
            Listing::Folder(f) => f.child_of_listing(name),
            Listing::Below(start) => start.descendant(name.raw().units()),
        }
    }

    /// Where the row `row` would be under a name the user typed: in that row's own folder.
    /// `None` without a list.
    pub(crate) fn sibling(
        &self,
        row: &Name,
        typed: &[u16],
    ) -> Option<Result<Location, ChildNameError>> {
        let folder = match self.of.as_ref()? {
            Listing::Folder(f) => f.clone(),
            Listing::Below(start) => {
                let key = row.raw().units();
                match key.iter().rposition(|&u| u == u16::from(b'\\')) {
                    Some(at) => start.descendant(&key[..at])?,
                    None => start.clone(),
                }
            }
        };
        Some(folder.child(typed))
    }

    /// The list becomes `folder`'s.
    pub(crate) fn replace(&mut self, folder: &Location, entries: Vec<Arc<Entry>>) {
        self.of = Some(Listing::Folder(folder.clone()));
        self.entries = entries;
    }

    /// The list becomes search results below `start`.
    pub(crate) fn replace_below(&mut self, start: &Location, entries: Vec<Arc<Entry>>) {
        self.of = Some(Listing::Below(start.clone()));
        self.entries = entries;
    }
}

/// The group label of every entry, kept beside the list so a list change labels only the
/// rows it brought. Empty while the folder has no group key.
#[derive(Default)]
pub struct Groups {
    /// One per entry: an index into `names`.
    pub(crate) ids: Vec<u32>,
    pub(crate) names: Vec<WStr>,
    pub(crate) index: HashMap<WStr, u32>,
    /// What `ids` were computed for: the key, and for the modified-date key the local day
    /// (`오늘` moves at midnight).
    pub(crate) key: Option<SortKey>,
    pub(crate) day: i64,
}

pub struct GroupedSlots {
    pub(crate) headers: Vec<GroupHeader>,
    pub(crate) slots: Vec<Slot>,
}

pub struct Interaction {
    pub(crate) selection: Selection,
    pub(crate) focus: Option<Name>,
    pub(crate) renaming: Option<Name>,
    pub(crate) typeahead: TypeAhead,
    pub(crate) viewport: Viewport,
    /// Name waiting to be scrolled into view once it appears (spec 05 포커스 따라 스크롤).
    pub(crate) reveal_pending: Option<Name>,
}

pub struct TypeAhead {
    pub(crate) prefix: Vec<u16>,
    pub(crate) last_ms: Option<u64>,
}

/// The one mouse (spec 05 마우스 동작). One left-button press runs at a time; the deferred
/// click and the re-click rename wait outlive it and are app-wide, as is the click count.
/// Points are item-area viewport coordinates. Pure; timestamps come from `Env`.
pub struct Pointer {
    pub(crate) press: Press,
    pub(crate) last_down: Option<LastDown>,
    /// A plain click on a selected item: the selection collapses to it on release, unless
    /// the press becomes a drag (spec 05 목록 — 왼쪽 버튼 누름 7).
    pub(crate) deferred: Option<Deferred>,
    /// The re-click rename waiting for its timer, by sequence number: a timer whose number
    /// is no longer here was superseded.
    pub(crate) rename: Option<(TabId, u32)>,
    pub(crate) seq: u32,
}

pub enum Press {
    Idle,
    /// On an item: a file drag starts past the drag threshold.
    Item {
        tab: TabId,
        at: Point,
    },
    /// On empty space: a marquee draws past the drag threshold. `original` is the selection
    /// taken before the empty-space click cleared it; `drawn` the marquee once it shows.
    Marquee {
        tab: TabId,
        origin: Point,
        original: Vec<Name>,
        drawn: Option<Rect>,
    },
    /// On a group header; the release on the same header toggles the group.
    Header {
        tab: TabId,
        slot: usize,
    },
    /// The OS drag loop runs; moves start nothing more until the button is up.
    DraggingOut,
}

pub struct Deferred {
    pub(crate) tab: TabId,
    pub(crate) name: Name,
    pub(crate) was_sole: bool,
    pub(crate) had_focus: bool,
}

pub struct LastDown {
    pub(crate) tab: TabId,
    pub(crate) at: Point,
    pub(crate) t_ms: u64,
    pub(crate) count: u32,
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
    /// Request size of the current generation; the view mode decides it.
    pub(crate) px: u32,
    /// The rows drawn when the current generation started.
    pub(crate) visible: Vec<ThumbKey>,
    /// What those rows were worked out from: list revision, viewport, view mode and slot
    /// count. While it stands the rows are the same and are not worked out again.
    pub(crate) drawn_from: Option<(u64, Viewport, ViewMode, Option<usize>, u32)>,
    pub(crate) thumbs: HashMap<ThumbKey, ThumbState>,
    /// Thumbnails of the current generation not asked for yet: the type icons of the drawn
    /// rows are filled first (spec 03 §17.2-4).
    pub(crate) held: Option<HeldThumbs>,
}

pub struct HeldThumbs {
    /// The icons the drawn rows show; each is in, as a picture or as none, before `at` is
    /// asked for.
    pub(crate) icons: Vec<(WStr, bool, u32)>,
    pub(crate) at: Vec<Location>,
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
    /// The rows of the menu, and the icons read so far: they are asked for one after
    /// another and reach the rows together, once the last one is in (spec 03 §21).
    Ready(Vec<(String, Location, Option<Pixels>)>, Vec<Option<Pixels>>),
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
    /// In the user's order; the favorites group shows them and the file stores them.
    pub(crate) favorites: Vec<Favorite>,
    pub(crate) favorites_expanded: bool,
    /// The favorites group row: not a folder, but it expands and can be selected.
    pub(crate) group: NodeId,
    /// `내 PC`, `네트워크` and `Linux`, in that order, below the favorites group.
    pub(crate) groups: [Group; 3],
    /// The lists the groups are built from, while any is still being read.
    pub(crate) loading: Option<RootsLoad>,
    pub(crate) selected: Option<NodeId>,
    pub(crate) show_hidden: bool,
}

#[derive(Default)]
pub struct RootsLoad {
    pub(crate) drives: Option<Vec<Drive>>,
    pub(crate) places: Option<Vec<(String, Location)>>,
    pub(crate) distros: Option<Vec<(String, Location)>>,
}

/// What a group of the tree's top level holds (spec 04 §8.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKind {
    /// Network places, then drives.
    ThisPc,
    /// The servers mapped drives point at.
    Network,
    /// The WSL distributions.
    Linux,
}

/// A bold row that holds roots. It is no folder: pressed it goes nowhere and has no menu.
pub struct Group {
    pub(crate) kind: GroupKind,
    pub(crate) id: NodeId,
    pub(crate) expanded: bool,
    pub(crate) nodes: Vec<TreeNode>,
}

/// A favorite is a tree node (it expands like any folder) whose label the user owns.
pub struct Favorite {
    pub(crate) node: TreeNode,
    pub(crate) editing: bool,
}

pub struct TreeNode {
    pub(crate) id: NodeId,
    pub(crate) label: String,
    pub(crate) location: Location,
    pub(crate) network: bool,
    pub(crate) expanded: bool,
    pub(crate) children: Children,
    /// Generation of the child read in flight, 0 for none; an older answer is dropped.
    pub(crate) reading: u32,
    /// A reread after the hidden policy changed opens the node once its children are in.
    pub(crate) expand_when_read: bool,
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
    /// The text boxes keep what was typed; `value` holds what it parsed to.
    pub(crate) start_folder_text: String,
    pub(crate) start_folder_error: Option<String>,
    pub(crate) terminal_exe_text: String,
    pub(crate) terminal_args_text: String,
    pub(crate) update_status: String,
    pub(crate) terminal_test: Option<String>,
    /// What the panel's first section shows, taken from the machine when the panel opens.
    pub(crate) version: String,
    pub(crate) state_folder_text: String,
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
    /// Where the window is when it is neither minimized nor maximized, and whether it is
    /// maximized.
    pub(crate) placement: Option<WindowPlacement>,
    pub(crate) minimized: bool,
    /// Physical pixels per logical pixel on the window's monitor.
    pub(crate) scale: f32,
}
