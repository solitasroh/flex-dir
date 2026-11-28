//! The state folder and how its files are written. Spec 02 §19.1, 06 §13.
//!
//! Byte formats are `flexdir_core::persist`; this module only moves bytes.
use windows::Win32::Storage::FileSystem::{
    MoveFileExW, MOVEFILE_COPY_ALLOWED, MOVEFILE_REPLACE_EXISTING,
};
use windows::Win32::UI::Shell::FOLDERID_RoamingAppData;

use flexdir_core::location::Location;

use crate::{code_of, io_failure, known_folder_unverified, located, os_path, std_path, Failure};

/// `%APPDATA%\flex-dir`, read through the known folder as .NET `ApplicationData` does. Not
/// `%LOCALAPPDATA%`: Velopack owns that folder and an update or uninstall may clear it.
/// Asking does not create it, each save does; nor does it look at the disk, since the UI
/// thread asks before the window exists and a roaming folder may be on the network.
pub fn state_dir() -> Option<Location> {
    let roaming = known_folder_unverified(&FOLDERID_RoamingAppData)?;
    roaming
        .child(&"flex-dir".encode_utf16().collect::<Vec<_>>())
        .ok()
}

/// `None` when the file does not exist; any other failure is not "missing".
pub fn read(file: &Location) -> Result<Option<Vec<u8>>, Failure> {
    match std::fs::read(std_path(file)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_failure(&e, file)),
    }
}

/// Writes `<file>.tmp`, then moves it over `<file>`: overwriting in place would leave a
/// half-written file as the only copy after a crash. Creates the folder first.
pub fn replace(file: &Location, bytes: &[u8]) -> Result<(), Failure> {
    let path = std_path(file);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| io_failure(&e, file))?;
    }
    let tmp = sibling(file, ".tmp");
    std::fs::write(std_path(&tmp), bytes).map_err(|e| io_failure(&e, &tmp))?;
    move_over(&tmp, file)
}

/// Moves a corrupt file to `<file>.bak`, over an older one. A failed move leaves the original
/// where it was, which preserves it just as well, so failures are dropped.
pub fn quarantine(file: &Location) {
    let _ = move_over(file, &sibling(file, ".bak"));
}

/// Appends, creating the folder first. Never fails toward the caller: a disk that refuses
/// a log line must not stop the app (spec 01 §16.15).
pub fn append(file: &Location, bytes: &[u8]) {
    use std::io::Write;
    let path = std_path(file);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
    {
        let _ = f.write_all(bytes);
    }
}

fn sibling(file: &Location, suffix: &str) -> Location {
    let mut name = file.name().units().to_vec();
    name.extend(suffix.encode_utf16());
    file.parent()
        .and_then(|dir| dir.child(&name).ok())
        .expect("a state file has a parent folder and a plain name")
}

/// .NET `File.Move(overwrite: true)`.
fn move_over(from: &Location, to: &Location) -> Result<(), Failure> {
    let (src, dst) = (os_path(from), os_path(to));
    // SAFETY: both arguments are NUL-terminated buffers that outlive the call.
    unsafe {
        MoveFileExW(
            windows::core::PCWSTR(src.as_ptr()),
            windows::core::PCWSTR(dst.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_COPY_ALLOWED,
        )
    }
    .map_err(|e| located(from, code_of(&e)))
}
