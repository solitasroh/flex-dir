//! Spec 02 §9: copy, move, recycle, rename and new folder through `IFileOperation`.
//!
//! Real operations only on conflict-free inputs under the temp folder, so no shell dialog can
//! appear. Recycling is never performed for real: it would fill the user's Recycle Bin. Its
//! flags are checked as a table, and there is no other delete to perform.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/sta.rs"]
mod sta;
#[path = "common/temp.rs"]
mod temp;

use std::time::Duration;

use flexdir_core::effect::FileOp;
use flexdir_core::error::ErrorKind;
use flexdir_core::location::Location;
use flexdir_win::fileops::{blame, file_op, flags, new_folder_result, outcome};
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use sta::on_sta;
use temp::{location, TempDir};

const LIMIT: Duration = Duration::from_secs(60);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn at(s: &str) -> Location {
    Location::parse(&wide(s)).unwrap()
}

fn ops() -> Vec<(&'static str, FileOp, u32, Location)> {
    vec![
        (
            "copy",
            FileOp::Copy {
                sources: vec![at(r"C:\S\a"), at(r"C:\S\b")],
                dest: at(r"C:\D"),
            },
            0,
            at(r"C:\D"),
        ),
        // FOF_RENAMEONCOLLISION: a copy into the folder it came from is put beside the
        // original under another name, as Explorer's paste does ("a - 복사본").
        (
            "copy into its own folder",
            FileOp::Copy {
                sources: vec![at(r"C:\S\a")],
                dest: at(r"C:\S"),
            },
            0x8,
            at(r"C:\S"),
        ),
        (
            "copy into its own folder spelled in other case",
            FileOp::Copy {
                sources: vec![at(r"C:\S\a"), at(r"C:\T\b")],
                dest: at(r"c:\s"),
            },
            0x8,
            at(r"c:\s"),
        ),
        (
            "move",
            FileOp::Move {
                sources: vec![at(r"C:\S\a")],
                dest: at(r"C:\D"),
            },
            0,
            at(r"C:\D"),
        ),
        // FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE: ALLOWUNDO alone turns into a permanent delete
        // once the drive's Recycle Bin quota is exceeded, without a word.
        (
            "recycle",
            FileOp::Recycle(vec![at(r"C:\S\a"), at(r"C:\S\b")]),
            0x40 | 0x80000,
            at(r"C:\S\a"),
        ),
        // No FOF_ALLOWUNDO: past the Recycle Bin. FOF_NOCONFIRMATION stays off, so the shell
        // asks before it deletes for good.
        (
            "delete for good",
            FileOp::Delete(vec![at(r"C:\S\a"), at(r"C:\S\b")]),
            0,
            at(r"C:\S\a"),
        ),
        (
            "rename",
            FileOp::Rename {
                item: at(r"C:\S\a"),
                new_name: wide("b"),
            },
            0,
            at(r"C:\S\a"),
        ),
        (
            "new folder",
            FileOp::NewFolder {
                parent: at(r"C:\S"),
                name: wide("새 폴더"),
            },
            0x8,
            at(r"C:\S"),
        ),
    ]
}

#[test]
fn s02_9_1_flags_per_operation() {
    for (name, op, expected, _) in ops() {
        assert_eq!(flags(&op), expected, "{name}");
    }
}

#[test]
fn s02_9_1_no_dialog_is_ever_turned_off_and_only_recycling_is_undoable() {
    const FOF_SILENT: u32 = 0x4;
    const FOF_NOCONFIRMATION: u32 = 0x10;
    const FOF_NOERRORUI: u32 = 0x400;
    const FOF_ALLOWUNDO: u32 = 0x40;
    for (name, op, _, _) in ops() {
        let f = flags(&op);
        assert_eq!(
            f & (FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI),
            0,
            "{name}"
        );
        let recycle = matches!(op, FileOp::Recycle(_));
        assert_eq!(f & FOF_ALLOWUNDO != 0, recycle, "{name}");
    }
}

#[test]
fn s02_9_4_who_a_failure_is_blamed_on() {
    for (name, op, _, expected) in ops() {
        assert_eq!(blame(&op), Some(expected), "{name}");
    }
    assert_eq!(blame(&FileOp::Recycle(vec![])), None);
    assert_eq!(blame(&FileOp::Delete(vec![])), None);
}

/// HRESULT, then `None` for success or the failure's (kind, code).
type ResultCase = (u32, Option<(ErrorKind, u32)>);

#[rustfmt::skip]
const RESULTS: &[ResultCase] = &[
    (0, None),
    (1, None),
    // The user cancelled in the shell's own dialog: not a failure.
    (0x800704C7, None),
    (0x80270000, None),
    (0x80070002, Some((ErrorKind::NotFound, 2))),
    (0x80070003, Some((ErrorKind::NotFound, 3))),
    (0x80070005, Some((ErrorKind::AccessDenied, 5))),
    (0x80070015, Some((ErrorKind::DeviceNotReady, 21))),
    (0x80070020, Some((ErrorKind::Sharing, 32))),
    (0x80004005, Some((ErrorKind::Unknown, 0))),
];

