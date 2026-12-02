//! Spec 02 §7: the shell context menu. The menu is built and its rows read, never shown:
//! `TrackPopupMenuEx` is a modal loop a test would hang in, and showing it takes the user's
//! focus. Shell extensions load into this process, hence the 30 s limit.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/sta.rs"]
mod sta;
#[path = "common/temp.rs"]
mod temp;

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use windows::Win32::UI::Shell::CMINVOKECOMMANDINFOEX;

use flexdir_core::error::ErrorKind;
use flexdir_core::location::Location;
use flexdir_core::text::WStr;
use flexdir_win::ctxmenu::{
    app_item_id, choice, forwards, invoke_info, rows, targets, Choice, MenuRow,
};
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use sta::on_sta;
use temp::TempDir;

const LIMIT: Duration = Duration::from_secs(30);

/// One shell menu at a time, as the app's single context-menu worker does: some installed
/// shell extensions corrupt the heap when menus are built on several threads at once.
static SHELL: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    SHELL
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[rustfmt::skip]
const CHOICES: &[(u32, Choice)] = &[
    (0, Choice::Dismissed),
    (0x8000, Choice::App(0)),
    (0x8001, Choice::App(1)),
    (1, Choice::Shell(1)),
    (0x7FFF, Choice::Shell(0x7FFF)),
];

#[test]
fn s02_7_3_the_chosen_id_says_who_handles_it() {
    for &(id, expected) in CHOICES {
        assert_eq!(choice(id), expected, "{id:#x}");
    }
    // Above the shell's 1..=0x7FFF so a chosen app item is never taken for a shell verb.
    assert_eq!(app_item_id(0), 0x8000);
    assert_eq!(app_item_id(3), 0x8003);
}

#[rustfmt::skip]
const MESSAGES: &[(u32, bool)] = &[
    (0x0117, true),  // WM_INITMENUPOPUP
    (0x002B, true),  // WM_DRAWITEM
    (0x002C, true),  // WM_MEASUREITEM
    (0x0120, true),  // WM_MENUCHAR
    (0x0010, false), // WM_CLOSE
    (0x0000, false), // WM_NULL
];

#[test]
fn s02_7_3_owner_drawn_submenu_messages_go_to_the_shell() {
    for &(msg, forwarded) in MESSAGES {
        assert_eq!(forwards(msg), forwarded, "{msg:#x}");
    }
}

#[test]
fn s02_7_4_invoke_fields() {
    let info: CMINVOKECOMMANDINFOEX = invoke_info(5, (100, -20), 0x1234);
    assert_eq!(
        info.cbSize as usize,
        std::mem::size_of::<CMINVOKECOMMANDINFOEX>()
    );
    // CMIC_MASK_PTINVOKE only: no CMIC_MASK_UNICODE.
    assert_eq!(info.fMask, 0x2000_0000);
    assert_eq!(info.hwnd.0 as isize, 0x1234);
    // MAKEINTRESOURCE(id - idCmdFirst).
    assert_eq!(info.lpVerb.0 as usize, 4);
    assert_eq!(info.nShow, 1);
    assert_eq!((info.ptInvoke.x, info.ptInvoke.y), (100, -20));
    // A verb string beside an ID crashes some extensions that dereference it anyway.
    assert!(info.lpVerbW.is_null());
    assert!(info.lpParametersW.is_null() && info.lpDirectoryW.is_null() && info.lpTitleW.is_null());
    assert!(info.lpParameters.is_null() && info.lpDirectory.is_null() && info.lpTitle.is_null());
}

fn menu(folder: Location, names: Vec<&str>, app: &[&str]) -> Result<Option<Vec<MenuRow>>, Halt> {
    let names: Vec<WStr> = names.into_iter().map(WStr::from).collect();
    let app: Vec<String> = app.iter().map(|s| s.to_string()).collect();
    let _shell = one_at_a_time();
    on_sta(LIMIT, move || rows(&folder, &names, &app, &Cancel::new()))
}

fn is_app(row: &MenuRow) -> bool {
    row.id
        .is_some_and(|id| matches!(choice(id), Choice::App(_)))
}

fn has_verb(rows: &[MenuRow], verb: &str) -> bool {
    rows.iter().any(|r| {
        r.verb
            .as_deref()
            .is_some_and(|v| v.eq_ignore_ascii_case(verb))
    })
}

/// Spec 07 §5.7: search results from several folders get one menu, named by their paths
/// below the start folder.
#[test]
fn s07_5_7_items_from_several_folders_share_one_menu() {
    let dir = TempDir::new("menu-below");
    for sub in ["one", "two\\deep"] {
        std::fs::create_dir_all(dir.path().join(sub)).unwrap();
        std::fs::write(dir.path().join(sub).join("same.txt"), b"x").unwrap();
    }
    let rows = menu(
        dir.location(),
        vec!["one\\same.txt", "two\\deep\\same.txt"],
        &["들어 있는 폴더 열기"],
    )
    .expect("built")
    .expect("a menu");
    assert!(is_app(&rows[0]));
    assert!(has_verb(&rows, "delete"), "{rows:?}");
    // The items the menu acts on are those very files, not their names in the start folder.
    let names: Vec<WStr> = ["one\\same.txt", "two\\deep\\same.txt"]
        .into_iter()
        .map(WStr::from)
        .collect();
    let at = dir.location();
    let found = {
        let _shell = one_at_a_time();
        on_sta(LIMIT, move || targets(&at, &names, &Cancel::new())).expect("asked")
    };
    let found: Vec<String> = found.iter().map(|p| String::from_utf16_lossy(p)).collect();
    let want: Vec<String> = ["one", "two\\deep"]
        .iter()
        .map(|sub| dir.path().join(sub).join("same.txt").display().to_string())
        .collect();
    assert_eq!(found, want);
    // One path gone since: the menu is for the one left.
    let rows = menu(
        dir.location(),
        vec!["one\\gone.txt", "two\\deep\\same.txt"],
        &[],
    )
    .expect("built")
    .expect("a menu");
    assert!(has_verb(&rows, "delete"), "{rows:?}");
}

