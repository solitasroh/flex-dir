//! The WSL distributions for the tree's `Linux` group. Spec 04 §8.2.
//!
//! `\\wsl.localhost` itself cannot be listed, so the names come from the registry, where WSL
//! keeps one subkey per distribution. Only the registry is read: nothing under
//! `\\wsl.localhost` is touched, so asking does not start WSL. Runs on the worker pool.
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    RRF_RT_REG_SZ,
};

use flexdir_core::location::Location;
use flexdir_core::sort::natural_cmp;
use flexdir_core::text::{Name, WStr};

use crate::{until_nul, Cancel, Halt};

/// Each name as its share, labelled with the name, in natural order. A name that cannot be
/// one share (blank, or holding a separator) is left out, and so is a repeat.
pub fn distros(names: Vec<String>) -> Vec<(String, Location)> {
    let mut found: Vec<(String, Location)> = names
        .into_iter()
        .filter(|name| !name.trim().is_empty() && !name.contains(['\\', '/']))
        .filter_map(|name| {
            let share: Vec<u16> = format!(r"\\wsl.localhost\{name}").encode_utf16().collect();
            let at = Location::parse(&share).ok()?;
            Some((name, at))
        })
        .collect();
    let key = |label: &str| Name::new(WStr::from(label));
    found.sort_by(|a, b| natural_cmp(&key(&a.0), &key(&b.0)));
    found.dedup_by(|a, b| a.1.folder_key() == b.1.folder_key());
    found
}

/// The distributions the current user has. A missing key or a failed read is none.
pub fn wsl_distros(cancel: &Cancel) -> Result<Vec<(String, Location)>, Halt> {
    cancel.check()?;
    let found = distros(registered_names());
    cancel.check()?;
    Ok(found)
}

fn registered_names() -> Vec<String> {
    let mut lxss = HKEY::default();
    // SAFETY: constant NUL-terminated name; `lxss` is closed below when it was opened.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Lxss"),
            None,
            KEY_READ,
            &mut lxss,
        )
    };
    if opened != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut names = Vec::new();
    for index in 0.. {
        let mut sub = [0u16; 256];
        let mut len = sub.len() as u32;
        // SAFETY: `sub` holds `len` characters; the key is open.
        let r = unsafe {
            RegEnumKeyExW(
                lxss,
                index,
                Some(PWSTR(sub.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if r != ERROR_SUCCESS {
            break;
        }
        let sub: Vec<u16> = sub[..len as usize].iter().copied().chain([0]).collect();
        if let Some(name) = distribution_name(lxss, &sub) {
            names.push(name);
        }
    }
    // SAFETY: opened above.
    let _ = unsafe { RegCloseKey(lxss) };
    names
}

fn distribution_name(lxss: HKEY, sub: &[u16]) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: `sub` is NUL-terminated; `buf` holds `size` bytes.
    let r = unsafe {
        RegGetValueW(
            lxss,
            PCWSTR(sub.as_ptr()),
            w!("DistributionName"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(until_nul(&buf)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(name: &str) -> Location {
        let path: Vec<u16> = format!(r"\\wsl.localhost\{name}").encode_utf16().collect();
        Location::parse(&path).expect("a share")
    }

    #[test]
    fn each_name_is_its_share_in_natural_order_without_blanks_separators_or_repeats() {
        let names = ["Ubuntu-26.04", "", "a\\b", "Debian", "debian", "  "];
        let found = distros(names.iter().map(|n| n.to_string()).collect());
        let labels: Vec<&str> = found.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(labels, ["Debian", "Ubuntu-26.04"]);
        assert_eq!(found[1].1, share("Ubuntu-26.04"));
        assert_eq!(
            found[1].1.display().to_display(),
            r"\\wsl.localhost\Ubuntu-26.04"
        );
    }
}
