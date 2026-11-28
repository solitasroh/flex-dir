//! Drives, free space and the known folders. Spec 02 §11, §12, §14.
//!
//! Every call here may touch storage: a dropped mapping or an empty card reader blocks for
//! seconds, and a redirected Documents folder goes to the network. None of it fails toward
//! the caller; "unknown" is a value (`None`, an empty list), and only a cancel stops a call.
use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::Diagnostics::Debug::{
    SetThreadErrorMode, SEM_FAILCRITICALERRORS, THREAD_ERROR_MODE,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Profile,
};

use flexdir_core::location::Location;

use crate::{known_folder, known_folder_unverified, os_path, until_nul, Cancel, Halt};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const DRIVE_RAMDISK: u32 = 6;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    pub root: Location,
    /// `{volume or type name} ({letter}:)`; the letter tells two same-named volumes apart.
    pub label: String,
    /// `\\server` of a mapped network drive; the tree's network entries are built from these.
    pub server: Option<Location>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnownKind {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownFolder {
    pub kind: KnownKind,
    /// Fixed Korean whatever the OS language: path segments would mix languages in the menu.
    pub label: &'static str,
    /// `None` keeps the slot when the folder is missing; the screen filters.
    pub at: Option<Location>,
}

/// .NET `DriveType` names.
pub fn drive_type_name(drive_type: u32) -> &'static str {
    match drive_type {
        DRIVE_FIXED => "로컬 디스크",
        DRIVE_REMOVABLE => "이동식 디스크",
        DRIVE_REMOTE => "네트워크 드라이브",
        DRIVE_CDROM => "DVD 드라이브",
        DRIVE_RAMDISK => "RAM 디스크",
        _ => "드라이브",
    }
}

pub fn drive_label(volume: Option<&str>, root: &Location, drive_type: u32) -> String {
    let shown = root.display().to_display();
    let letter = shown.trim_end_matches('\\');
    match volume.filter(|v| !v.trim().is_empty()) {
        Some(v) => format!("{v} ({letter})"),
        None => format!("{} ({letter})", drive_type_name(drive_type)),
    }
}

/// `\\server` of a mapping's remote name `\\server\share`: the server, not the share.
pub fn server_of_remote(remote: &[u16]) -> Option<Location> {
    Location::parse(remote).ok()?.server()
}

/// In logical drive order. Not ready, unnamed and unreadable volumes take the type name.
/// Network neighbourhood is never scanned: one dead server costs 42 s.
pub fn drives(cancel: &Cancel) -> Result<Vec<Drive>, Halt> {
    cancel.check()?;
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u8 {
        if mask & (1 << i) == 0 {
            continue;
        }
        cancel.check()?;
        let Ok(root) = Location::parse(
            &format!("{}:\\", char::from(b'A' + i))
                .encode_utf16()
                .collect::<Vec<_>>(),
        ) else {
            continue;
        };
        let path = os_path(&root);
        // SAFETY: NUL-terminated root path.
        let drive_type = unsafe { GetDriveTypeW(windows::core::PCWSTR(path.as_ptr())) };
        let volume = quietly(|| volume_name(&path));
        let server = (drive_type == DRIVE_REMOTE)
            .then(|| mapped_server(&root))
            .flatten();
        out.push(Drive {
            label: drive_label(volume.as_deref(), &root, drive_type),
            root,
            server,
        });
    }
    Ok(out)
}

fn volume_name(root: &[u16]) -> Option<String> {
    let mut name = [0u16; 261];
    // SAFETY: NUL-terminated root; the name buffer is MAX_PATH + 1 as documented.
    unsafe {
        GetVolumeInformationW(
            windows::core::PCWSTR(root.as_ptr()),
            Some(&mut name),
            None,
            None,
            None,
            None,
        )
    }
    .ok()?;
    Some(String::from_utf16_lossy(until_nul(&name)))
}