#[test]
fn s02_7_3_an_item_menu_has_app_items_on_top_then_the_shell_verbs() {
    let dir = TempDir::new("menu-item");
    std::fs::write(dir.path().join("menu.txt"), b"menu").unwrap();
    let rows = menu(
        dir.location(),
        vec!["menu.txt"],
        &["즐겨찾기에 추가", "고정"],
    )
    .unwrap()
    .expect("a menu");
    for r in &rows {
        println!("{:<8?} {:<24} {:?}", r.id, r.label, r.verb);
    }
    assert_eq!(
        (rows[0].id, rows[0].label.as_str()),
        (Some(0x8000), "즐겨찾기에 추가")
    );
    assert_eq!((rows[1].id, rows[1].label.as_str()), (Some(0x8001), "고정"));
    assert!(rows[2].separator);
    assert!(rows[3..].iter().all(|r| !is_app(r)));
    // Measured on the development machine: a .txt has the "open" verb.
    assert!(has_verb(&rows, "open"), "open");
    assert!(has_verb(&rows, "delete"), "delete");
    assert!(has_verb(&rows, "properties"), "properties");
    assert!(
        has_verb(&rows, "copy") || has_verb(&rows, "cut"),
        "copy or cut"
    );
}

#[test]
fn s02_7_3_no_app_items_no_separator_on_top() {
    let dir = TempDir::new("menu-noapp");
    std::fs::write(dir.path().join("a.txt"), b"a").unwrap();
    let rows = menu(dir.location(), vec!["a.txt"], &[])
        .unwrap()
        .expect("a menu");
    assert!(!rows[0].separator);
    assert!(rows.iter().all(|r| !is_app(r)));
}

#[test]
fn s02_7_2_several_items_share_one_menu() {
    let dir = TempDir::new("menu-many");
    std::fs::write(dir.path().join("a.txt"), b"a").unwrap();
    std::fs::write(dir.path().join("한글.txt"), b"b").unwrap();
    let rows = menu(dir.location(), vec!["a.txt", "한글.txt"], &[])
        .unwrap()
        .expect("a menu");
    assert!(has_verb(&rows, "delete"));
}

#[test]
fn s02_7_2_an_empty_list_is_the_background_menu() {
    let dir = TempDir::new("menu-background");
    let rows = menu(dir.location(), vec![], &["즐겨찾기에 추가"])
        .unwrap()
        .expect("a menu");
    for r in &rows {
        println!("{:<8?} {:<24} {:?}", r.id, r.label, r.verb);
    }
    assert_eq!(rows[0].id, Some(0x8000));
    assert!(rows.len() > 2, "shell rows below the app item");
}

#[test]
fn s02_7_2_a_vanished_item_is_skipped_and_all_vanished_is_no_menu() {
    let dir = TempDir::new("menu-vanished");
    std::fs::write(dir.path().join("alive.txt"), b"a").unwrap();
    assert!(menu(dir.location(), vec!["gone.txt", "alive.txt"], &[])
        .unwrap()
        .is_some());
    // Not the background menu in its place.
    assert_eq!(menu(dir.location(), vec!["gone.txt"], &["x"]), Ok(None));
}

#[test]
fn s02_7_5_a_folder_that_cannot_be_opened_is_a_location_failure() {
    let dir = TempDir::new("menu-missing");
    let missing = dir.location().child(&wide("flexdir-missing")).unwrap();
    match menu(missing.clone(), vec!["a.txt"], &[]) {
        Err(Halt::Failed(Failure::Location { kind, at, code })) => {
            assert_eq!(at, missing);
            assert_eq!(kind, ErrorKind::NotFound, "code {code}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn s02_7_a_cancelled_token_builds_nothing() {
    let dir = TempDir::new("menu-cancel");
    let folder = dir.location();
    let r = on_sta(LIMIT, move || {
        let cancel = Cancel::new();
        cancel.cancel();
        rows(&folder, &[], &[], &cancel)
    });
    assert_eq!(r, Err(Halt::Cancelled));
}

#[test]
fn s02_7_off_an_sta_it_fails() {
    let dir = TempDir::new("menu-mta");
    let folder = dir.location();
    let r = within(LIMIT, move || rows(&folder, &[], &[], &Cancel::new()));
    assert!(matches!(r, Err(Halt::Failed(Failure::Other(_)))), "{r:?}");
}
