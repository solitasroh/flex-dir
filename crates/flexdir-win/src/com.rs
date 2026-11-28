//! COM plumbing shared by the shell modules.
use windows::Win32::System::Com::{
    CoGetApartmentType, CoTaskMemFree, APTTYPE, APTTYPEQUALIFIER, APTTYPE_MAINSTA, APTTYPE_STA,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;

use crate::Failure;

/// Spec 02 §1 wording; the same text the STA pool gives a job on a non-STA worker.
const NOT_STA: &str = "shell 워커가 STA 로 초기화되지 않았다. SHGetFileInfo·IFileOperation·IContextMenu 는 STA 를 요구한다.";

/// `Err` unless the calling thread is in a single-threaded apartment. A thread that never
/// initialized COM, or joined the MTA, gets the failure rather than a shell call that may
/// misbehave without telling.
pub(crate) fn require_sta() -> Result<(), Failure> {
    let (mut kind, mut qualifier) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
    // SAFETY: both out-pointers are valid locals.
    let known = unsafe { CoGetApartmentType(&mut kind, &mut qualifier) }.is_ok();
    if known && (kind == APTTYPE_STA || kind == APTTYPE_MAINSTA) {
        Ok(())
    } else {
        Err(Failure::Other(NOT_STA.to_string()))
    }
}

/// A shell-allocated item ID list, freed with `CoTaskMemFree` when dropped.
pub(crate) struct Pidl(pub(crate) *mut ITEMIDLIST);

impl Drop for Pidl {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the shell allocated it with the COM task allocator; freed exactly once.
            unsafe { CoTaskMemFree(Some(self.0 as *const _)) };
        }
    }
}
