//! Listing entries and the pure transforms over them. Spec 01 §3-§4, §7-§12.
use std::sync::Arc;

use crate::location::Location;
use crate::sort::{ItemOrder, SortKey, SortSpec};
use crate::text::{Name, WStr};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags(u8);
impl Flags {
    pub const DIRECTORY: Flags = Flags(1 << 0);
    pub const HIDDEN: Flags = Flags(1 << 1);
    pub const SYSTEM: Flags = Flags(1 << 2);
    pub const REPARSE: Flags = Flags(1 << 3);
    pub const OFFLINE: Flags = Flags(1 << 4);
    pub const CLOUD: Flags = Flags(1 << 5);
    pub fn contains(self, f: Flags) -> bool {
        self.0 & f.0 == f.0
    }
    /// Win32 attributes -> flags; both recall bits fold into CLOUD (spec 01 §3.3).
    pub fn from_win32(attrs: u32) -> Flags {
        todo!()
    }
}

/// UTC instant as .NET ticks. `None` = unknown (shares, failed reads); drawn as empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UtcTicks(pub i64);

/// Display strings frozen when the entry is built (spec 03 §3). Built off the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowTexts {
    pub size: Arc<str>,
    pub modified: Arc<str>,
    pub type_name: Arc<str>,
}

/// One listing row. Immutable and shared (`Arc<Entry>`): a same-folder reread keeps the old
/// `Arc` when content is equal, which is how "already asked for a thumbnail" survives.
/// Per-row mutable visuals live in `state::Visuals`, keyed by name, never in here.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: Name,
    pub size: i64,
    pub modified: Option<UtcTicks>,
    pub flags: Flags,
    /// Lowercased, no dot; empty for directories and `.bashrc` (spec 01 §3.1).
    pub ext: WStr,
    pub texts: RowTexts,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.flags.contains(Flags::DIRECTORY)
    }
    pub fn content_risky(&self) -> bool {
        self.flags.contains(Flags::OFFLINE) || self.flags.contains(Flags::CLOUD)
    }
    pub fn same_content(&self, other: &Entry) -> bool {
        todo!("name raw, size, modified, flags")
    }
}

/// Hidden and system share one toggle; list and tree both call this (spec 01 §4).
pub fn visible(flags: Flags, show_hidden: bool) -> bool {
    show_hidden || !(flags.contains(Flags::HIDDEN) || flags.contains(Flags::SYSTEM))
}

/// Raw watcher notification (spec 01 §11.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderChange {
    Added(WStr),
    Removed(WStr),
    Changed(WStr),
    Renamed { old: WStr, new: WStr },
    Overflow,
}

/// What to reread, drop and rename (spec 01 §11.2). Pure.
#[derive(Clone, Debug, Default)]
pub struct ChangeBatch {
    pub reread: Vec<WStr>,
    pub removals: Vec<WStr>,
    pub renames: Vec<(WStr, WStr)>,
    pub full_refresh: bool,
}
impl ChangeBatch {
    pub fn from(changes: &[FolderChange]) -> ChangeBatch {
        todo!()
    }
}

/// Merge result: the new list plus the minimal edit script for the item-area model.
pub struct Reconciled {
    pub entries: Vec<Arc<Entry>>,
    pub selection: Vec<Name>,
    pub ops: Vec<ListOp>,
}

/// Edit script so the visible window updates without a reset (scroll anchor kept).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListOp {
    Remove(usize),
    Insert(usize),
    Move { from: usize, to: usize },
    Replace(usize),
}

/// renames -> removals -> rereads, then full sort (spec 01 §12). Runs on a worker
/// (`Job::Compute`) because sorting 100k names on the UI thread is a visible stall.
pub fn reconcile(
    current: &[Arc<Entry>],
    selection: &[Name],
    reread: Vec<Arc<Entry>>,
    removals: &[WStr],
    renames: &[(WStr, WStr)],
    order: &ItemOrder,
) -> Reconciled {
    todo!()
}

/// Edit script from old to new order (spec 03 §2.4 merge path). Pure and tested alone.
pub fn diff(old: &[Arc<Entry>], new: &[Arc<Entry>]) -> Vec<ListOp> {
    todo!()
}

/// Group header label (spec 01 §7.2). `now` and `tz` are arguments, never read here.
pub fn group_label(e: &Entry, key: SortKey, now: UtcTicks, tz: &dyn TimeZone) -> WStr {
    todo!()
}

/// Group key becomes the primary sort criterion (spec 01 §7.3).
pub fn with_group_key(sort: &SortSpec, group: Option<SortKey>) -> SortSpec {
    todo!()
}

/// Supplied by the platform (Windows time zone), fixed offsets in tests.
pub trait TimeZone {
    fn offset_minutes_at(&self, utc: UtcTicks) -> i32;
}

/// Culture data the .NET formatters used: separators and short date/time patterns.
/// Read once from the OS by the platform crate (open question: ICU vs NLS values).
#[derive(Clone, Debug)]
pub struct Culture {
    pub group_separator: String,
    pub decimal_separator: String,
    pub short_date: String,
    pub short_time: String,
    pub am: String,
    pub pm: String,
}

pub mod format {
    use super::{Culture, TimeZone, UtcTicks};
    pub fn size(bytes: i64, is_dir: bool, c: &Culture) -> String {
        todo!("1024-based, KB ceiling, MB/GB 1 decimal away-from-zero (spec 01 §8.1)")
    }
    pub fn modified(t: Option<UtcTicks>, tz: &dyn TimeZone, c: &Culture) -> String {
        todo!("short date + ' ' + short time, empty when unknown (spec 01 §8.2)")
    }
    pub fn count(n: u64, c: &Culture) -> String {
        todo!("N0")
    }
}

/// Parent of an entry's location, for activation and shell calls.
pub fn entry_location(folder: &Location, e: &Entry) -> Option<Location> {
    folder.child_of_listing(&e.name)
}
