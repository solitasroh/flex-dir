//! Places registered with "Add a network location". Spec 02 §13.
//!
//! Windows stores each as a folder named by the user holding one `target.lnk`, under
//! `%APPDATA%\Microsoft\Windows\Network Shortcuts`. No drive letter and no WNet session is
//! made, so the drive list never shows them. Nothing checks that a place is alive: one dead
//! server would hold the tree for tens of seconds.
use std::cmp::Ordering;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
use windows::Win32::System::Com::{
    CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::UI::Shell::{FOLDERID_RoamingAppData, IShellLinkW, ShellLink, SLGP_RAWPATH};

use flexdir_core::location::Location;
use flexdir_core::sort::natural_cmp;
use flexdir_core::text::{Name, WStr};

use crate::com::require_sta;
use crate::{known_folder, os_path, std_path, until_nul, Cancel, Halt};

const LINK: &str = "target.lnk";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetworkPlace {
    pub at: Location,
    /// The folder's name: what the user called it, not derived from the path (a deep
    /// `\\server\share\a\b\c` is called `dev-server`).
    pub label: String,
}

/// (label, shortcut target) pairs as places: a target that is missing, blank or not a
/// location (a shell namespace item) is left out. In the list's natural order by label.
pub fn places(found: Vec<(String, Option<Vec<u16>>)>) -> Vec<NetworkPlace> {
    let mut out: Vec<NetworkPlace> = found
        .into_iter()
        .filter_map(|(label, target)| {
            let at = Location::parse(&target?).ok()?;
            Some(NetworkPlace { at, label })
        })
        .collect();
    out.sort_by(|a, b| by_label(&a.label, &b.label));
    out
}

fn by_label(a: &str, b: &str) -> Ordering {
    natural_cmp(&Name::new(WStr::from(a)), &Name::new(WStr::from(b)))
}

/// The places under the current user's Network Shortcuts folder. Must be called on an STA.
pub fn network_places(cancel: &Cancel) -> Result<Vec<NetworkPlace>, Halt> {
    cancel.check()?;
    require_sta()?;
    let root = known_folder(&FOLDERID_RoamingAppData).and_then(|appdata| {
        ["Microsoft", "Windows", "Network Shortcuts"]
            .iter()
            .try_fold(appdata, |at, part| at.child(WStr::from(*part).units()).ok())
    });
    match root {
        Some(root) => places_in(&root, cancel),
        None => Ok(Vec::new()),
    }
}

/// The places under `root`, read the wizard's way only: a subfolder with a `target.lnk`. A
/// missing or unreadable root is no places, not an error. Must be called on an STA.
pub fn places_in(root: &Location, cancel: &Cancel) -> Result<Vec<NetworkPlace>, Halt> {
    cancel.check()?;
    require_sta()?;
    let Ok(entries) = std::fs::read_dir(std_path(root)) else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        cancel.check()?;
        if !entry.path().is_dir() {
            continue;
        }
        let link = entry.path().join(LINK);
        if !link.is_file() {
            continue;
        }
        let label = entry.file_name().to_string_lossy().into_owned();
        let target = Location::parse(&wide(&link))
            .ok()
            .and_then(|l| read_link(&l));
        found.push((label, target));
    }
    cancel.check()?;
    Ok(places(found))
}

fn wide(p: &std::path::Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().collect()
}

/// The stored target string of a shortcut, or `None` for a broken one. Never `Resolve`: it
/// goes to the network to check the link and spends tens of seconds on one dead server.
fn read_link(link: &Location) -> Option<Vec<u16>> {
    let path = os_path(link);
    // SAFETY: COM calls on an STA; the interfaces are released by drop; the find data is a
    // real buffer because some implementations refuse NULL.
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = shell.cast().ok()?;
        file.Load(PCWSTR(path.as_ptr()), STGM_READ).ok()?;
        let mut target = [0u16; 260];
        let mut find = WIN32_FIND_DATAW::default();
        shell
            .GetPath(&mut target, &mut find, SLGP_RAWPATH.0 as u32)
            .ok()?;
        let target = until_nul(&target);
        let blank = target
            .iter()
            .all(|&u| char::from_u32(u32::from(u)).is_some_and(char::is_whitespace));
        (!blank).then(|| target.to_vec())
    }
}
