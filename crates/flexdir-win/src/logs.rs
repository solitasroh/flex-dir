//! Writing `error.log` (spec 06 §11.5) and `perf.log` (06 §12.1) into the state folder.
//!
//! Lines come formatted from `flexdir_core::persist`. Neither writer fails toward its caller:
//! a log that throws inside the crash handler kills the process it meant to save.
use std::sync::Mutex;

use flexdir_core::location::Location;

use crate::files;

pub const ERROR_LOG: &str = "error.log";
pub const PERF_LOG: &str = "perf.log";

/// Appends one entry before returning: on a fatal crash the process ends right after, and an
/// asynchronous write would lose exactly that entry.
pub fn error(state_dir: &Location, entry: &str) {
    if let Some(file) = in_dir(state_dir, ERROR_LOG) {
        files::append(&file, entry.as_bytes());
    }
}

/// Appends one line, one writer at a time in this process. In C# overlapping writers hit a
/// sharing violation the catch swallowed, so lines vanished; the gate keeps lines whole.
pub fn perf(state_dir: &Location, line: &str) {
    static GATE: Mutex<()> = Mutex::new(());
    let _gate = GATE.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(file) = in_dir(state_dir, PERF_LOG) {
        files::append(&file, line.as_bytes());
    }
}

fn in_dir(dir: &Location, name: &str) -> Option<Location> {
    dir.child(&name.encode_utf16().collect::<Vec<_>>()).ok()
}
