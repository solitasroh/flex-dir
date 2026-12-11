//! Copy, move, recycle, rename and new folder through `IFileOperation`. Spec 02 §9.
//!
//! Progress, conflict and error dialogs are the shell's own: no flag here turns them off, and
//! the list is not edited from the result (the folder watch does that). A delete goes to the
//! Recycle Bin; only `FileOp::Delete` (Shift+Delete) goes past it, and the shell asks first.
use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};

use windows::core::{Ref, HRESULT, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, FILEOPERATION_FLAGS, SIGDN_FILESYSPATH,
};
use windows_core::{implement, ComObject};

use flexdir_core::effect::FileOp;
use flexdir_core::error::name_error;
use flexdir_core::location::Location;

use crate::com::require_sta;
use crate::{located, os_path, win32_code, Cancel, Failure, Halt};

const FOF_RENAMEONCOLLISION: u32 = 0x8;
const FOF_ALLOWUNDO: u32 = 0x40;
const FOFX_RECYCLEONDELETE: u32 = 0x80000;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const E_UNEXPECTED: i32 = 0x8000_FFFFu32 as i32;
/// HRESULT_FROM_WIN32(ERROR_CANCELLED) and COPYENGINE_E_USER_CANCELLED.
const USER_CANCELLED: [i32; 2] = [0x8007_04C7u32 as i32, 0x8027_0000u32 as i32];

/// Operation flags. Recycling is forced with `FOFX_RECYCLEONDELETE`: `FOF_ALLOWUNDO` alone is
/// silently turned into a permanent delete once the drive's Recycle Bin quota is exceeded.
/// Nothing else gets `FOF_ALLOWUNDO`: the app has no undo, and Explorer's Ctrl+Z would undo
/// what we did. A copy into the folder it came from is renamed on collision, as Explorer's
/// paste does; anywhere else a collision is the shell's dialog.
pub fn flags(op: &FileOp) -> u32 {
    match op {
        FileOp::Copy { sources, dest } => {
            let here = |s: &Location| {
                s.parent()
                    .is_some_and(|p| p.folder_key() == dest.folder_key())
            };
            if sources.iter().any(here) {
                FOF_RENAMEONCOLLISION
            } else {
                0
            }
        }
        FileOp::Move { .. } | FileOp::Rename { .. } => 0,
        FileOp::Recycle(_) => FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE,
        FileOp::Delete(_) => 0,
        FileOp::NewFolder { .. } => FOF_RENAMEONCOLLISION,
    }
}

/// The location a failure is reported against: where writing usually fails. `None` only for
/// an empty recycle list, which never reaches the shell.
pub fn blame(op: &FileOp) -> Option<Location> {
    match op {
        FileOp::Copy { dest, .. } | FileOp::Move { dest, .. } => Some(dest.clone()),
        FileOp::Recycle(items) | FileOp::Delete(items) => items.first().cloned(),
        FileOp::Rename { item, .. } => Some(item.clone()),
        FileOp::NewFolder { parent, .. } => Some(parent.clone()),
    }
}

/// A cancel in the shell's own dialog is the user's choice, not a failure.
pub fn outcome(hr: i32, blamed: &Location) -> Result<(), Failure> {
    if hr >= 0 || USER_CANCELLED.contains(&hr) {
        Ok(())
    } else {
        Err(located(blamed, win32_code(hr)))
    }
}

/// What a new folder came to. The shell's report wins; without one, the item's own code
/// comes first because `PerformOperations` can say S_OK for a failed item. A user cancel
/// answers the requested path although nothing was made (spec 02 uncertain 11).
pub fn new_folder_result(
    reported: Option<Location>,
    hr_new: i32,
    performed: i32,
    requested: &Location,
    parent: &Location,
) -> Result<Location, Failure> {
    if let Some(made) = reported {
        return Ok(made);
    }
    let hr = if hr_new < 0 {
        hr_new
    } else if performed < 0 {
        performed
    } else {
        E_UNEXPECTED
    };
    outcome(hr, parent).map(|()| requested.clone())
}

/// Runs one operation with every item in it, so the shell shows one dialog, not one per item.
/// Must be called on an STA. `owner` is the dialogs' parent window (0 for none: they then get
/// their own taskbar button). Answers the made location for a new folder, `None` otherwise.
/// A cancel is seen only before the shell is called; after that its dialog's own button is
/// the only way.
pub fn file_op(op: &FileOp, owner: isize, cancel: &Cancel) -> Result<Option<Location>, Halt> {
    cancel.check()?;
    let Some(blamed) = blame(op) else {
        return Ok(None);
    };
    if matches!(op, FileOp::Copy { sources, .. } | FileOp::Move { sources, .. } if sources.is_empty())
    {
        // An empty progress dialog would flash.
        return Ok(None);
    }
    let requested = match op {
        // A separator would make the shell move the item into another folder instead.
        FileOp::Rename { item, new_name } => {
            child(item, new_name)?;
            None
        }
        FileOp::NewFolder { parent, name } => Some(child(parent, name)?),
        _ => None,
    };
    require_sta()?;
    let (hr, made) = perform(op, flags(op), owner);
    match requested {
        Some(requested) => {
            let (reported, hr_new) = made.unwrap_or((None, 0));
            new_folder_result(reported, hr_new, hr, &requested, &blamed)
                .map(Some)
                .map_err(Halt::Failed)
        }
        None => outcome(hr, &blamed).map(|()| None).map_err(Halt::Failed),
    }
}

