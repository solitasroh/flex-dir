//! What the core asks the outside world to do. Two lanes:
//!   `Io`  — runs off the UI thread (worker pool or a dedicated STA pool);
//!   `Ui`  — runs on the UI thread in the bridge after the step (may be a modal loop).
//!
//! Invariant (executor side): every `IoRequest` produces exactly one terminal reply (`End`,
//! or the single reply of a one-shot) unless the core itself sent `Cancel` for its key.
//! Panics and out-of-contract errors inside an executor become `End(Err(Failure::Other))`,
//! never silence — otherwise a tab stays "읽는 중" and a busy command never re-enables.
//! The one exception to "cancelled means silent": a cancelled `Watch` still answers
//! `Released` once the watch has really ended, because the next open waits for it.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::error::ErrorKind;
use crate::git::{GitHead, GitStatus};
use crate::item::{diff, reconcile, Culture, Entry, FolderChange, Reconciled};
use crate::location::Location;
use crate::msg::TimerId;
use crate::persist::{FolderView, GlobalViewState};
use crate::search::{Counts, Query};
use crate::settings::{Settings, TerminalChoice};
use crate::sort::ItemOrder;
use crate::state::{NodeId, Pixels, TabId};
use crate::text::{Name, WStr};
use crate::view::MenuView;

pub enum Effect {
    Io(IoRequest),
    Cancel(CancelKey),
    Ui(UiAction),
    Timer { id: TimerId, after: Duration },
}

/// Identifies a request for cancellation and for staleness on reply.
/// Executor rule: a new request with the same `(owner, slot)` cancels the older one
/// when `slot.replaces()`; the core still compares `gen` on every reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CancelKey {
    pub owner: Owner,
    pub slot: Slot,
    pub gen: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    Tab(TabId),
    Node(NodeId),
    Workspace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    ViewState,
    Enumerate,
    Watch,
    Stat,
    Compute,
    FreeSpace,
    KnownFolders,
    Visuals,
    Tools,
    FileOp,
    ShellMenu,
    TreeChildren,
    Store,
    Update,
    Search,
    Git,
    /// The `.git` folder's watch (spec 08 §6.1).
    GitWatch,
}

impl Slot {
    /// Latest wins per (owner, slot) for these; others run in parallel.
    pub fn replaces(self) -> bool {
        matches!(
            self,
            Slot::ViewState
                | Slot::Enumerate
                | Slot::Watch
                | Slot::Tools
                | Slot::Compute
                | Slot::Search
                | Slot::Git
                | Slot::GitWatch
        )
    }
}

pub struct IoRequest {
    pub key: CancelKey,
    pub job: Job,
}

/// Inputs an executor needs to build display rows off the UI thread. The time zone is the
/// executor's own.
#[derive(Clone, Debug)]
pub struct RowPrep {
    pub show_hidden: bool,
    pub order: ItemOrder,
    pub culture: Arc<Culture>,
}

