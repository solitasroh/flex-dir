//! flexdir-win. The Win32 side: blocking functions that take core types and give core types
//! back. No state of its own; which thread calls what is the bin crate's executor table.
//! Handles, COM pointers and PIDLs never leave the function that made them.
//!
//! Every path handed to the OS is `Location::display()`, never the `\\?\` form: the shell
//! parser does not know the extended prefix (spec 02 §0.1).
#![cfg(windows)]

pub mod activate;
pub mod cancel;
pub mod clipboard;
mod com;
pub mod ctxmenu;
pub mod dragdrop;
pub mod fileops;
pub mod files;
pub mod git;
pub mod instance;
pub mod locale;
pub mod logs;
pub mod network_places;
pub mod shell_info;
pub mod source;
pub mod sta;
pub mod stat;
pub mod storage;
pub mod theme;
pub mod thumbs;
pub mod tools;
pub mod tray;
pub mod update;
pub mod watch;
pub mod window;
pub mod wsl;

pub use cancel::Cancel;

use flexdir_core::error::{classify, ErrorKind};
use flexdir_core::location::Location;

/// Why an executor call did not produce its result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Classified location failure (spec 01 §9); `code` is the Win32 code, 0 when unknown.
    Location {
        kind: ErrorKind,
        at: Location,
        code: u32,
    },
    /// Out of contract; shown as "작업을 마치지 못했습니다 — …".
    Other(String),
}

/// A cancelled call sends nothing, not even a failure (spec 02 §0.4), so it is its own arm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Halt {
    Cancelled,
    Failed(Failure),
}

impl From<Failure> for Halt {
    fn from(f: Failure) -> Halt {
        Halt::Failed(f)
    }
}

/// Win32 code inside an HRESULT: only the `0x8007` facility carries one (spec 02 §0.3).
pub fn win32_code(hr: i32) -> u32 {
    const FACILITY_WIN32: u32 = 0x8007_0000;
    let hr = hr as u32;
    if hr & 0xFFFF_0000 == FACILITY_WIN32 {
        hr & 0xFFFF
    } else {
        0
    }
}

/// A code nothing classifies (0 included) is `Unknown`, never dropped (spec 02 §0.3).
pub(crate) fn located(at: &Location, code: u32) -> Failure {
    Failure::Location {
        kind: classify(code).unwrap_or(ErrorKind::Unknown),
        at: at.clone(),
        code,
    }
}

pub(crate) fn code_of(e: &windows::core::Error) -> u32 {
    win32_code(e.code().0)
}

/// A kernel handle closed when dropped; never leaves the function that opened it.
pub(crate) struct Handle(pub(crate) windows::Win32::Foundation::HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful open and is closed exactly once.
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
    }
}

pub(crate) fn io_failure(e: &std::io::Error, at: &Location) -> Failure {
    match e.raw_os_error() {
        Some(code) => located(at, code as u32),
        None => Failure::Other(e.to_string()),
    }
}

/// NUL-terminated display path for a `PCWSTR` argument.
pub(crate) fn os_path(at: &Location) -> Vec<u16> {
    let mut v = at.display().units().to_vec();
    v.push(0);
    v
}

/// Display path for kernel32 file calls, in the `\\?\` form from `MAX_PATH` on as .NET's
/// file API adds it. The shell never gets this form (spec 02 §0.1); kernel32 needs it past
/// 260 units, where the display form fails as "path not found".
pub(crate) fn file_path(at: &Location) -> Vec<u16> {
    const MAX_PATH: usize = 260;
    let shown = at.display();
    let units = shown.units();
    if units.len() < MAX_PATH {
        return os_path(at);
    }
    let mut v: Vec<u16> = if at.is_network() {
        r"\\?\UNC"
            .encode_utf16()
            .chain(units[1..].iter().copied())
            .collect()
    } else {
        r"\\?\"
            .encode_utf16()
            .chain(units.iter().copied())
            .collect()
    };
    v.push(0);
    v
}

/// Display path for std's file API, which takes `OsString` and so any UTF-16.
pub(crate) fn std_path(at: &Location) -> std::path::PathBuf {
    use std::os::windows::ffi::OsStringExt;
    std::ffi::OsString::from_wide(at.display().units()).into()
}

/// Units up to the first NUL.
pub(crate) fn until_nul(units: &[u16]) -> &[u16] {
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    &units[..end]
}

/// `SHGetKnownFolderPath(id, 0, NULL)` as a location; `None` when unset or unparsable. The
/// shell checks that the folder is there, which for a redirected one is a trip to the
/// network.
pub(crate) fn known_folder(id: &windows::core::GUID) -> Option<Location> {
    known_folder_with(id, windows::Win32::UI::Shell::KF_FLAG_DEFAULT)
}

/// Where a known folder is set to be, without asking the disk whether it is there: for the
/// UI thread, which must not wait on storage.
pub(crate) fn known_folder_unverified(id: &windows::core::GUID) -> Option<Location> {
    known_folder_with(id, windows::Win32::UI::Shell::KF_FLAG_DONT_VERIFY)
}

fn known_folder_with(
    id: &windows::core::GUID,
    flags: windows::Win32::UI::Shell::KNOWN_FOLDER_FLAG,
) -> Option<Location> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::SHGetKnownFolderPath;
    // SAFETY: on success the shell hands over a NUL-terminated string we free right here.
    let units = unsafe {
        let p = SHGetKnownFolderPath(id, flags, None).ok()?;
        let units = p.as_wide().to_vec();
        CoTaskMemFree(Some(p.0 as *const _));
        units
    };
    Location::parse(&units).ok()
}
