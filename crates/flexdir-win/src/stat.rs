//! Rereading named entries after watch changes. Spec 02 §3.2 (single lookup), 03 §4.3.
//!
//! The values read here are what the list shows: a notification says only that something
//! changed. A missing entry and a hidden one (when hidden are not shown) both come back as
//! `None`, so the caller removes them the same way.
use std::sync::Arc;

use windows::Win32::Storage::FileSystem::{
    GetFileAttributesExW, GetFileExInfoStandard, WIN32_FILE_ATTRIBUTE_DATA,
};

use flexdir_core::item::{visible, Entry, Flags};
use flexdir_core::location::Location;
use flexdir_core::text::WStr;

use crate::source::{row, ticks_from_filetime, Found, RowPrep};
use crate::{code_of, file_path, located, Cancel, Failure, Halt};

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;

/// Whether anything is at `at`, file or folder. A lookup that fails counts as gone: after a
/// file operation, a row that cannot be found is not shown (spec 07 §5.8).
pub fn exists(at: &Location) -> bool {
    let path = file_path(at);
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    // SAFETY: `path` is NUL-terminated and outlives the call; `data` is the right size.
    unsafe {
        GetFileAttributesExW(
            windows::core::PCWSTR(path.as_ptr()),
            GetFileExInfoStandard,
            (&mut data as *mut WIN32_FILE_ATTRIBUTE_DATA).cast(),
        )
    }
    .is_ok()
}

/// A name as asked, with its row or `None` when it is gone or hidden.
pub type Reread = (WStr, Option<Arc<Entry>>);

/// One answer per name, in order. The first failure ends the whole call, as the C# loop
/// let its exception out and the watch stopped.
pub fn stat(
    folder: &Location,
    names: &[WStr],
    prep: &RowPrep,
    cancel: &Cancel,
) -> Result<Vec<Reread>, Halt> {
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        cancel.check()?;
        let item = folder
            .child(name.units())
            .map_err(|e| Failure::Other(format!("{e:?}: {}", name.to_display())))?;
        let found = lookup(&item)?.filter(|f| visible(f.flags, prep.show_hidden));
        out.push((name.clone(), found.map(|f| Arc::new(row(f, prep)))));
    }
    cancel.check()?;
    Ok(out)
}

/// Attributes, last write time and length in one call, so nothing can vanish in between.
fn lookup(item: &Location) -> Result<Option<Found>, Failure> {
    let path = file_path(item);
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    // SAFETY: `path` is NUL-terminated; `data` is the struct this info level fills.
    let read = unsafe {
        GetFileAttributesExW(
            windows::core::PCWSTR(path.as_ptr()),
            GetFileExInfoStandard,
            (&mut data as *mut WIN32_FILE_ATTRIBUTE_DATA).cast(),
        )
    };
    if let Err(e) = read {
        return match code_of(&e) {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
            code => Err(located(item, code)),
        };
    }
    let flags = Flags::from_win32(data.dwFileAttributes);
    let join = |high: u32, low: u32| (i64::from(high) << 32) | i64::from(low);
    Ok(Some(Found {
        name: item.name(),
        size: if flags.contains(Flags::DIRECTORY) {
            0
        } else {
            join(data.nFileSizeHigh, data.nFileSizeLow)
        },
        modified: Some(ticks_from_filetime(join(
            data.ftLastWriteTime.dwHighDateTime,
            data.ftLastWriteTime.dwLowDateTime,
        ))),
        flags,
    }))
}