pub enum Job {
    /// `FolderView(None)` when the folder has no memory.
    LoadFolderView(Location),
    SaveFolderView(Location, FolderView),
    /// Stream: `Batch`es of 1 then 256 (filtered, batch-sorted, rows built), then `End`.
    Enumerate {
        folder: Location,
        prep: RowPrep,
    },
    /// Stream: `Found` batches (the first one row, then up to 256 or what 0.1 s brought,
    /// batch-sorted, rows built and keyed by their path below `start`), with counts and none
    /// at least every 0.25 s; then `End`, `Err` only when `start` itself cannot be read
    /// (spec 07 §4).
    Search {
        start: Location,
        query: Arc<Query>,
        show_hidden: bool,
        prep: RowPrep,
    },
    /// Stream: change groups (64 or idle boundary), then `End` when the folder vanishes or
    /// the watch dies. Cancelled: `Released`.
    Watch(Location),
    /// Re-read named entries after a change batch (spec 03 §4.3-5): `Stat` with `None` for a
    /// name that is not there, `End(Err)` when the folder cannot be read.
    Stat {
        folder: Location,
        names: Vec<WStr>,
        prep: RowPrep,
    },
    /// Pure CPU work too big for the UI thread (full sort, reconcile of 100k).
    Compute(ComputeJob),
    /// `FreeSpace(None)` when the volume does not answer; never `(0, 0)` for unknown.
    FreeSpace(Location),
    /// The folder's repository (spec 08): `GitHead(None)` when there is none, and that ends
    /// it; else `GitHead(Some)` then `GitChanges`: the repository's counts and this folder's row
    /// marks, `None` when the file status took more than the time limit.
    Git(Location),
    /// Watches a repository's `.git` folder: `GitTouched` for each group of changes to its
    /// head, index or refs, until cancelled. Says nothing when the watch cannot start.
    GitWatch(Location),
    /// `Places` of the folders this machine has, in the fixed order; `End(Err)` when the list
    /// could not be read.
    KnownFolders,
    /// `Image`.
    ItemIcon {
        at: Location,
        px: u32,
    },
    /// `Image`; `None` when the shell has none.
    TypeIcon {
        ext: WStr,
        dir: bool,
        px: u32,
    },
    /// `Thumbnail` naming `at`.
    Thumbnail {
        at: Location,
        px: u32,
    },
    /// `Tools`: VS Code and the chosen terminal, each found or not. A custom terminal is not
    /// searched for: its executable is taken as typed.
    DetectTools {
        terminal: TerminalChoice,
    },
    /// `Launched`; the program's exit is not waited for.
    Launch {
        exe: String,
        args: String,
        cwd: Location,
    },
    /// `Created(location)` for a new folder, with the name it really got; `End(Ok)` for the
    /// rest; `End(Err)` when it could not run. Cancelled by the user in the shell's own dialog
    /// is `End(Ok)`: the watch shows what happened.
    FileOp(FileOp),
    /// `End(Ok)` or `End(Err)`.
    ClipboardSet {
        paths: Vec<Location>,
        cut: bool,
    },
    /// `Paste { paths, cut }`, with no paths for a clipboard without files; `End(Err)` when
    /// the clipboard could not be opened.
    ClipboardGet,
    /// `End(Ok)` once the program started, `End(Err)` when it did not.
    Activate(Location),
    /// `MenuChoice(Some(i))` when the app's own row `i` was picked, `MenuChoice(None)` for a
    /// shell row or a dismissed menu; `End(Err)` when the menu could not be built.
    ShellMenu {
        folder: Location,
        names: Vec<WStr>,
        screen: (i32, i32),
        app_items: Vec<String>,
    },
    /// `Drives`.
    Drives,
    /// `Places`.
    NetworkPlaces,
    /// `Places` of the WSL distributions, each as its `\\wsl.localhost\<name>` share.
    WslDistros,
    /// `Places` of the folders in `folder` the hidden policy lets through; `End(Err)` when
    /// it cannot be read.
    TreeChildren {
        folder: Location,
        show_hidden: bool,
    },
    /// `Bools`: whether each display path is an existing folder; a file, a missing path and
    /// a failed lookup are all `false`.
    IsFolder(Vec<Vec<u16>>),
    /// `Bools`: whether anything is at each path; a failed lookup is `false`.
    Exist(Vec<Location>),
    /// `Settings`.
    LoadSettings,
    SaveSettings(Settings),
    /// `Favorites`.
    LoadFavorites,
    SaveFavorites(Vec<(Location, String)>),
    /// `Global`; `End(Err)` when the file could not be read.
    LoadGlobal,
    /// `End(Ok)` only when the file was written.
    SaveGlobal(GlobalViewState),
    /// `Bool`: whether the OS draws dark; `End(Err)` when it would not say.
    SystemTheme,
    /// `Text(Some(version))` when the feed has a newer one, `Text(None)` when it has not
    /// (an uninstalled run included), `End(Err)` when the feed could not be asked.
    UpdateCheck,
    /// `End`.
    UpdateDownload(String),
    /// Does not come back: the process is replaced.
    UpdateApply(String),
    /// One line for today in `usage.log`, unless the day already has one.
    UsageRecord,
    /// A line for `perf.log`, appended as given.
    PerfRecord(String),
    /// An entry for `error.log`, appended as given.
    ErrorRecord(String),
}

