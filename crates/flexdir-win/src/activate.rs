//! Opening a non-folder item with its associated program (double click, Enter). Spec 02 §10.
//!
//! Folders never come here: the shell would open a new Explorer window for them. Cloud
//! placeholders do: the download is what the user asked for.
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
};

use flexdir_core::location::Location;

use crate::com::require_sta;
use crate::{code_of, located, os_path, Cancel, Failure, Halt};

const ERROR_NO_ASSOCIATION: u32 = 1155;
const ERROR_CANCELLED: u32 = 1223;
const SW_SHOWNORMAL: i32 = 1;

/// Must be called on an STA: `SEE_MASK_INVOKEIDLIST` goes through the item's `IContextMenu`.
/// Returns once the program is started; it does not wait for it.
pub fn activate(item: &Location, cancel: &Cancel) -> Result<(), Halt> {
    activate_with(item, cancel, &mut |info| {
        // SAFETY: `info` and the strings it points to live for the call.
        unsafe { ShellExecuteExW(info) }.map_err(|e| code_of(&e))
    })
}

/// `activate` with the shell call passed in; `shell` answers the failure's Win32 code.
pub fn activate_with(
    item: &Location,
    cancel: &Cancel,
    shell: &mut dyn FnMut(&mut SHELLEXECUTEINFOW) -> Result<(), u32>,
) -> Result<(), Halt> {
    cancel.check()?;
    require_sta()?;
    let file = os_path(item);
    let directory = item.parent().map(|p| os_path(&p));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // NOASYNC: DDE programs (Office) finish their conversation before the worker moves on;
        // the worker pumps no messages. No FLAG_NO_UI: without an association the shell
        // shows "Open with" instead of failing silently with 1155.
        fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC,
        lpFile: PCWSTR(file.as_ptr()),
        // Without it the program inherits this resident process's unrelated directory.
        lpDirectory: directory
            .as_ref()
            .map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    outcome(shell(&mut info).err(), item).map_err(Halt::Failed)
}

/// A failure's code (`None` = success) as this port reports it, located at the item.
pub fn outcome(code: Option<u32>, item: &Location) -> Result<(), Failure> {
    match code {
        None | Some(ERROR_NO_ASSOCIATION | ERROR_CANCELLED) => Ok(()),
        Some(code) => Err(located(item, code)),
    }
}
