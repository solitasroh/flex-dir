//! The shares of `\\server`. Spec 02 §3.3.
//!
//! `WNet*` is the path `net view \\server` takes. `NetShareEnum` is not used: it calls
//! RPC over the LANMAN pipe, which current NAS and SMB2-only hosts refuse while still
//! serving files.
use windows::core::PWSTR;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WNet::{
    WNetCloseEnum, WNetEnumResourceW, WNetOpenEnumW, NETRESOURCEW, RESOURCETYPE_DISK,
    RESOURCEUSAGE_CONTAINER, RESOURCEUSAGE_NONE, RESOURCE_GLOBALNET,
};

use flexdir_core::error::classify_share_list;
use flexdir_core::item::Flags;
use flexdir_core::location::Location;
use flexdir_core::text::WStr;

use super::Found;
use crate::{os_path, Failure, Halt};

const RESOURCEDISPLAYTYPE_SERVER: u32 = 2;
const FIRST_BUFFER: usize = 16 * 1024;
const ERROR_MORE_DATA: u32 = 234;
const ERROR_NO_MORE_ITEMS: u32 = 259;

/// The share name of `\\server\share`: what follows the last `\`. Empty names and `$` admin
/// shares are dropped, as Explorer does.
pub fn share_name(remote: &[u16]) -> Option<WStr> {
    let start = remote
        .iter()
        .rposition(|&u| u == u16::from(b'\\'))
        .map_or(0, |i| i + 1);
    let name = &remote[start..];
    match name.last() {
        None => None,
        Some(&last) if last == u16::from(b'$') => None,
        Some(_) => Some(WStr::from_units(name)),
    }
}

/// A share row: a directory with no size and no time (drawn blank).
pub fn share_entry(name: &[u16]) -> Found {
    Found {
        name: WStr::from_units(name),
        size: 0,
        modified: None,
        flags: Flags::DIRECTORY,
    }
}

/// Collects the whole list, then streams it: it is tens of entries, not thousands. Started
/// `WNet*` calls cannot be interrupted; the sink checks the token per entry.
pub(super) fn list(
    server: &Location,
    sink: &mut dyn FnMut(Found) -> Result<(), Halt>,
) -> Result<(), Halt> {
    assert!(
        server.is_server(),
        "routed to the share list for a non-server location"
    );
    for name in names(server).map_err(|code| failure(server, code))? {
        sink(share_entry(name.units()))?;
    }
    Ok(())
}

fn failure(server: &Location, code: u32) -> Failure {
    Failure::Location {
        kind: classify_share_list(code),
        at: server.clone(),
        code,
    }
}

struct Enumeration(HANDLE);

impl Drop for Enumeration {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful WNetOpenEnumW, closed once.
        let _ = unsafe { WNetCloseEnum(self.0) };
    }
}

fn names(server: &Location) -> Result<Vec<WStr>, u32> {
    let mut remote = os_path(server);
    let resource = NETRESOURCEW {
        dwScope: RESOURCE_GLOBALNET,
        dwType: RESOURCETYPE_DISK,
        dwDisplayType: RESOURCEDISPLAYTYPE_SERVER,
        dwUsage: RESOURCEUSAGE_CONTAINER.0,
        lpRemoteName: PWSTR(remote.as_mut_ptr()),
        ..Default::default()
    };
    let mut h = HANDLE::default();
    // SAFETY: `resource` and the string it points to live across the call.
    let opened = unsafe {
        WNetOpenEnumW(
            RESOURCE_GLOBALNET,
            RESOURCETYPE_DISK,
            RESOURCEUSAGE_NONE,
            Some(&resource),
            &mut h,
        )
    };
    if opened.0 != 0 {
        return Err(opened.0);
    }
    let handle = Enumeration(h);
    let mut buf = vec![0u64; FIRST_BUFFER / 8];
    let mut out = Vec::new();
    loop {
        let mut count = u32::MAX;
        let mut size = (buf.len() * 8) as u32;
        // SAFETY: `buf` is `size` bytes, 8-aligned; the OS fills NETRESOURCEW records plus
        // the strings they point to, all inside it.
        let r =
            unsafe { WNetEnumResourceW(handle.0, &mut count, buf.as_mut_ptr().cast(), &mut size) };
        match r.0 {
            0 => {
                // SAFETY: on success the first `count` slots are initialized records.
                let records = unsafe {
                    std::slice::from_raw_parts(buf.as_ptr().cast::<NETRESOURCEW>(), count as usize)
                };
                for r in records {
                    if r.lpRemoteName.is_null() {
                        continue;
                    }
                    // SAFETY: a non-null remote name is a NUL-terminated string in `buf`.
                    let remote = unsafe { r.lpRemoteName.as_wide() };
                    if let Some(name) = share_name(remote) {
                        out.push(name);
                    }
                }
            }
            ERROR_MORE_DATA => {
                let grown = (size as usize).max(buf.len() * 8 * 2);
                buf = vec![0u64; grown.div_ceil(8)];
            }
            ERROR_NO_MORE_ITEMS => return Ok(out),
            code => return Err(code),
        }
    }
}