/// A row a compute job brought in has no group label yet; the reducer gives it one.
pub const NO_LABEL: u32 = u32::MAX;

/// Each carries the list revision it was cut from; the reducer drops a result whose
/// revision moved and asks again from a fresh snapshot.
///
/// `labels` are the rows' group labels as the tab numbers them, one per row of the list the
/// job starts from, or empty when the list is not grouped. The result carries them in its
/// own order, so a list of 100k rows is never labelled again on the UI thread.
#[derive(Clone)]
pub enum ComputeJob {
    Sort {
        rev: u64,
        entries: Vec<Arc<Entry>>,
        order: ItemOrder,
        labels: Vec<u32>,
    },
    /// Same-folder reread (spec 03 §2.4 merge path): `reread` is the whole new listing.
    Merge {
        rev: u64,
        current: Vec<Arc<Entry>>,
        reread: Vec<Arc<Entry>>,
        order: ItemOrder,
        labels: Vec<u32>,
    },
    Reconcile {
        rev: u64,
        entries: Vec<Arc<Entry>>,
        selection: Vec<Name>,
        reread: Vec<Arc<Entry>>,
        removals: Vec<WStr>,
        renames: Vec<(WStr, WStr)>,
        order: ItemOrder,
        labels: Vec<u32>,
    },
}

/// Labels follow their rows by identity: a row kept through the job keeps its label.
fn carry(old: &[*const Entry], labels: &[u32], new: &[Arc<Entry>]) -> Vec<u32> {
    if labels.len() != old.len() {
        return Vec::new();
    }
    let by_row: HashMap<*const Entry, u32> =
        old.iter().copied().zip(labels.iter().copied()).collect();
    new.iter()
        .map(|e| by_row.get(&Arc::as_ptr(e)).copied().unwrap_or(NO_LABEL))
        .collect()
}

fn rows(entries: &[Arc<Entry>]) -> Vec<*const Entry> {
    entries.iter().map(Arc::as_ptr).collect()
}

impl ComputeJob {
    /// The whole job, pure. The executor calls it on a worker; tests call it inline.
    pub fn run(self) -> Reply {
        match self {
            ComputeJob::Sort {
                rev,
                mut entries,
                order,
                labels,
            } => {
                let before = rows(&entries);
                order.sort(&mut entries);
                let labels = carry(&before, &labels, &entries);
                Reply::Sorted {
                    rev,
                    entries,
                    labels,
                }
            }
            ComputeJob::Merge {
                rev,
                current,
                reread,
                order,
                labels,
            } => {
                let result = merge(&current, reread, &order);
                let labels = carry(&rows(&current), &labels, &result.entries);
                Reply::Reconciled {
                    rev,
                    result,
                    labels,
                }
            }
            ComputeJob::Reconcile {
                rev,
                entries,
                selection,
                reread,
                removals,
                renames,
                order,
                labels,
            } => {
                let result = reconcile(&entries, &selection, reread, &removals, &renames, &order);
                let labels = carry(&rows(&entries), &labels, &result.entries);
                Reply::Reconciled {
                    rev,
                    result,
                    labels,
                }
            }
        }
    }
}

/// A row whose content did not change keeps its old `Arc`: that is how "already asked for a
/// thumbnail" survives a refresh and how an unchanged folder yields an empty edit script.
/// Of two names differing only in case the later one wins the reuse.
fn merge(current: &[Arc<Entry>], reread: Vec<Arc<Entry>>, order: &ItemOrder) -> Reconciled {
    let prior: HashMap<&Name, &Arc<Entry>> = current.iter().map(|e| (&e.name, e)).collect();
    let mut entries: Vec<Arc<Entry>> = reread
        .into_iter()
        .map(|e| match prior.get(&e.name) {
            Some(&old) if old.same_content(&e) => old.clone(),
            _ => e,
        })
        .collect();
    order.sort(&mut entries);
    let ops = diff(current, &entries);
    Reconciled {
        entries,
        selection: Vec::new(),
        ops,
    }
}

