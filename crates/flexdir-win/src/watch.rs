//! Folder watch with `ReadDirectoryChangesW`. Spec 02 §4, grouping per spec 03 §4.2.
//!
//! Runs on the thread that calls it until cancelled. Each completed read is one "the stream
//! has nothing more right now" point, so its changes are emitted then, in groups of at most
//! 64. No time-based debounce.
//!
//! A folder the OS cannot notify about (WSL's 9P share) is read again every `POLL` and the
//! two readings compared instead.
use std::collections::HashMap;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, ReadDirectoryChangesW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use flexdir_core::item::FolderChange;
use flexdir_core::location::Location;
use flexdir_core::text::WStr;

use crate::source::{fs, Found};
use crate::{code_of, file_path, located, Cancel, Failure, Handle};

/// The default 8 KiB overflows on a single 100-file copy, losing every individual change.
pub const BUFFER: usize = 64 * 1024;
/// At most this many changes per emitted group.
pub const GROUP: usize = 64;
/// Without last-write and size, a file whose content alone changed is never refreshed.
const FILTER: FILE_NOTIFY_CHANGE = FILE_NOTIFY_CHANGE(
    FILE_NOTIFY_CHANGE_FILE_NAME.0
        | FILE_NOTIFY_CHANGE_DIR_NAME.0
        | FILE_NOTIFY_CHANGE_LAST_WRITE.0
        | FILE_NOTIFY_CHANGE_SIZE.0,
);
/// How long one wait lasts before the token is looked at again.
const SLICE_MS: u32 = 25;
const ERROR_OPERATION_ABORTED: u32 = 995;
const ERROR_INVALID_FUNCTION: u32 = 1;
/// How often a folder that cannot notify is read again.
pub const POLL: Duration = Duration::from_secs(2);

const ADDED: u32 = 1;
const REMOVED: u32 = 2;
const MODIFIED: u32 = 3;
const RENAMED_OLD: u32 = 4;
const RENAMED_NEW: u32 = 5;

/// OS records of one read to changes. A rename's old and new name come as two records; one
/// without its partner keeps an empty name on the missing side, so the old name survives
/// for the selection. Unknown actions are dropped.
pub fn changes(records: &[(u32, WStr)]) -> Vec<FolderChange> {
    let mut out = Vec::new();
    let mut old: Option<WStr> = None;
    for (action, name) in records {
        if *action == RENAMED_NEW {
            out.push(FolderChange::Renamed {
                old: old.take().unwrap_or_default(),
                new: name.clone(),
            });
            continue;
        }
        if let Some(lone) = old.take() {
            out.push(FolderChange::Renamed {
                old: lone,
                new: WStr::default(),
            });
        }
        match *action {
            ADDED => out.push(FolderChange::Added(name.clone())),
            REMOVED => out.push(FolderChange::Removed(name.clone())),
            MODIFIED => out.push(FolderChange::Changed(name.clone())),
            RENAMED_OLD => old = Some(name.clone()),
            _ => {}
        }
    }
    if let Some(lone) = old {
        out.push(FolderChange::Renamed {
            old: lone,
            new: WStr::default(),
        });
    }
    out
}

/// Watches `folder` (not its subfolders) until `cancel`, then returns `Ok(())` without a
/// word: every folder switch ends a watch, so ending is not an error. A full buffer is an
/// `Overflow` and the watch goes on. Any other error (the folder deleted, the network
/// gone) closes the handle and sends one `Overflow`, then the call waits for its cancel, as
/// the C# stream stayed open after `Error`. `Err` only when the watch cannot start.
pub fn watch(
    folder: &Location,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Vec<FolderChange>),
) -> Result<(), Failure> {
    watch_in(folder, false, cancel, emit)
}

/// `watch` with the subfolders too: a change's name is its path below `folder`, parts joined
/// by backslashes. A folder that cannot notify is read again every `POLL`, its own entries only.
pub fn watch_tree(
    folder: &Location,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Vec<FolderChange>),
) -> Result<(), Failure> {
    watch_in(folder, true, cancel, emit)
}

