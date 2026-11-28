//! Copy, cut and paste in Explorer's own formats. Spec 02 §8.
//!
//! No format of our own: `CF_HDROP` carries the paths and `Preferred DropEffect` says copy or
//! cut, so Explorer and this app paste each other's items. The Win32 clipboard, not OLE's:
//! the system owns what is set and it outlives the process. The byte layouts and read rules
//! are pure functions; only `set` and `get` open the clipboard.
use std::sync::OnceLock;
use std::time::Duration;

use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};

use flexdir_core::location::Location;

use crate::com::require_sta;
use crate::{Cancel, Halt};

pub const CF_HDROP: u32 = 15;
const DROPFILES_SIZE: usize = 20;
const DROPEFFECT_COPY: u32 = 1;
const DROPEFFECT_MOVE: u32 = 2;
const OPEN_TRIES: u32 = 5;
const OPEN_WAIT: Duration = Duration::from_millis(20);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paste {
    pub paths: Vec<Location>,
    pub cut: bool,
}

/// `RegisterClipboardFormatW("Preferred DropEffect")`, asked once. A value under 0xC000 means
/// registration failed and the cut mark would be lost.
pub fn preferred_drop_effect() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    // SAFETY: constant NUL-terminated name.
    *ID.get_or_init(|| unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) })
}

/// `DROPFILES` with `fWide` set (an ANSI reader would break Korean paths), then each display
/// path NUL-terminated and one more NUL. The shell parser does not know `\\?\`.
pub fn hdrop_bytes(paths: &[Location]) -> Vec<u8> {
    let mut b = Vec::with_capacity(DROPFILES_SIZE);
    for field in [DROPFILES_SIZE as u32, 0, 0, 0, 1] {
        b.extend(field.to_le_bytes());
    }
    for p in paths {
        b.extend(p.display().units().iter().flat_map(|u| u.to_le_bytes()));
        b.extend([0, 0]);
    }
    b.extend([0, 0]);
    b
}