pub enum FileOp {
    Copy {
        sources: Vec<Location>,
        dest: Location,
    },
    Move {
        sources: Vec<Location>,
        dest: Location,
    },
    Recycle(Vec<Location>),
    /// Past the Recycle Bin, for good. The shell asks before it deletes.
    Delete(Vec<Location>),
    Rename {
        item: Location,
        new_name: Vec<u16>,
    },
    NewFolder {
        parent: Location,
        name: Vec<u16>,
    },
}

pub struct IoReply {
    pub key: CancelKey,
    pub body: Reply,
}

pub enum Reply {
    Batch(Vec<Arc<Entry>>),
    Found {
        rows: Vec<Arc<Entry>>,
        counts: Counts,
    },
    Changes(Vec<FolderChange>),
    Stat(Vec<(WStr, Option<Arc<Entry>>)>),
    Sorted {
        rev: u64,
        entries: Vec<Arc<Entry>>,
        /// See `ComputeJob`: one per entry, or empty.
        labels: Vec<u32>,
    },
    Reconciled {
        rev: u64,
        result: Reconciled,
        labels: Vec<u32>,
    },
    FolderView(Option<FolderView>),
    FreeSpace(Option<(u64, u64)>),
    GitHead(Option<GitHead>),
    GitChanges(Option<GitStatus>),
    GitTouched,
    Image(Option<Pixels>),
    /// A thumbnail names its item: the requests of one generation share a key. No image
    /// when the item has none or the read failed.
    Thumbnail {
        at: Location,
        image: Option<Pixels>,
    },
    Tools {
        editor: Option<String>,
        terminal: Option<String>,
    },
    MenuChoice(Option<usize>),
    Created(Location),
    Paste {
        paths: Vec<Location>,
        cut: bool,
    },
    Launched(LaunchOutcome),
    Global(GlobalViewState),
    Settings(StoreRead<Settings>),
    Favorites(StoreRead<Vec<(Location, String)>>),
    Bool(bool),
    /// One per path asked, in order.
    Bools(Vec<bool>),
    Text(Option<String>),
    Drives(Vec<Drive>),
    /// Labelled folders: network places, known folders, a tree node's child folders.
    Places(Vec<(String, Location)>),
    /// A cancelled watch has really ended (spec 03 §4.6, §27).
    Released,
    /// Terminal for streams; result for one-shots without payload.
    End(Result<(), Failure>),
}

/// A drive root as the tree shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Drive {
    pub root: Location,
    pub label: String,
    /// The server a mapped drive points at.
    pub server: Option<Location>,
}

pub enum StoreRead<T> {
    Ok(T),
    /// File was moved to `.bak` (settings, favorites) or ignored (view state).
    Corrupt,
    /// IO error: use defaults this time, do not touch the file.
    Unreadable,
}

#[derive(Clone, Debug)]
pub enum Failure {
    /// Classified location failure (spec 01 §9).
    Location {
        kind: ErrorKind,
        at: Location,
        code: u32,
    },
    /// Out-of-contract error or executor panic; shown as "작업을 마치지 못했습니다 — …".
    Other(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchOutcome {
    Ok,
    Failed(ErrorKind),
}

/// Run on the UI thread by the bridge, after the state step, with no `App` borrow held.
pub enum UiAction {
    /// Native Win32 popup (TrackPopupMenuEx) at a screen point; choice comes back as a Msg.
    ShowMenu {
        menu: MenuView,
        at: (i32, i32),
    },
    /// SHDoDragDrop modal loop; our own IDropTarget may fire inside it (messages queue).
    DragOut {
        paths: Vec<Location>,
    },
    FocusList(TabId),
    /// Focus to the tab's search box with its text selected (spec 07 §2.3).
    FocusSearch(TabId),
    FocusAddress {
        tab: TabId,
        select_all: bool,
    },
    FocusRenameEditor(TabId),
    PresentWindow,
    HideWindow,
    ApplyPlacement,
    QuitEventLoop,
    /// Crash limit exceeded: write error.log synchronously, then end the process.
    Fatal {
        entry: String,
    },
}
