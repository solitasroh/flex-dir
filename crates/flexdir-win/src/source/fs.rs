//! File-system listing. Spec 02 §3.2.
//!
//! A producer thread reads the directory 64 KiB at a time and runs at most 512 records ahead
//! of the consumer through a bounded channel. The consumer (the caller's thread) checks the
//! token on every record: records already in the channel keep coming after a cancel, and
//! drawing them would put the old folder's entries into the new one.
use std::sync::mpsc::{sync_channel, RecvTimeoutError, SyncSender};
use std::time::Duration;

use windows::Win32::Storage::FileSystem::{
    CreateFileW, FileFullDirectoryInfo, GetFileInformationByHandleEx, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FULL_DIR_INFO, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};

use flexdir_core::error::ErrorKind;
use flexdir_core::item::Flags;
use flexdir_core::location::Location;
use flexdir_core::text::WStr;

use super::{ticks_from_filetime, Found};
use crate::{code_of, file_path, located, Cancel, Failure, Halt, Handle};

/// One directory read; .NET's `EnumerationOptions.BufferSize` the C# app set.
const FETCH: usize = 64 * 1024;
/// Records read ahead of the consumer before the producer waits.
const AHEAD: usize = 512;
/// How long an SMB delete-pending refusal is given to clear (five times the measured window).
const DELETE_PENDING: Duration = Duration::from_millis(250);
const POLL: Duration = Duration::from_millis(10);

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_NO_MORE_FILES: u32 = 18;
const ERROR_INVALID_PARAMETER: u32 = 87;

/// SMB refuses to open a directory it is still deleting with ACCESS_DENIED; a watcher that
/// rereads right away lands in that window. Only that case is asked again: an unreachable
/// server takes 42 s per question, and a real denial answers the same twice.
pub fn retries_open(folder: &Location, code: u32) -> bool {
    folder.is_network() && code == ERROR_ACCESS_DENIED
}

pub(super) fn list(
    folder: &Location,
    cancel: &Cancel,
    sink: &mut dyn FnMut(Found) -> Result<(), Halt>,
) -> Result<(), Halt> {
    let (tx, rx) = sync_channel(AHEAD);
    let (at, token) = (folder.clone(), cancel.clone());
    // Not joined: a producer stuck in a network call ends on its own once the receiver is
    // gone, and the folder switch must not wait for it.
    std::thread::Builder::new()
        .name("flex-dir enumerate".into())
        .spawn(move || produce(&at, &token, &tx))
        .map_err(|e| Failure::Other(e.to_string()))?;
    loop {
        match rx.recv_timeout(POLL) {
            Ok(Ok(found)) => sink(found)?,
            Ok(Err(failure)) => {
                cancel.check()?;
                return Err(Halt::Failed(failure));
            }
            Err(RecvTimeoutError::Timeout) => cancel.check()?,
            Err(RecvTimeoutError::Disconnected) => return cancel.check(),
        }
    }
}

type Record = Result<Found, Failure>;

fn produce(folder: &Location, cancel: &Cancel, tx: &SyncSender<Record>) {
    let dir = match open_retrying(folder, cancel) {
        Ok(Some(dir)) => dir,
        Ok(None) => return,
        Err(failure) => {
            let _ = tx.send(Err(failure));
            return;
        }
    };
    let mut buf = new_buffer();
    let mut send = |found: Found| -> bool {
        if cancel.is_cancelled() {
            return false;
        }
        // .NET's `Combine` refused such a name and failed the whole listing (spec 02
        // uncertain 13); the core cannot hold a row it cannot address.
        if folder.child(found.name.units()).is_err() {
            let _ = tx.send(Err(Failure::Location {
                kind: ErrorKind::Unknown,
                at: folder.clone(),
                code: ERROR_INVALID_PARAMETER,
            }));
            return false;
        }
        tx.send(Ok(found)).is_ok()
    };
    if let Err(code) = read_dir(&dir, &mut buf, &mut send) {
        let _ = tx.send(Err(located(folder, code)));
    }
}

/// One `FETCH`-byte read buffer, 8-aligned.
pub(super) fn new_buffer() -> Vec<u64> {
    vec![0u64; FETCH / 8]
}

/// Opens `folder` and hands every record to `each` on this thread; the Win32 code on failure.
/// No delete-pending retry: a walk that meets such a folder counts it as unreadable.
pub(super) fn read_folder(
    folder: &Location,
    buf: &mut [u64],
    each: &mut dyn FnMut(Found) -> bool,
) -> Result<(), u32> {
    let dir = open(folder)?;
    read_dir(&dir, buf, each)
}