fn watch_in(
    folder: &Location,
    subtree: bool,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Vec<FolderChange>),
) -> Result<(), Failure> {
    if cancel.is_cancelled() {
        return Ok(());
    }
    let dir = open(folder)?;
    // SAFETY: plain manual-reset event, closed by `Handle`.
    let event = Handle(
        unsafe { CreateEventW(None, true, false, None) }
            .map_err(|e| located(folder, code_of(&e)))?,
    );
    let ended = match follow(&dir, &event, subtree, cancel, emit) {
        Err(code) if polls(code) => None,
        read => Some(read.map_err(|code| located(folder, code))?),
    };
    // Closed before the Overflow goes out: on SMB an open handle can keep a deleted folder
    // delete-pending, and the refresh the Overflow asks for would be refused.
    drop((event, dir));
    match ended {
        Some(ended) => {
            end(ended, cancel, emit);
            Ok(())
        }
        None => poll(folder, POLL, cancel, emit),
    }
}

/// True for the code a folder gives when it cannot report changes at all.
pub fn polls(code: u32) -> bool {
    code == ERROR_INVALID_FUNCTION
}

/// `watch` for a folder that cannot notify: reads it every `every` and emits what changed
/// between two readings. Same ending as `watch`; `Err` only when the first reading fails.
pub fn poll(
    folder: &Location,
    every: Duration,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Vec<FolderChange>),
) -> Result<(), Failure> {
    if cancel.is_cancelled() {
        return Ok(());
    }
    let mut buf = fs::new_buffer();
    let mut before = read(folder, &mut buf, cancel).map_err(|code| located(folder, code))?;
    let ended = loop {
        if cancel.sleep(every) {
            break Ended::Cancelled;
        }
        let Ok(after) = read(folder, &mut buf, cancel) else {
            break Ended::Dead;
        };
        if cancel.is_cancelled() {
            break Ended::Cancelled;
        }
        for group in groups(diff(&before, &after)) {
            if cancel.is_cancelled() {
                return Ok(());
            }
            emit(group);
        }
        before = after;
    };
    end(ended, cancel, emit);
    Ok(())
}

/// What changed from `before` to `after`: removals first, then additions and size or time
/// changes in the order of `after`. Names are compared exactly, as 9P keeps names that
/// differ only in case apart.
pub fn diff(before: &[Found], after: &[Found]) -> Vec<FolderChange> {
    let old: HashMap<&WStr, &Found> = before.iter().map(|f| (&f.name, f)).collect();
    let new: HashMap<&WStr, &Found> = after.iter().map(|f| (&f.name, f)).collect();
    let mut out: Vec<FolderChange> = before
        .iter()
        .filter(|f| !new.contains_key(&f.name))
        .map(|f| FolderChange::Removed(f.name.clone()))
        .collect();
    for f in after {
        match old.get(&f.name) {
            None => out.push(FolderChange::Added(f.name.clone())),
            Some(o) if o.size != f.size || o.modified != f.modified => {
                out.push(FolderChange::Changed(f.name.clone()))
            }
            Some(_) => {}
        }
    }
    out
}

fn read(folder: &Location, buf: &mut [u64], cancel: &Cancel) -> Result<Vec<Found>, u32> {
    let mut all = Vec::new();
    fs::read_folder(folder, buf, &mut |found| {
        all.push(found);
        !cancel.is_cancelled()
    })?;
    Ok(all)
}

/// A dead watch says so once with an Overflow, then waits for its cancel.
fn end(ended: Ended, cancel: &Cancel, emit: &mut dyn FnMut(Vec<FolderChange>)) {
    if ended == Ended::Dead && !cancel.is_cancelled() {
        emit(vec![FolderChange::Overflow]);
        park(cancel);
    }
}

/// The split at "the stream has nothing more right now": groups of at most 64, in order.
pub fn groups(changes: Vec<FolderChange>) -> Vec<Vec<FolderChange>> {
    changes.chunks(GROUP).map(<[_]>::to_vec).collect()
}

#[derive(PartialEq, Eq)]
enum Ended {
    Cancelled,
    /// The handle reported an error; it is not read again.
    Dead,
}

