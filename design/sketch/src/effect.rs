//! What the core asks the outside world to do. Two lanes:
//!   `Io`  — runs off the UI thread (tokio blocking pool or a dedicated STA pool);
//!   `Ui`  — runs on the UI thread in the bridge after the step (may be a modal loop).
//!
//! Invariant (executor side): every `IoRequest` produces exactly one terminal reply
//! (`Done`/`End`) unless the core itself sent `Cancel` for its key. Panics and
//! out-of-contract errors inside an executor become `Failed`, never silence — otherwise a
//! tab stays "읽는 중" and a busy command never re-enables.
use std::sync::Arc;
use std::time::Duration;

use crate::item::{Culture, Entry, FolderChange};
use crate::location::Location;
use crate::msg::TimerId;
use crate::persist::{FolderViewState, GlobalViewState};
use crate::settings::Settings;
use crate::sort::ItemOrder;
use crate::state::{NodeId, Pixels, TabId};
use crate::text::{Name, WStr};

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
}

impl Slot {
    /// Latest wins per (owner, slot) for these; others run in parallel.
    pub fn replaces(self) -> bool {
        matches!(self, Slot::ViewState | Slot::Enumerate | Slot::Watch | Slot::Tools | Slot::Compute)
    }
}

pub struct IoRequest {
    pub key: CancelKey,
    pub job: Job,
}

/// Inputs an executor needs to build display rows off the UI thread.
#[derive(Clone)]
pub struct RowPrep {
    pub show_hidden: bool,
    pub order: ItemOrder,
    pub culture: Arc<Culture>,
    pub tz_offset_source: (), // platform supplies the zone; sketch placeholder
}

pub enum Job {
    LoadFolderView(Location),
    SaveFolderView(Location, FolderViewState),
    /// Stream: `Batch`es of 1 then 256 (filtered, batch-sorted, rows built), then `End`.
    Enumerate { folder: Location, prep: RowPrep },
    /// Stream: change groups (64 or idle boundary), then `End` when the folder vanishes.
    Watch(Location),
    /// Re-read named entries after a change batch (spec 03 §4.3-5).
    Stat { folder: Location, names: Vec<WStr>, prep: RowPrep },
    /// Pure CPU work too big for the UI thread (full sort, reconcile of 100k).
    Compute(ComputeJob),
    FreeSpace(Location),
    KnownFolders,
    ItemIcon { at: Location, px: u32 },
    TypeIcon { ext: WStr, dir: bool, px: u32 },
    Thumbnail { at: Location, px: u32 },
    DetectTools { terminal: crate::settings::TerminalChoice },
    Launch { exe: String, args: String, cwd: Location },
    FileOp(FileOp),
    ClipboardSet { paths: Vec<Location>, cut: bool },
    ClipboardGet,
    Activate(Location),
    ShellMenu { folder: Location, names: Vec<WStr>, screen: (i32, i32), app_items: Vec<String> },
    Drives,
    NetworkPlaces,
    TreeChildren { folder: Location, show_hidden: bool },
    IsFolder(Vec<Vec<u16>>),
    LoadSettings,
    SaveSettings(Settings),
    LoadFavorites,
    SaveFavorites(Vec<(Location, String)>),
    LoadGlobal,
    SaveGlobal(GlobalViewState),
    SystemTheme,
    UpdateCheck,
    UpdateDownload(String),
    UpdateApply(String),
    UsageRecord,
    PerfRecord(String),
    ErrorRecord(String),
}

pub enum ComputeJob {
    Sort { rev: u64, entries: Vec<Arc<Entry>>, order: ItemOrder },
    Reconcile {
        rev: u64,
        entries: Vec<Arc<Entry>>,
        selection: Vec<Name>,
        reread: Vec<Arc<Entry>>,
        removals: Vec<WStr>,
        renames: Vec<(WStr, WStr)>,
        order: ItemOrder,
    },
}

pub enum FileOp {
    Copy { sources: Vec<Location>, dest: Location },
    Move { sources: Vec<Location>, dest: Location },
    Recycle(Vec<Location>),
    Rename { item: Location, new_name: Vec<u16> },
    NewFolder { parent: Location, name: Vec<u16> },
}

pub struct IoReply {
    pub key: CancelKey,
    pub body: Reply,
}

pub enum Reply {
    Batch(Vec<Arc<Entry>>),
    Changes(Vec<FolderChange>),
    Stat(Vec<(WStr, Option<Arc<Entry>>)>),
    Sorted { rev: u64, entries: Vec<Arc<Entry>> },
    Reconciled { rev: u64, result: crate::item::Reconciled },
    FolderView(Option<FolderViewState>),
    FreeSpace(Option<(u64, u64)>),
    Image(Option<Pixels>),
    Tools { editor: Option<String>, terminal: Option<String> },
    MenuChoice(Option<usize>),
    Created(Location),
    Paste { paths: Vec<Location>, cut: bool },
    Launched(LaunchOutcome),
    Global(GlobalViewState),
    Settings(StoreRead<Settings>),
    Favorites(StoreRead<Vec<(Location, String)>>),
    Bool(bool),
    Text(Option<String>),
    /// Terminal for streams; result for one-shots without payload.
    End(Result<(), Failure>),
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
    Location { kind: ErrorKind, at: Location, code: u32 },
    /// Out-of-contract error or executor panic; shown as "작업을 마치지 못했습니다 — …".
    Other(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    AccessDenied,
    NotFound,
    DeviceNotReady,
    Sharing,
    CredentialConflict,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchOutcome {
    Ok,
    Failed(ErrorKind),
}

/// Run on the UI thread by the bridge, after the state step, with no `App` borrow held.
pub enum UiAction {
    /// Native Win32 popup (TrackPopupMenuEx) at a screen point; choice comes back as a Msg.
    ShowMenu { menu: crate::view::MenuView, at: (i32, i32) },
    /// SHDoDragDrop modal loop; our own IDropTarget may fire inside it (messages queue).
    DragOut { paths: Vec<Location> },
    FocusList(TabId),
    FocusAddress { tab: TabId, select_all: bool },
    FocusRenameEditor(TabId),
    PresentWindow,
    HideWindow,
    ApplyPlacement,
    QuitEventLoop,
    /// Crash limit exceeded: write error.log synchronously, then end the process.
    Fatal { entry: String },
}
