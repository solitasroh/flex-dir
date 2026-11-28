//! Whether the OS apps theme is dark. Spec 02 §17.
//!
//! Not cached: the screen asks again on every `WM_SETTINGCHANGE`. Runs on the worker pool.
use windows::core::w;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, REG_DWORD, REG_VALUE_TYPE, RRF_RT_ANY,
};

use crate::{Cancel, Halt};

/// What reading `AppsUseLightTheme` gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    Dword(u32),
    /// Present but not a DWORD (a string, a QWORD).
    Other,
    Missing,
    /// Security, permission or IO error.
    Unreadable,
}

/// Only an explicit 0 is dark; everything else is Windows' default, light.
pub fn is_dark(read: Read) -> bool {
    read == Read::Dword(0)
}

pub fn os_is_dark(cancel: &Cancel) -> Result<bool, Halt> {
    cancel.check()?;
    let dark = is_dark(read_value());
    cancel.check()?;
    Ok(dark)
}

fn read_value() -> Read {
    let mut kind = REG_VALUE_TYPE::default();
    let mut data = [0u8; 8];
    let mut size = data.len() as u32;
    // SAFETY: constant NUL-terminated names; `data` holds `size` bytes.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_ANY,
            Some(&mut kind),
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    match r {
        ERROR_SUCCESS if kind == REG_DWORD && size == 4 => {
            Read::Dword(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
        }
        ERROR_SUCCESS | ERROR_MORE_DATA => Read::Other,
        ERROR_FILE_NOT_FOUND => Read::Missing,
        _ => Read::Unreadable,
    }
}