/// Reads until cancel or error; `Err(code)` only when the very first read cannot start.
fn follow(
    dir: &Handle,
    event: &Handle,
    subtree: bool,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Vec<FolderChange>),
) -> Result<Ended, u32> {
    let mut buf = vec![0u32; BUFFER / 4];
    let mut first = true;
    loop {
        let mut ov = OVERLAPPED {
            hEvent: event.0,
            ..Default::default()
        };
        // SAFETY: `buf` and `ov` stay alive and unmoved until this read has completed or been
        // cancelled and drained in `wait`; the buffer is DWORD-aligned as required.
        let armed = unsafe {
            let _ = ResetEvent(event.0);
            ReadDirectoryChangesW(
                dir.0,
                buf.as_mut_ptr().cast(),
                BUFFER as u32,
                subtree,
                FILTER,
                None,
                Some(&mut ov),
                None,
            )
        };
        if let Err(e) = armed {
            return if first {
                Err(code_of(&e))
            } else {
                Ok(Ended::Dead)
            };
        }
        first = false;
        let read = match wait(dir.0, event.0, &ov, cancel) {
            Wait::Cancelled => return Ok(Ended::Cancelled),
            Wait::Failed(ERROR_OPERATION_ABORTED) => return Ok(Ended::Cancelled),
            Wait::Failed(_) => return Ok(Ended::Dead),
            Wait::Done(0) => vec![vec![FolderChange::Overflow]],
            Wait::Done(bytes) => groups(changes(&records(&buf, bytes as usize))),
        };
        for group in read {
            // A cancelled watch sends nothing more, even what it has already read.
            if cancel.is_cancelled() {
                return Ok(Ended::Cancelled);
            }
            emit(group);
        }
    }
}

enum Wait {
    Done(u32),
    Failed(u32),
    Cancelled,
}

fn wait(dir: HANDLE, event: HANDLE, ov: &OVERLAPPED, cancel: &Cancel) -> Wait {
    loop {
        // SAFETY: `event` is a live event handle.
        if unsafe { WaitForSingleObject(event, SLICE_MS) } == WAIT_OBJECT_0 {
            break;
        }
        if cancel.is_cancelled() {
            let mut n = 0;
            // SAFETY: cancel the read issued with `ov`, then block until the OS is done with
            // `ov` and the buffer, so the caller may free them.
            unsafe {
                let _ = CancelIoEx(dir, Some(ov));
                let _ = GetOverlappedResult(dir, ov, &mut n, true);
            }
            return Wait::Cancelled;
        }
    }
    let mut n = 0;
    // SAFETY: the event fired, so the read with `ov` has completed.
    match unsafe { GetOverlappedResult(dir, ov, &mut n, false) } {
        Ok(()) => Wait::Done(n),
        Err(e) => Wait::Failed(code_of(&e)),
    }
}

fn park(cancel: &Cancel) {
    while !cancel.sleep(std::time::Duration::from_secs(3600)) {}
}

fn open(folder: &Location) -> Result<Handle, Failure> {
    let path = file_path(folder);
    // SAFETY: `path` is NUL-terminated and outlives the call.
    let h = unsafe {
        CreateFileW(
            windows::core::PCWSTR(path.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            // Delete sharing, or the watch itself would stop the user deleting the folder.
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
            None,
        )
    }
    .map_err(|e| located(folder, code_of(&e)))?;
    Ok(Handle(h))
}

/// Walks the `FILE_NOTIFY_INFORMATION` chain in the first `len` bytes.
fn records(buf: &[u32], len: usize) -> Vec<(u32, WStr)> {
    let base = buf.as_ptr().cast::<u8>();
    let mut out = Vec::new();
    let mut offset = 0usize;
    while offset < len {
        // SAFETY: offsets follow the OS's chain inside the `len` bytes it reported; records
        // are DWORD-aligned and each name lies inside its record.
        let (info, name) = unsafe {
            let info = &*base.add(offset).cast::<FILE_NOTIFY_INFORMATION>();
            let name = std::slice::from_raw_parts(
                info.FileName.as_ptr(),
                info.FileNameLength as usize / 2,
            );
            (info, name)
        };
        out.push((info.Action.0, WStr::from_units(name)));
        if info.NextEntryOffset == 0 {
            break;
        }
        offset += info.NextEntryOffset as usize;
    }
    out
}