/// A dropped mapping fails here too, and reads as "no server": a dead server in the tree
/// would cost 42 s to expand.
fn mapped_server(root: &Location) -> Option<Location> {
    let local: Vec<u16> = root.display().units()[..2]
        .iter()
        .copied()
        .chain([0])
        .collect();
    let mut remote = [0u16; 260];
    let mut len = remote.len() as u32;
    // SAFETY: NUL-terminated local name; `len` is the buffer's length in characters.
    let r = unsafe {
        WNetGetConnectionW(
            windows::core::PCWSTR(local.as_ptr()),
            Some(windows::core::PWSTR(remote.as_mut_ptr())),
            &mut len,
        )
    };
    if r.0 != 0 {
        return None;
    }
    server_of_remote(until_nul(&remote))
}

/// What `GetDiskFreeSpaceExW` is asked about: .NET `Path.GetPathRoot` (`C:\`, `\\server\share`)
/// with a trailing separator, without which a share root does not name the share.
pub fn space_root(at: &Location) -> Vec<u16> {
    let shown = at.display();
    let units = shown.units();
    let backslash = u16::from(b'\\');
    let end = if at.is_network() {
        let mut seps = units
            .iter()
            .enumerate()
            .skip(2)
            .filter(|&(_, &u)| u == backslash);
        seps.nth(1).map_or(units.len(), |(i, _)| i)
    } else {
        3
    };
    let mut root = units[..end].to_vec();
    if root.last() != Some(&backslash) {
        root.push(backslash);
    }
    root
}

/// `(free to the caller, total)` bytes; `None` when unknown, which is not `(0, 0)`: zero
/// would say the disk is full. Started OS calls cannot be interrupted.
pub fn free_space(at: &Location, cancel: &Cancel) -> Result<Option<(u64, u64)>, Halt> {
    cancel.check()?;
    let mut root = space_root(at);
    root.push(0);
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: NUL-terminated root; both out-pointers are valid locals.
    let ok = quietly(|| unsafe {
        GetDiskFreeSpaceExW(
            windows::core::PCWSTR(root.as_ptr()),
            Some(&mut free),
            Some(&mut total),
            None,
        )
    })
    .is_ok();
    cancel.check()?;
    Ok(ok.then_some((free, total)))
}

/// The profile folder alone, the fallback a pane opens with nothing remembered. Asked on
/// the UI thread before the window exists, so it is one folder and not the five of
/// `known_folders`, and the disk is not asked whether it is there.
pub fn profile() -> Option<Location> {
    known_folder_unverified(&FOLDERID_Profile)
}

/// Always five, in menu order. A folder that is unset or does not parse keeps its slot.
pub fn known_folders(cancel: &Cancel) -> Result<Vec<KnownFolder>, Halt> {
    cancel.check()?;
    let table = [
        (KnownKind::Home, "홈", FOLDERID_Profile),
        // The file-system folder, not the virtual shell Desktop.
        (KnownKind::Desktop, "바탕화면", FOLDERID_Desktop),
        (KnownKind::Documents, "문서", FOLDERID_Documents),
        (KnownKind::Downloads, "다운로드", FOLDERID_Downloads),
        (KnownKind::Pictures, "사진", FOLDERID_Pictures),
    ];
    let out = table
        .iter()
        .map(|(kind, label, id)| KnownFolder {
            kind: *kind,
            label,
            at: known_folder(id),
        })
        .collect();
    cancel.check()?;
    Ok(out)
}

/// Runs `f` with critical-error dialogs off for this thread, as .NET's `DriveInfo` does:
/// an empty card reader would otherwise pop a "no disk" box.
fn quietly<T>(f: impl FnOnce() -> T) -> T {
    let mut old = THREAD_ERROR_MODE::default();
    // SAFETY: sets and restores this thread's own error mode.
    let set = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, Some(&mut old)) }.is_ok();
    let out = f();
    if set {
        // SAFETY: as above.
        let _ = unsafe { SetThreadErrorMode(old, None) };
    }
    out
}
