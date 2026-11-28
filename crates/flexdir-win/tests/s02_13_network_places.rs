//! Spec 02 §13: places registered with "Add a network location", read from their shortcuts.
//! The fixtures write shortcuts under the temp folder; no network path is ever opened.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/sta.rs"]
mod sta;
#[path = "common/temp.rs"]
mod temp;

use std::path::Path;
use std::time::Duration;

use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER,
};
use windows::Win32::UI::Shell::{IShellLinkW, SHSimpleIDListFromPath, ShellLink};

use flexdir_core::location::Location;
use flexdir_win::network_places::{network_places, places, places_in, NetworkPlace};
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use sta::on_sta;
use temp::{location, TempDir};

const LIMIT: Duration = Duration::from_secs(30);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn place(label: &str, at: &str) -> NetworkPlace {
    NetworkPlace {
        at: Location::parse(&wide(at)).unwrap(),
        label: label.to_string(),
    }
}

type Found = (&'static str, Option<&'static str>);
/// (label, path) in the order listed.
type Expected = (&'static str, &'static str);

#[rustfmt::skip]
const PLACES: &[(&[Found], &[Expected])] = &[
    (&[("NAS_HOME", Some(r"\\10.10.10.23\home")), ("DEV", Some(r"\\10.10.20.30\dev"))],
     &[("DEV", r"\\10.10.20.30\dev"), ("NAS_HOME", r"\\10.10.10.23\home")]),
    // The label is the folder's name, never derived from the path.
    (&[("dev-server", Some(r"\\10.10.20.30\rsj0811\workspace\docker-imx6-zeus\work"))],
     &[("dev-server", r"\\10.10.20.30\rsj0811\workspace\docker-imx6-zeus\work")]),
    (&[("place10", Some(r"\\s\a")), ("place2", Some(r"\\s\b")), ("place1", Some(r"\\s\c"))],
     &[("place1", r"\\s\c"), ("place2", r"\\s\b"), ("place10", r"\\s\a")]),
    (&[("broken", None), ("ok", Some(r"\\s\ok"))], &[("ok", r"\\s\ok")]),
    (&[("blank", Some("   ")), ("empty", Some(""))], &[]),
    (&[("computer", Some("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"))], &[]),
    (&[], &[]),
];

#[test]
fn s02_13_labels_paths_and_natural_order() {
    for &(found, expected) in PLACES {
        let input = found
            .iter()
            .map(|(label, target)| (label.to_string(), target.map(wide)))
            .collect();
        let expected: Vec<NetworkPlace> = expected.iter().map(|(l, a)| place(l, a)).collect();
        assert_eq!(places(input), expected, "{found:?}");
    }
}

/// A shortcut the way the wizard leaves it. A network target is set as a simple ID list,
/// which is built from the string alone and never looks the path up.
fn shortcut(link: &Path, target: &str, network: bool) {
    let (link, target) = (link.to_path_buf(), target.to_string());
    on_sta(LIMIT, move || unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        if network {
            let pidl = SHSimpleIDListFromPath(&HSTRING::from(target.as_str()));
            assert!(!pidl.is_null());
            shell.SetIDList(pidl).unwrap();
            CoTaskMemFree(Some(pidl as *const _));
        } else {
            shell.SetPath(&HSTRING::from(target.as_str())).unwrap();
        }
        let file: IPersistFile = shell.cast().unwrap();
        file.Save(&HSTRING::from(link.as_os_str()), true).unwrap();
    });
}

#[test]
fn s02_13_the_folders_and_their_target_lnk() {
    let root = TempDir::new("netplaces");
    let target = TempDir::new("netplaces-target");
    let local = root.path().join("로컬 위치");
    std::fs::create_dir(&local).unwrap();
    shortcut(
        &local.join("target.lnk"),
        target.path().to_str().unwrap(),
        false,
    );
    let unc = root.path().join("NAS_HOME");
    std::fs::create_dir(&unc).unwrap();
    shortcut(
        &unc.join("target.lnk"),
        r"\\flex-dir-nowhere.invalid\home",
        true,
    );
    std::fs::create_dir(root.path().join("no link")).unwrap();
    // Only the wizard's shape is read: a shortcut lying in the root is not a place.
    shortcut(
        &root.path().join("loose.lnk"),
        target.path().to_str().unwrap(),
        false,
    );
    std::fs::create_dir(root.path().join("broken")).unwrap();
    std::fs::write(
        root.path().join("broken").join("target.lnk"),
        b"not a shortcut",
    )
    .unwrap();

    let at = root.location();
    let found = on_sta(LIMIT, move || places_in(&at, &Cancel::new()).unwrap());
    assert_eq!(
        found,
        vec![
            NetworkPlace {
                at: Location::parse(&wide(r"\\flex-dir-nowhere.invalid\home")).unwrap(),
                label: "NAS_HOME".into()
            },
            NetworkPlace {
                at: location(target.path()),
                label: "로컬 위치".into()
            },
        ]
    );
}

#[test]
fn s02_13_no_folder_is_no_places() {
    let root = TempDir::new("netplaces-none");
    let missing = location(&root.path().join("Network Shortcuts"));
    let found = on_sta(LIMIT, move || places_in(&missing, &Cancel::new()));
    assert_eq!(found, Ok(vec![]));
}

#[test]
fn s02_13_the_real_list_answers() {
    let found = on_sta(LIMIT, || network_places(&Cancel::new()));
    assert!(found.is_ok(), "{found:?}");
}

#[test]
fn s02_13_a_cancelled_token_reads_nothing() {
    let r = on_sta(LIMIT, || {
        let cancel = Cancel::new();
        cancel.cancel();
        network_places(&cancel)
    });
    assert_eq!(r, Err(Halt::Cancelled));
}

#[test]
fn s02_13_off_an_sta_it_fails() {
    let r = within(LIMIT, || network_places(&Cancel::new()));
    assert!(matches!(r, Err(Halt::Failed(Failure::Other(_)))), "{r:?}");
}
