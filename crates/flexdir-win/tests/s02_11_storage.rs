//! Spec 02 §11 (drives), §12 (free space), §14 (known folders).
#![cfg(windows)]

#[path = "common/temp.rs"]
mod temp;

use std::path::PathBuf;

use flexdir_core::location::Location;
use flexdir_win::storage::{
    drive_label, drive_type_name, drives, free_space, known_folders, profile, server_of_remote,
    space_root, KnownKind,
};
use flexdir_win::{Cancel, Halt};
use temp::{location, TempDir};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn at(s: &str) -> Location {
    Location::parse(&wide(s)).unwrap()
}

// GetDriveTypeW values: 0 unknown, 1 no root, 2 removable, 3 fixed, 4 remote, 5 cdrom, 6 ram.
#[rustfmt::skip]
const TYPES: &[(u32, &str)] = &[
    (3, "로컬 디스크"),
    (2, "이동식 디스크"),
    (4, "네트워크 드라이브"),
    (5, "DVD 드라이브"),
    (6, "RAM 디스크"),
    (0, "드라이브"),
    (1, "드라이브"),
];

#[test]
fn s02_11_type_names() {
    for &(t, name) in TYPES {
        assert_eq!(drive_type_name(t), name, "type {t}");
    }
}

#[rustfmt::skip]
const LABELS: &[(Option<&str>, &str, u32, &str)] = &[
    (None, r"C:\", 3, "로컬 디스크 (C:)"),
    (Some("Data"), r"D:\", 3, "Data (D:)"),
    (Some(""), r"E:\", 2, "이동식 디스크 (E:)"),
    // Derived from code: a blank volume name is no name.
    (Some("   "), r"Z:\", 4, "네트워크 드라이브 (Z:)"),
];

#[test]
fn s02_11_labels() {
    for &(volume, root, t, label) in LABELS {
        assert_eq!(
            drive_label(volume, &at(root), t),
            label,
            "{volume:?} {root}"
        );
    }
}

#[rustfmt::skip]
const REMOTES: &[(&str, Option<&str>)] = &[
    (r"\\10.10.10.23\home", Some(r"\\10.10.10.23")),
    (r"\\nas\share\deep", Some(r"\\nas")),
    ("", None),
    ("not a path", None),
];

#[test]
fn s02_11_server_of_a_mapped_drive() {
    for &(remote, server) in REMOTES {
        let got = server_of_remote(&wide(remote)).map(|l| l.display().to_display());
        assert_eq!(got, server.map(str::to_owned), "{remote}");
    }
}

#[test]
fn s02_11_the_running_drive_is_listed() {
    let exe = std::env::current_exe().unwrap();
    let letter = exe.to_string_lossy()[..2].to_uppercase();
    let list = drives(&Cancel::new()).expect("drives");
    let mine = list
        .iter()
        .find(|d| {
            d.root
                .display()
                .to_display()
                .eq_ignore_ascii_case(&format!(r"{letter}\"))
        })
        .expect("the exe's drive");
    assert!(
        mine.label.ends_with(&format!(" ({letter})")),
        "{}",
        mine.label
    );
    assert!(mine.server.is_none());
}

#[test]
fn s02_11_drives_with_a_cancelled_token() {
    let c = Cancel::new();
    c.cancel();
    assert_eq!(drives(&c).err(), Some(Halt::Cancelled));
}

#[rustfmt::skip]
const ROOTS: &[(&str, &str)] = &[
    (r"C:\Temp\a", r"C:\"),
    (r"C:\", r"C:\"),
    (r"\\server\share\a\b", r"\\server\share\"),
    (r"\\server\share", r"\\server\share\"),
    // .NET GetPathRoot of a bare server is the server (spec 02 uncertain 19); it measures nothing.
    (r"\\server", r"\\server\"),
];

#[test]
fn s02_12_space_roots() {
    for &(path, root) in ROOTS {
        assert_eq!(
            String::from_utf16_lossy(&space_root(&at(path))),
            root,
            "{path}"
        );
    }
}

#[test]
fn s02_12_temp_folder_has_space_and_matches_its_root() {
    let dir = TempDir::new("space");
    let deep = dir.path().join("a").join("b");
    std::fs::create_dir_all(&deep).unwrap();
    let (free, total) = free_space(&location(&deep), &Cancel::new())
        .unwrap()
        .expect("known");
    assert!(total > 0 && free <= total);
    let root = PathBuf::from(&deep.to_string_lossy()[..3]);
    let (_, root_total) = free_space(&location(&root), &Cancel::new())
        .unwrap()
        .expect("known");
    assert_eq!(total, root_total);
    let (_, dir_total) = free_space(&dir.location(), &Cancel::new())
        .unwrap()
        .expect("known");
    assert_eq!(total, dir_total);
}

#[test]
fn s02_12_a_missing_drive_is_unknown_not_zero() {
    let used: Vec<String> = drives(&Cancel::new())
        .unwrap()
        .iter()
        .map(|d| d.root.display().to_display()[..1].to_uppercase())
        .collect();
    let free_letter = ('D'..='Z')
        .rev()
        .find(|c| !used.contains(&c.to_string()))
        .expect("a free letter");
    let missing = at(&format!(r"{free_letter}:\nowhere"));
    assert_eq!(free_space(&missing, &Cancel::new()), Ok(None));
}

#[test]
fn s02_12_free_space_with_a_cancelled_token() {
    let c = Cancel::new();
    c.cancel();
    assert_eq!(free_space(&at(r"C:\"), &c), Err(Halt::Cancelled));
}

#[test]
fn s02_14_five_folders_in_order_with_fixed_labels() {
    let list = known_folders(&Cancel::new()).expect("known folders");
    let shape: Vec<(KnownKind, &str)> = list.iter().map(|k| (k.kind, k.label)).collect();
    assert_eq!(
        shape,
        vec![
            (KnownKind::Home, "홈"),
            (KnownKind::Desktop, "바탕화면"),
            (KnownKind::Documents, "문서"),
            (KnownKind::Downloads, "다운로드"),
            (KnownKind::Pictures, "사진"),
        ]
    );
}

#[test]
fn s02_14_home_is_the_profile_and_every_path_reparses_to_itself() {
    let list = known_folders(&Cancel::new()).unwrap();
    let home = list[0].at.clone().expect("home always has a location");
    let profile = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE"));
    assert_eq!(home, location(&profile));
    for k in &list {
        if let Some(l) = &k.at {
            assert_eq!(&Location::parse(l.display().units()).unwrap(), l);
        }
    }
    assert_eq!(known_folders(&Cancel::new()).unwrap(), list);
}

#[test]
fn s02_14_the_profile_asked_alone_is_the_home_of_the_five() {
    let list = known_folders(&Cancel::new()).unwrap();
    assert_eq!(profile(), list[0].at);
    assert!(profile().is_some());
}

#[test]
fn s02_14_known_folders_with_a_cancelled_token() {
    let c = Cancel::new();
    c.cancel();
    assert_eq!(known_folders(&c).err(), Some(Halt::Cancelled));
}