/// The path strings in `CF_HDROP` bytes. Never panics: anything malformed is an empty list,
/// and an ANSI list is empty rather than decoded with a guessed code page.
pub fn hdrop_strings(bytes: &[u8]) -> Vec<Vec<u16>> {
    if bytes.len() <= DROPFILES_SIZE {
        return Vec::new();
    }
    let field = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let (start, wide) = (field(0) as usize, field(16) != 0);
    if !wide || start < DROPFILES_SIZE || start >= bytes.len() {
        return Vec::new();
    }
    let units: Vec<u16> = bytes[start..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .collect();
    units
        .split(|&u| u == 0)
        .filter(|s| !s.is_empty())
        .map(<[u16]>::to_vec)
        .collect()
}

pub fn effect_bytes(cut: bool) -> [u8; 4] {
    if cut {
        DROPEFFECT_MOVE
    } else {
        DROPEFFECT_COPY
    }
    .to_le_bytes()
}

/// What the clipboard's two formats mean together. Without the effect, or with fewer than
/// four bytes of it, it is a copy: reading a move by mistake would make someone's files vanish.
/// A path that does not parse is skipped alone.
pub fn paste(hdrop: Option<&[u8]>, effect: Option<&[u8]>) -> Paste {
    let Some(hdrop) = hdrop else {
        return Paste::default();
    };
    let cut = effect
        .and_then(|e| e.get(..4))
        .is_some_and(|e| u32::from_le_bytes([e[0], e[1], e[2], e[3]]) & DROPEFFECT_MOVE != 0);
    Paste {
        paths: hdrop_strings(hdrop)
            .iter()
            .filter_map(|s| Location::parse(s).ok())
            .collect(),
        cut,
    }
}

/// What `set` writes, in order. None for no items: the clipboard is left alone so what another
/// app copied survives.
pub fn formats(paths: &[Location], cut: bool) -> Vec<(u32, Vec<u8>)> {
    if paths.is_empty() {
        return Vec::new();
    }
    vec![
        (CF_HDROP, hdrop_bytes(paths)),
        (preferred_drop_effect(), effect_bytes(cut).to_vec()),
    ]
}

/// One process holds the clipboard at a time and others fail at once, so a few tries with a
/// wait after each failure; waiting forever would freeze the caller that long.
pub fn open_retrying(open: &mut dyn FnMut() -> bool, sleep: &mut dyn FnMut(Duration)) -> bool {
    for _ in 0..OPEN_TRIES {
        if open() {
            return true;
        }
        sleep(OPEN_WAIT);
    }
    false
}

fn open() -> bool {
    open_retrying(
        // SAFETY: no owner window, as the C# app opened it.
        &mut || unsafe { OpenClipboard(None) }.is_ok(),
        &mut std::thread::sleep,
    )
}

/// Puts `paths` on the clipboard as a copy or a cut. Must be called on an STA (the clipboard
/// worker). Gives up quietly when another app keeps the clipboard: one Ctrl+C must not
/// bring the window down.
pub fn set(paths: &[Location], cut: bool, cancel: &Cancel) -> Result<(), Halt> {
    cancel.check()?;
    require_sta()?;
    let blobs = formats(paths, cut);
    if blobs.is_empty() || !open() {
        return Ok(());
    }
    // SAFETY: the clipboard is open on this thread until the CloseClipboard below.
    unsafe {
        if EmptyClipboard().is_ok() {
            for (format, bytes) in &blobs {
                if !put(*format, bytes) {
                    break;
                }
            }
        }
        let _ = CloseClipboard();
    }
    Ok(())
}

/// # Safety
/// The clipboard must be open on this thread.
unsafe fn put(format: u32, bytes: &[u8]) -> bool {
    let Ok(global) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }) else {
        return false;
    };
    let target = unsafe { GlobalLock(global) }.cast::<u8>();
    if target.is_null() {
        let _ = unsafe { GlobalFree(Some(global)) };
        return false;
    }
    // SAFETY: the allocation is `bytes.len()` long and locked.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        let _ = GlobalUnlock(global);
    }
    // Ownership passes to the system only on success.
    if unsafe { SetClipboardData(format, Some(HANDLE(global.0))) }.is_err() {
        let _ = unsafe { GlobalFree(Some(global)) };
        return false;
    }
    true
}

/// The items to paste and whether they were cut. Must be called on an STA. Never fails toward
/// the caller: an empty or busy clipboard is an empty copy. Each format is opened and closed on
/// its own, so another app's change in between can mix two contents.
pub fn get(cancel: &Cancel) -> Result<Paste, Halt> {
    cancel.check()?;
    require_sta()?;
    let hdrop = read(CF_HDROP);
    let effect = hdrop
        .is_some()
        .then(|| read(preferred_drop_effect()))
        .flatten();
    cancel.check()?;
    Ok(paste(hdrop.as_deref(), effect.as_deref()))
}

fn read(format: u32) -> Option<Vec<u8>> {
    // Not opened for a missing format: while it is open, other apps are locked out.
    // SAFETY: no pointers involved.
    if unsafe { IsClipboardFormatAvailable(format) }.is_err() || !open() {
        return None;
    }
    // SAFETY: the clipboard is open on this thread until CloseClipboard; the handle is the
    // clipboard's and is not freed here.
    unsafe {
        let bytes = GetClipboardData(format).ok().and_then(|h| {
            let global = HGLOBAL(h.0);
            let size = GlobalSize(global);
            if size == 0 {
                return None;
            }
            let source = GlobalLock(global).cast::<u8>();
            if source.is_null() {
                return None;
            }
            let copy = std::slice::from_raw_parts(source, size).to_vec();
            let _ = GlobalUnlock(global);
            Some(copy)
        });
        let _ = CloseClipboard();
        bytes
    }
}
