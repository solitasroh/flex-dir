//! Spec 02 §19.1: the state folder and how its files are written.
#![cfg(windows)]

#[path = "common/temp.rs"]
mod temp;

use std::path::PathBuf;

use flexdir_win::files;
use temp::{location, TempDir};

#[test]
fn s02_19_1_state_dir_is_roaming_appdata_flex_dir() {
    let dir = files::state_dir().expect("roaming AppData exists on a signed-in user");
    let expected = PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA")).join("flex-dir");
    assert_eq!(dir, location(&expected));
}

#[test]
fn s02_19_1_state_dir_is_not_local_appdata() {
    let dir = files::state_dir().expect("state dir");
    let local =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("flex-dir");
    assert_ne!(dir, location(&local));
}

#[test]
fn s02_19_1_replace_overwrites_and_leaves_no_tmp() {
    let dir = TempDir::new("replace");
    let file = dir.path().join("settings.json");
    std::fs::write(&file, b"old").unwrap();
    files::replace(&location(&file), b"new").expect("replace");
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
    assert!(!dir.path().join("settings.json.tmp").exists());
}

#[test]
fn s02_19_1_replace_creates_the_missing_folder() {
    let dir = TempDir::new("replace-mkdir");
    let file = dir.path().join("flex-dir").join("favorites.json");
    files::replace(&location(&file), b"[]").expect("replace");
    assert_eq!(std::fs::read(&file).unwrap(), b"[]");
}

#[test]
fn s02_19_1_replace_writes_through_the_tmp_name() {
    // A stale .tmp from a crash mid-write is simply overwritten by the next save.
    let dir = TempDir::new("replace-stale-tmp");
    let file = dir.path().join("view-state.json");
    std::fs::write(dir.path().join("view-state.json.tmp"), b"half").unwrap();
    files::replace(&location(&file), b"whole").expect("replace");
    assert_eq!(std::fs::read(&file).unwrap(), b"whole");
    assert!(!dir.path().join("view-state.json.tmp").exists());
}

#[test]
fn s02_19_1_quarantine_moves_to_bak_over_an_old_bak() {
    let dir = TempDir::new("bak");
    let file = dir.path().join("settings.json");
    std::fs::write(&file, b"broken").unwrap();
    std::fs::write(dir.path().join("settings.json.bak"), b"older").unwrap();
    files::quarantine(&location(&file));
    assert!(!file.exists());
    assert_eq!(
        std::fs::read(dir.path().join("settings.json.bak")).unwrap(),
        b"broken"
    );
}

#[test]
fn s02_19_1_quarantine_of_a_missing_file_is_quiet() {
    let dir = TempDir::new("bak-missing");
    files::quarantine(&location(&dir.path().join("favorites.json")));
    assert!(!dir.path().join("favorites.json.bak").exists());
}

#[test]
fn s02_19_1_append_adds_to_the_end_and_creates_the_folder() {
    let dir = TempDir::new("append");
    let file = dir.path().join("flex-dir").join("usage.log");
    files::append(&location(&file), b"2026-03-01\r\n");
    files::append(&location(&file), b"2026-03-02\r\n");
    assert_eq!(
        std::fs::read(&file).unwrap(),
        b"2026-03-01\r\n2026-03-02\r\n"
    );
}

#[test]
fn s02_19_1_read_missing_is_none_and_present_is_bytes() {
    let dir = TempDir::new("read");
    let file = dir.path().join("settings.json");
    assert_eq!(files::read(&location(&file)), Ok(None));
    std::fs::write(&file, b"{}").unwrap();
    assert_eq!(files::read(&location(&file)), Ok(Some(b"{}".to_vec())));
}

#[test]
fn s02_19_1_read_of_a_folder_is_a_failure_not_missing() {
    let dir = TempDir::new("read-folder");
    assert!(matches!(
        files::read(&dir.location()),
        Err(flexdir_win::Failure::Location { .. })
    ));
}
