//! OLE drag and drop for files: our drop target, and the data object to drag out. Spec 05
//! drag and drop.
//!
//! Both run on the UI thread, which must have called `OleInitialize`: `RegisterDragDrop` and
//! `SHDoDragDrop` need it, and the drag loop is the OS's modal loop there. Only path strings
//! travel; nothing here touches storage. Which effect a key state means, and which folder a
//! point drops into, is the caller's rule: the target reports raw values and takes back a
//! `DropEffect`.
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

use windows::core::Ref;
use windows::Win32::Foundation::{GlobalFree, HWND, POINTL};
use windows::Win32::System::Com::{
    IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, DROPEFFECT,
    DROPEFFECT_COPY, DROPEFFECT_MOVE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, SHCreateDataObject, SHDoDragDrop, HDROP};
use windows_core::implement;

use flexdir_core::location::Location;
use flexdir_core::msg::DropEffect;

use crate::clipboard::{hdrop_bytes, CF_HDROP};
use crate::com::require_sta;
use crate::Failure;

const MK_SHIFT: u32 = 0x4;
const MK_CONTROL: u32 = 0x8;
const MK_ALT: u32 = 0x20;

/// Modifier keys as the drop event carries them. During the drag the OS loop runs, so the
/// app's own keyboard state is stale; with a source in another process, more so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

pub fn keys(state: u32) -> Keys {
    Keys {
        ctrl: state & MK_CONTROL != 0,
        shift: state & MK_SHIFT != 0,
        alt: state & MK_ALT != 0,
    }
}

/// What the target saw. `at` is the screen point in physical pixels. `paths` are the unparsed
/// `CF_HDROP` strings, none when the data carries no files; `DragOver` gets no data, so it
/// repeats what `DragEnter` read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DropEvent {
    Enter {
        paths: Arc<[Vec<u16>]>,
        keys: Keys,
        at: (i32, i32),
    },
    Over {
        paths: Arc<[Vec<u16>]>,
        keys: Keys,
        at: (i32, i32),
    },
    Leave,
    /// Unparsed path strings; the caller skips what does not parse.
    Drop {
        paths: Vec<Vec<u16>>,
        keys: Keys,
        at: (i32, i32),
    },
}

/// The `DROPEFFECT` bits for an effect, or none when the source does not allow it.
pub fn effect_value(effect: DropEffect, allowed: u32) -> u32 {
    let bits = match effect {
        DropEffect::Copy => 1,
        DropEffect::Move => 2,
        DropEffect::Link => 4,
        DropEffect::None => 0,
    };
    if allowed & bits == bits {
        bits
    } else {
        0
    }
}

/// A drop target calling `on` for each event and answering the effect it returns. `on`
/// must return at once: the source's drag loop stays stuck until `Drop` returns.
pub fn drop_target(on: impl Fn(DropEvent) -> DropEffect + 'static) -> IDropTarget {
    Target {
        on: Box::new(on),
        paths: RefCell::new(Arc::from(Vec::new())),
    }
    .into()
}

/// `RegisterDragDrop` for a window of this thread.
pub fn register(hwnd: isize, target: &IDropTarget) -> Result<(), Failure> {
    // SAFETY: the target is a live interface; OLE keeps its own reference.
    unsafe { RegisterDragDrop(HWND(hwnd as *mut _), target) }
        .map_err(|e| Failure::Other(e.message()))
}

pub fn revoke(hwnd: isize) {
    // SAFETY: revoking an unregistered window only fails.
    let _ = unsafe { RevokeDragDrop(HWND(hwnd as *mut _)) };
}

/// The data object to drag `paths` out with: an empty shell data object (so the shell adds
/// its drag image) carrying `CF_HDROP` of the display paths. Built from strings only, no
/// item IDs: parsing those would touch storage on the UI thread. Must be called on an STA.
pub fn data_object(paths: &[Location]) -> Result<IDataObject, Failure> {
    require_sta()?;
    let bytes = hdrop_bytes(paths);
    // SAFETY: the allocation is filled while locked; on success SetData owns it (fRelease).
    unsafe {
        let data: IDataObject =
            SHCreateDataObject(None, None, None).map_err(|e| Failure::Other(e.message()))?;
        let global =
            GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| Failure::Other(e.message()))?;
        let target = GlobalLock(global).cast::<u8>();
        if target.is_null() {
            let _ = GlobalFree(Some(global));
            return Err(Failure::Other("GlobalLock 이 실패했다.".to_string()));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        let _ = GlobalUnlock(global);
        let medium = STGMEDIUM {
            tymed: TYMED_HGLOBAL.0 as u32,
            u: STGMEDIUM_0 { hGlobal: global },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        };
        if let Err(e) = data.SetData(&hdrop_format(), &medium, true) {
            let _ = GlobalFree(Some(global));
            return Err(Failure::Other(e.message()));
        }
        Ok(data)
    }
}