#[test]
fn s02_9_4_hresults() {
    let blamed = at(r"C:\D");
    for &(hr, failure) in RESULTS {
        let expected = failure.map(|(kind, code)| Failure::Location {
            kind,
            at: blamed.clone(),
            code,
        });
        assert_eq!(outcome(hr as i32, &blamed).err(), expected, "{hr:#x}");
    }
}

const E_ACCESS: u32 = 0x80070005;
const E_SHARE: u32 = 0x80070020;
const CANCELLED: u32 = 0x800704C7;

/// (reported, hrNew, PerformOperations) then the location, or the code of the failure.
type NewFolderCase = (Option<&'static str>, u32, u32, Result<&'static str, u32>);

#[rustfmt::skip]
const NEW_FOLDERS: &[NewFolderCase] = &[
    (Some(r"C:\S\새 폴더 (2)"), 0, 0, Ok(r"C:\S\새 폴더 (2)")),
    (Some(r"C:\S\새 폴더"), 0, 0, Ok(r"C:\S\새 폴더")),
    (None, E_ACCESS, 0, Err(5)),
    // PerformOperations can report S_OK although the item failed: hrNew comes first.
    (None, E_ACCESS, E_SHARE, Err(5)),
    (None, 0, E_SHARE, Err(32)),
    // Neither says why: E_UNEXPECTED, outside the Win32 facility, so code 0.
    (None, 0, 0, Err(0)),
    // Spec 02 uncertain 11: a cancel in the shell dialog returns the requested path.
    (None, CANCELLED, 0, Ok(r"C:\S\새 폴더")),
];

#[test]
fn s02_9_2_the_new_folder_actually_made() {
    let (parent, requested) = (at(r"C:\S"), at(r"C:\S\새 폴더"));
    for &(reported, hr_new, performed, expected) in NEW_FOLDERS {
        let got = new_folder_result(
            reported.map(at),
            hr_new as i32,
            performed as i32,
            &requested,
            &parent,
        );
        let expected = expected.map(at).map_err(|code| match code {
            0 => (ErrorKind::Unknown, 0),
            5 => (ErrorKind::AccessDenied, 5),
            _ => (ErrorKind::Sharing, 32),
        });
        let got = got.map_err(|f| match f {
            Failure::Location { kind, at, code } => {
                assert_eq!(at, parent);
                (kind, code)
            }
            other => panic!("{other:?}"),
        });
        assert_eq!(got, expected, "{reported:?} {hr_new:#x} {performed:#x}");
    }
}

fn run(op: FileOp) -> Result<Option<Location>, Halt> {
    on_sta(LIMIT, move || file_op(&op, 0, &Cancel::new()))
}

#[test]
fn s02_9_copy_keeps_the_source() {
    let dir = TempDir::new("op-copy");
    let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("a.txt"), b"copy me").unwrap();
    std::fs::write(src.join("한글.txt"), b"too").unwrap();
    let r = run(FileOp::Copy {
        sources: vec![
            location(&src.join("a.txt")),
            location(&src.join("한글.txt")),
        ],
        dest: location(&dst),
    });
    assert_eq!(r, Ok(None));
    assert!(src.join("a.txt").exists() && src.join("한글.txt").exists());
    assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"copy me");
    assert!(dst.join("한글.txt").exists());
}

/// Pasted into the folder it was copied from, a file gets a copy beside it and the original
/// stays as it was.
#[test]
fn s02_9_copy_into_its_own_folder_makes_a_second_file() {
    let dir = TempDir::new("op-copy-here");
    std::fs::write(dir.path().join("a.txt"), b"copy me").unwrap();
    let r = run(FileOp::Copy {
        sources: vec![location(&dir.path().join("a.txt"))],
        dest: location(dir.path()),
    });
    assert_eq!(r, Ok(None));
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.len(), 2, "{names:?}");
    let copy = names.iter().find(|n| *n != "a.txt").expect("a second file");
    assert!(copy.starts_with('a') && copy.ends_with(".txt"), "{copy}");
    assert_eq!(std::fs::read(dir.path().join(copy)).unwrap(), b"copy me");
    assert_eq!(std::fs::read(dir.path().join("a.txt")).unwrap(), b"copy me");
}

