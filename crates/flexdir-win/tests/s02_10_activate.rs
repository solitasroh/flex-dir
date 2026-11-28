//! Spec 02 §10: opening an item with its associated program. Nothing is launched: the shell
//! call is replaced, and the request it would have been given is inspected.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;

use std::num::NonZeroUsize;
use std::time::Duration;

use windows::Win32::UI::Shell::SHELLEXECUTEINFOW;

use flexdir_core::error::ErrorKind;
use flexdir_core::location::Location;
use flexdir_win::activate::{activate_with, outcome};
use flexdir_win::sta::StaPool;
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;

const LIMIT: Duration = Duration::from_secs(20);

fn at(s: &str) -> Location {
    Location::parse(&s.encode_utf16().collect::<Vec<_>>()).unwrap()
}

/// What the shell would have been handed, with its strings read while they were alive.
#[derive(Debug, PartialEq)]
struct Seen {
    size: u32,
    mask: u32,
    hwnd_null: bool,
    verb: Option<String>,
    file: Option<String>,
    params: Option<String>,
    directory: Option<String>,
    show: i32,
}

fn text(p: windows::core::PCWSTR) -> Option<String> {
    // SAFETY: the pointer is null or a NUL-terminated string the request still owns.
    (!p.is_null()).then(|| unsafe { p.to_string() }.unwrap())
}

/// Runs `activate_with` on an STA worker with a shell that records and answers `code`.
fn on_sta(item: Location, cancel: Cancel, code: Option<u32>) -> (Result<(), Halt>, Option<Seen>) {
    within(LIMIT, move || {
        let pool = StaPool::new(NonZeroUsize::MIN, "test");
        pool.run(Cancel::new(), move || {
            let mut seen = None;
            let r = activate_with(&item, &cancel, &mut |info: &mut SHELLEXECUTEINFOW| {
                seen = Some(Seen {
                    size: info.cbSize,
                    mask: info.fMask,
                    hwnd_null: info.hwnd.is_invalid(),
                    verb: text(info.lpVerb),
                    file: text(info.lpFile),
                    params: text(info.lpParameters),
                    directory: text(info.lpDirectory),
                    show: info.nShow,
                });
                code.map_or(Ok(()), Err)
            });
            (r, seen)
        })
        .unwrap()
        .wait()
        .unwrap()
    })
}

#[rustfmt::skip]
const FIELDS: &[(&str, Option<&str>)] = &[
    (r"C:\Temp\a.txt", Some(r"C:\Temp")),
    (r"C:\a.txt", Some(r"C:\")),
    (r"\\10.10.10.23\home\a.txt", Some(r"\\10.10.10.23\home")),
    // No parent: a drive root and a server have no working directory to give.
    (r"C:\", None),
    (r"\\10.10.10.23", None),
];

#[test]
fn s02_10_the_request_fields() {
    for &(item, directory) in FIELDS {
        let (r, seen) = on_sta(at(item), Cancel::new(), None);
        assert_eq!(r, Ok(()), "{item}");
        assert_eq!(
            seen,
            Some(Seen {
                size: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                // SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC; never NOCLOSEPROCESS or FLAG_NO_UI.
                mask: 0x0C | 0x100,
                hwnd_null: true,
                verb: None,
                file: Some(item.to_string()),
                params: None,
                directory: directory.map(str::to_owned),
                show: 1,
            }),
            "{item}"
        );
    }
}

/// `None` code: the shell succeeded. `None` failure: reported as success.
type OutcomeCase = (Option<u32>, Option<(ErrorKind, u32)>);

#[rustfmt::skip]
const OUTCOMES: &[OutcomeCase] = &[
    (None, None),
    // The shell showed "Open with"; the user saw it, so this is not an error.
    (Some(1155), None),
    // The user closed that dialog.
    (Some(1223), None),
    (Some(2), Some((ErrorKind::NotFound, 2))),
    (Some(3), Some((ErrorKind::NotFound, 3))),
    (Some(5), Some((ErrorKind::AccessDenied, 5))),
    (Some(193), Some((ErrorKind::Unknown, 193))),
    (Some(0), Some((ErrorKind::Unknown, 0))),
];

#[test]
fn s02_10_outcomes() {
    let item = at(r"C:\Temp\없는파일.txt");
    for &(code, failure) in OUTCOMES {
        let expected = failure.map(|(kind, code)| Failure::Location {
            kind,
            at: item.clone(),
            code,
        });
        assert_eq!(outcome(code, &item).err(), expected, "{code:?}");
    }
}

#[test]
fn s02_10_outcomes_reach_the_caller() {
    let (r, _) = on_sta(at(r"C:\Temp\a.txt"), Cancel::new(), Some(5));
    assert_eq!(
        r,
        Err(Halt::Failed(Failure::Location {
            kind: ErrorKind::AccessDenied,
            at: at(r"C:\Temp\a.txt"),
            code: 5
        }))
    );
}

#[test]
fn s02_10_a_cancelled_token_calls_no_shell() {
    let cancel = Cancel::new();
    cancel.cancel();
    let (r, seen) = on_sta(at(r"C:\Temp\a.txt"), cancel, None);
    assert_eq!(r, Err(Halt::Cancelled));
    assert_eq!(seen, None);
}

#[test]
fn s02_10_off_an_sta_it_fails_without_calling_the_shell() {
    let (r, called) = within(LIMIT, || {
        let mut called = false;
        let r = activate_with(&at(r"C:\Temp\a.txt"), &Cancel::new(), &mut |_| {
            called = true;
            Ok(())
        });
        (r, called)
    });
    assert!(matches!(r, Err(Halt::Failed(Failure::Other(_)))), "{r:?}");
    assert!(!called);
}