/// Starts the OS drag loop with copy and move allowed and returns the effect performed. Runs
/// a modal loop on the calling (UI) thread until the user lets go.
pub fn drag_out(paths: &[Location]) -> Result<DropEffect, Failure> {
    let data = data_object(paths)?;
    // SAFETY: the data object is alive for the call; no drop source of our own.
    let done = unsafe { SHDoDragDrop(None, &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE) }
        .map_err(|e| Failure::Other(e.message()))?;
    Ok(match done.0 & 7 {
        1 => DropEffect::Copy,
        2 => DropEffect::Move,
        4 => DropEffect::Link,
        _ => DropEffect::None,
    })
}

/// The `CF_HDROP` paths of a data object, empty when it has none.
pub fn dropped_paths(data: &IDataObject) -> Vec<Vec<u16>> {
    // SAFETY: the medium is released after reading; DragQueryFileW is asked for each length
    // first, so no path is cut at a fixed buffer.
    unsafe {
        let Ok(mut medium) = data.GetData(&hdrop_format()) else {
            return Vec::new();
        };
        let drop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        let paths = (0..count)
            .map(|i| {
                let len = DragQueryFileW(drop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                let n = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
                buf.truncate(n);
                buf
            })
            .filter(|p| !p.is_empty())
            .collect();
        ReleaseStgMedium(&mut medium);
        paths
    }
}

fn hdrop_format() -> FORMATETC {
    FORMATETC {
        cfFormat: CF_HDROP as u16,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn has_files(data: &IDataObject) -> bool {
    // S_FALSE ("not available") is a success code, so only S_OK counts.
    // SAFETY: a query only.
    unsafe { data.QueryGetData(&hdrop_format()) }.0 == 0
}

#[implement(IDropTarget)]
struct Target {
    on: Box<dyn Fn(DropEvent) -> DropEffect>,
    paths: RefCell<Arc<[Vec<u16>]>>,
}

impl Target {
    /// Runs the handler and writes its effect; a panic must not unwind into OLE, and counts
    /// as "no drop".
    fn answer(&self, event: DropEvent, effect: *mut DROPEFFECT) {
        let chosen =
            catch_unwind(AssertUnwindSafe(|| (self.on)(event))).unwrap_or(DropEffect::None);
        if !effect.is_null() {
            // SAFETY: OLE passes a valid in-out pointer holding the allowed effects.
            unsafe { *effect = DROPEFFECT(effect_value(chosen, (*effect).0)) };
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let paths: Arc<[Vec<u16>]> = match data.as_ref() {
            Some(data) if has_files(data) => dropped_paths(data).into(),
            _ => Arc::from(Vec::new()),
        };
        *self.paths.borrow_mut() = paths.clone();
        self.answer(
            DropEvent::Enter {
                paths,
                keys: keys(state.0),
                at: (pt.x, pt.y),
            },
            effect,
        );
        Ok(())
    }

    fn DragOver(
        &self,
        state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let event = DropEvent::Over {
            paths: self.paths.borrow().clone(),
            keys: keys(state.0),
            at: (pt.x, pt.y),
        };
        self.answer(event, effect);
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        *self.paths.borrow_mut() = Arc::from(Vec::new());
        let _ = catch_unwind(AssertUnwindSafe(|| (self.on)(DropEvent::Leave)));
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        state: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        *self.paths.borrow_mut() = Arc::from(Vec::new());
        let paths = data.as_ref().map(dropped_paths).unwrap_or_default();
        self.answer(
            DropEvent::Drop {
                paths,
                keys: keys(state.0),
                at: (pt.x, pt.y),
            },
            effect,
        );
        Ok(())
    }
}