#[test]
fn s02_9_move_takes_the_source_away() {
    let dir = TempDir::new("op-move");
    let (src, dst) = (dir.path().join("src"), dir.path().join("dst"));
    std::fs::create_dir_all(&src).unwrap();
    std::fs::create_dir_all(&dst).unwrap();
    std::fs::write(src.join("a.txt"), b"move me").unwrap();
    let r = run(FileOp::Move {
        sources: vec![location(&src.join("a.txt"))],
        dest: location(&dst),
    });
    assert_eq!(r, Ok(None));
    assert!(!src.join("a.txt").exists());
    assert_eq!(std::fs::read(dst.join("a.txt")).unwrap(), b"move me");
}

#[test]
fn s02_9_rename() {
    let dir = TempDir::new("op-rename");
    std::fs::write(dir.path().join("a.txt"), b"x").unwrap();
    let r = run(FileOp::Rename {
        item: location(&dir.path().join("a.txt")),
        new_name: wide("나중.txt"),
    });
    assert_eq!(r, Ok(None));
    assert!(!dir.path().join("a.txt").exists());
    assert!(dir.path().join("나중.txt").exists());
}

#[test]
fn s02_9_2_a_second_new_folder_gets_another_name() {
    let dir = TempDir::new("op-newfolder");
    let make = || {
        run(FileOp::NewFolder {
            parent: dir.location(),
            name: wide("새 폴더"),
        })
        .unwrap()
        .expect("a created location")
    };
    let (first, second) = (make(), make());
    assert_eq!(first, dir.location().child(&wide("새 폴더")).unwrap());
    assert_ne!(first, second);
    for made in [&first, &second] {
        let path = std::path::PathBuf::from(made.display().to_display());
        assert!(path.is_dir(), "{path:?}");
    }
}

#[test]
fn s02_9_1_a_missing_source_fails_before_anything_runs() {
    let dir = TempDir::new("op-missing");
    let dst = dir.path().join("dst");
    std::fs::create_dir_all(&dst).unwrap();
    let r = run(FileOp::Copy {
        sources: vec![location(&dir.path().join("flexdir-missing.txt"))],
        dest: location(&dst),
    });
    assert_eq!(
        r,
        Err(Halt::Failed(Failure::Location {
            kind: ErrorKind::NotFound,
            at: location(&dst),
            code: 2
        }))
    );
}

#[test]
fn s02_9_3_empty_lists_do_nothing() {
    let dir = TempDir::new("op-empty");
    for op in [
        FileOp::Copy {
            sources: vec![],
            dest: dir.location(),
        },
        FileOp::Move {
            sources: vec![],
            dest: dir.location(),
        },
        FileOp::Recycle(vec![]),
    ] {
        assert_eq!(run(op), Ok(None));
    }
}

#[rustfmt::skip]
const BAD_NAMES: &[&str] = &[r"하위\b.txt", "하위/b.txt", "..", ".", "b:txt", "a*b", "a?b", "a\"b", "a<b", "a>b", "a|b", "a\u{1}b", "", "   "];

#[test]
fn s02_9_3_names_that_are_not_one_child_are_refused_before_the_shell() {
    let dir = TempDir::new("op-names");
    std::fs::write(dir.path().join("a.txt"), b"x").unwrap();
    for &name in BAD_NAMES {
        for op in [
            FileOp::Rename {
                item: location(&dir.path().join("a.txt")),
                new_name: wide(name),
            },
            FileOp::NewFolder {
                parent: dir.location(),
                name: wide(name),
            },
        ] {
            let r = run(op);
            assert!(
                matches!(r, Err(Halt::Failed(Failure::Other(_)))),
                "{name:?} {r:?}"
            );
        }
    }
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, vec![std::ffi::OsString::from("a.txt")]);
}

#[test]
fn s02_9_3_a_cancelled_token_touches_nothing() {
    let dir = TempDir::new("op-cancel");
    let (src, dst) = (dir.path().join("a.txt"), dir.path().join("dst"));
    std::fs::write(&src, b"x").unwrap();
    std::fs::create_dir(&dst).unwrap();
    let op = FileOp::Copy {
        sources: vec![location(&src)],
        dest: location(&dst),
    };
    let r = on_sta(LIMIT, move || {
        let cancel = Cancel::new();
        cancel.cancel();
        file_op(&op, 0, &cancel)
    });
    assert_eq!(r, Err(Halt::Cancelled));
    assert!(!dst.join("a.txt").exists());
}

#[test]
fn s02_9_off_an_sta_it_fails() {
    let dir = TempDir::new("op-mta");
    let (src, dst) = (dir.path().join("a.txt"), dir.path().join("dst"));
    std::fs::write(&src, b"x").unwrap();
    std::fs::create_dir(&dst).unwrap();
    let op = FileOp::Copy {
        sources: vec![location(&src)],
        dest: location(&dst),
    };
    let r = within(LIMIT, move || file_op(&op, 0, &Cancel::new()));
    assert!(matches!(r, Err(Halt::Failed(Failure::Other(_)))), "{r:?}");
    assert!(!dst.join("a.txt").exists());
}