fn child(at: &Location, name: &[u16]) -> Result<Location, Failure> {
    at.child(name)
        .map_err(|e| Failure::Other(name_error(e, &String::from_utf16_lossy(name))))
}

fn code(r: windows::core::Result<()>) -> i32 {
    r.map_or_else(|e| e.code().0, |()| 0)
}

/// `(HRESULT, (reported location, hrNew))`; the second part only for a new folder. COM objects
/// are made and released here.
fn perform(op: &FileOp, flags: u32, owner: isize) -> (i32, Option<(Option<Location>, i32)>) {
    // SAFETY: COM calls on an STA thread; every interface is released by drop.
    unsafe {
        let shell: IFileOperation =
            match CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER) {
                Ok(s) => s,
                Err(e) => return (e.code().0, None),
            };
        if let Err(e) = shell.SetOperationFlags(FILEOPERATION_FLAGS(flags)) {
            return (e.code().0, None);
        }
        // Only the dialogs' parent; the operation does not depend on it.
        let _ = shell.SetOwnerWindow(HWND(owner as *mut _));
        let queued = match op {
            FileOp::Copy { sources, dest } | FileOp::Move { sources, dest } => {
                let copy = matches!(op, FileOp::Copy { .. });
                open(dest).and_then(|to| {
                    sources.iter().try_for_each(|s| {
                        let item = open(s)?;
                        let r = if copy {
                            shell.CopyItem(&item, &to, PCWSTR::null(), None)
                        } else {
                            shell.MoveItem(&item, &to, PCWSTR::null(), None)
                        };
                        r.map_err(|e| e.code().0)
                    })
                })
            }
            FileOp::Recycle(items) | FileOp::Delete(items) => items.iter().try_for_each(|i| {
                let item = open(i)?;
                shell.DeleteItem(&item, None).map_err(|e| e.code().0)
            }),
            FileOp::Rename { item, new_name } => open(item).and_then(|item| {
                let name: Vec<u16> = new_name.iter().copied().chain([0]).collect();
                shell
                    .RenameItem(&item, PCWSTR(name.as_ptr()), None)
                    .map_err(|e| e.code().0)
            }),
            FileOp::NewFolder { parent, name } => {
                let sink = ComObject::new(NewItemSink {
                    hr: Cell::new(0),
                    made: RefCell::new(None),
                });
                let queued = open(parent).and_then(|parent| {
                    let name: Vec<u16> = name.iter().copied().chain([0]).collect();
                    let sink: IFileOperationProgressSink = sink.to_interface();
                    shell
                        .NewItem(
                            &parent,
                            FILE_ATTRIBUTE_DIRECTORY,
                            PCWSTR(name.as_ptr()),
                            PCWSTR::null(),
                            &sink,
                        )
                        .map_err(|e| e.code().0)
                });
                if let Err(hr) = queued {
                    return (hr, None);
                }
                let performed = code(shell.PerformOperations());
                let made = sink.made.borrow_mut().take();
                return (performed, Some((made, sink.hr.get())));
            }
        };
        match queued {
            // Failures to open an item come back here, before any dialog could show.
            Err(hr) => (hr, None),
            Ok(()) => (code(shell.PerformOperations()), None),
        }
    }
}

fn open(at: &Location) -> Result<IShellItem, i32> {
    let path = os_path(at);
    // SAFETY: NUL-terminated display path; no bind context.
    unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None) }.map_err(|e| {
        let hr = e.code().0;
        if hr == 0 {
            E_UNEXPECTED
        } else {
            hr
        }
    })
}

/// The shell calls us: every method must exist in vtable order and answer S_OK. Only
/// `PostNewItem` works, asking the new item for its path; `pszNewName` may be the requested
/// name rather than the one made after a collision.
#[implement(IFileOperationProgressSink)]
struct NewItemSink {
    hr: Cell<i32>,
    made: RefCell<Option<Location>>,
}

impl IFileOperationProgressSink_Impl for NewItemSink_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        hrnew: HRESULT,
        item: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        // A panic must not cross into the shell.
        let _ = catch_unwind(AssertUnwindSafe(|| {
            self.hr.set(hrnew.0);
            let Some(item) = item.as_ref() else {
                return;
            };
            // SAFETY: the shell's string is copied, then freed with the COM allocator.
            let path = unsafe {
                let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH) else {
                    return;
                };
                let units = p.as_wide().to_vec();
                CoTaskMemFree(Some(p.0 as *const _));
                units
            };
            *self.made.borrow_mut() = Location::parse(&path).ok();
        }));
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}
