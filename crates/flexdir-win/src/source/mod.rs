//! Folder listing: routing, batching and row building. Spec 02 §3, 01 §10.2, 03 §2.4.
//!
//! The listing functions hand over raw `Found` records in file-system order; this module
//! counts them into batches (first 1, then 256, by count only), then per batch filters by
//! the hidden policy, builds rows and sorts within the batch. Counting happens before the
//! filter, so a batch that filters to nothing is still emitted: the first one is what
//! replaces the previous folder's list.
pub mod fs;
pub mod shares;
pub mod walk;

use std::sync::Arc;

use flexdir_core::item::{visible, Entry, Flags, RowTexts, UtcTicks};
use flexdir_core::location::Location;
use flexdir_core::sort::ItemOrder;
use flexdir_core::text::WStr;

use crate::{Cancel, Halt};

pub const FIRST_BATCH: usize = 1;
pub const BATCH: usize = 256;

/// What a row needs besides the directory record.
pub struct RowPrep<'a> {
    pub show_hidden: bool,
    pub order: &'a ItemOrder,
    /// Size, time and type-name strings. The type name comes from `SHGetFileInfo`, which
    /// lives behind its own gate, so the caller supplies the whole set.
    pub texts: &'a dyn Fn(&Entry) -> RowTexts,
}

/// One directory record as the OS gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: WStr,
    /// 0 for directories: folder sizes are not computed.
    pub size: i64,
    /// `None` only where the source has no time (shares).
    pub modified: Option<UtcTicks>,
    pub flags: Flags,
}

/// Streams `folder` as batches into `emit`, then returns. A cancelled call returns
/// `Cancelled` and emits nothing after the cancel was seen; a failure discards the records
/// not yet emitted, as the stream ends at the failure.
pub fn enumerate(
    folder: &Location,
    prep: &RowPrep,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Vec<Arc<Entry>>),
) -> Result<(), Halt> {
    cancel.check()?;
    let mut pending = Vec::with_capacity(FIRST_BATCH);
    let mut target = FIRST_BATCH;
    // Building rows runs the caller's texts (a shell lookup), so a cancel can land inside it.
    let mut send = |batch: Vec<Found>| -> Result<(), Halt> {
        let built = rows(batch, prep);
        cancel.check()?;
        emit(built);
        Ok(())
    };
    let mut push = |found: Found| -> Result<(), Halt> {
        cancel.check()?;
        pending.push(found);
        if pending.len() == target {
            send(std::mem::take(&mut pending))?;
            target = BATCH;
        }
        Ok(())
    };
    if folder.is_server() {
        shares::list(folder, &mut push)?;
    } else {
        fs::list(folder, cancel, &mut push)?;
    }
    cancel.check()?;
    if !pending.is_empty() {
        send(pending)?;
    }
    Ok(())
}

fn rows(batch: Vec<Found>, prep: &RowPrep) -> Vec<Arc<Entry>> {
    let mut rows: Vec<Arc<Entry>> = batch
        .into_iter()
        .filter(|f| visible(f.flags, prep.show_hidden))
        .map(|f| Arc::new(row(f, prep)))
        .collect();
    prep.order.sort(&mut rows);
    rows
}

pub(crate) fn row(f: Found, prep: &RowPrep) -> Entry {
    texted(
        Entry::new(f.name, f.size, f.modified, f.flags, blank()),
        prep,
    )
}

/// A search result keyed by `path` below the start folder (spec 07 §5.1).
pub(crate) fn row_below(path: WStr, f: &Found, prep: &RowPrep) -> Entry {
    texted(
        Entry::below(path, f.size, f.modified, f.flags, blank()),
        prep,
    )
}

fn blank() -> RowTexts {
    RowTexts {
        size: Arc::from(""),
        modified: Arc::from(""),
        type_name: Arc::from(""),
    }
}

fn texted(mut e: Entry, prep: &RowPrep) -> Entry {
    e.texts = (prep.texts)(&e);
    e
}

/// .NET ticks (from 0001-01-01) of a `FILETIME` (from 1601-01-01).
pub(crate) fn ticks_from_filetime(filetime: i64) -> UtcTicks {
    const FROM_0001_TO_1601: i64 = 504_911_232_000_000_000;
    UtcTicks(filetime + FROM_0001_TO_1601)
}