/// Reads `dir` to its end, or until `each` answers false.
fn read_dir(dir: &Handle, buf: &mut [u64], each: &mut dyn FnMut(Found) -> bool) -> Result<(), u32> {
    assert_eq!(buf.len(), FETCH / 8);
    loop {
        // SAFETY: `buf` is 8-aligned and FETCH bytes long; the OS writes at most that.
        let read = unsafe {
            GetFileInformationByHandleEx(
                dir.0,
                FileFullDirectoryInfo,
                buf.as_mut_ptr().cast(),
                FETCH as u32,
            )
        };
        if let Err(e) = read {
            let code = code_of(&e);
            return if code == ERROR_NO_MORE_FILES {
                Ok(())
            } else {
                Err(code)
            };
        }
        for found in records(buf) {
            if !each(found) {
                return Ok(());
            }
        }
    }
}

/// `Ok(None)` when cancelled during the delete-pending wait.
fn open_retrying(folder: &Location, cancel: &Cancel) -> Result<Option<Handle>, Failure> {
    match open(folder) {
        Err(code) if retries_open(folder, code) => {
            if cancel.sleep(DELETE_PENDING) {
                return Ok(None);
            }
            open(folder)
                .map(Some)
                .map_err(|code| open_failure(folder, code))
        }
        other => other.map(Some).map_err(|code| open_failure(folder, code)),
    }
}

/// .NET reports a missing directory handle as PATH_NOT_FOUND even when the OS said FILE.
pub(super) fn open_failure(folder: &Location, code: u32) -> Failure {
    located(
        folder,
        if code == ERROR_FILE_NOT_FOUND {
            ERROR_PATH_NOT_FOUND
        } else {
            code
        },
    )
}

fn open(folder: &Location) -> Result<Handle, u32> {
    let path = file_path(folder);
    // SAFETY: `path` is NUL-terminated and outlives the call.
    let h = unsafe {
        CreateFileW(
            windows::core::PCWSTR(path.as_ptr()),
            FILE_LIST_DIRECTORY.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .map_err(|e| code_of(&e))?;
    Ok(Handle(h))
}

/// Walks the `FILE_FULL_DIR_INFO` chain of one read, skipping `.` and `..`.
fn records(buf: &[u64]) -> Vec<Found> {
    let base = buf.as_ptr().cast::<u8>();
    let mut out = Vec::new();
    let mut offset = 0usize;
    loop {
        // SAFETY: offsets come from the OS's own chain inside the FETCH bytes it filled, and
        // each record's name lies within the buffer. A record is not always on an 8-byte
        // boundary, so nothing is read through a reference to it.
        let (info, name) = unsafe {
            let at = base.add(offset).cast::<FILE_FULL_DIR_INFO>();
            let info = at.read_unaligned();
            let first = std::ptr::addr_of!((*at).FileName).cast::<u16>();
            let name: Vec<u16> = (0..info.FileNameLength as usize / 2)
                .map(|i| first.add(i).read_unaligned())
                .collect();
            (info, name)
        };
        if name != [u16::from(b'.')] && name != [u16::from(b'.'), u16::from(b'.')] {
            let flags = Flags::from_win32(info.FileAttributes);
            out.push(Found {
                name: WStr::from_units(&name),
                size: if flags.contains(Flags::DIRECTORY) {
                    0
                } else {
                    info.EndOfFile
                },
                modified: Some(ticks_from_filetime(info.LastWriteTime)),
                flags,
            });
        }
        if info.NextEntryOffset == 0 {
            return out;
        }
        offset += info.NextEntryOffset as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::records;

    const NAME_AT: usize = 68;

    /// One `FILE_FULL_DIR_INFO` at `at`: the offset to the next one and the name.
    fn put(bytes: &mut [u8], at: usize, next: u32, name: &str) {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        bytes[at..at + 4].copy_from_slice(&next.to_le_bytes());
        bytes[at + 60..at + 64].copy_from_slice(&(name.len() as u32).to_le_bytes());
        bytes[at + NAME_AT..at + NAME_AT + name.len()].copy_from_slice(&name);
    }

    /// The root of a drive was seen to chain a record at an offset that is no multiple of
    /// eight, whatever the documentation says.
    #[test]
    fn a_record_the_os_chained_off_the_eight_byte_grid_is_read_all_the_same() {
        let mut bytes = [0u8; 256];
        put(&mut bytes, 0, 74, "ab");
        put(&mut bytes, 74, 0, "c.txt");
        let mut words = [0u64; 32];
        for (word, eight) in words.iter_mut().zip(bytes.as_chunks::<8>().0) {
            *word = u64::from_ne_bytes(*eight);
        }
        let names: Vec<String> = records(&words)
            .iter()
            .map(|found| found.name.to_display())
            .collect();
        assert_eq!(names, ["ab", "c.txt"]);
    }
}
