//! Spec 02 §17: is the OS in dark mode, from `AppsUseLightTheme`.
#![cfg(windows)]

use std::process::Command;

use flexdir_win::theme::{is_dark, os_is_dark, Read};
use flexdir_win::{Cancel, Halt};

#[rustfmt::skip]
const CASES: &[(Read, bool)] = &[
    (Read::Dword(0), true),
    (Read::Dword(1), false),
    // Missing reads as the default 1.
    (Read::Missing, false),
    // A string or a QWORD is not the int .NET tests for.
    (Read::Other, false),
    // Security, permission and IO errors give Windows' default, light.
    (Read::Unreadable, false),
    // Derived from code: only exactly 0 is dark.
    (Read::Dword(2), false),
];

#[test]
fn s02_17_value_to_dark() {
    for &(read, dark) in CASES {
        assert_eq!(is_dark(read), dark, "{read:?}");
    }
}

/// `reg query` read independently of the code under test.
fn reg_says_dark() -> bool {
    let out = Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
            "/v",
            "AppsUseLightTheme",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .find(|l| l.contains("AppsUseLightTheme"))
        .is_some_and(|l| l.contains("REG_DWORD") && l.trim_end().ends_with("0x0"))
}

#[test]
fn s02_17_the_real_registry_agrees_with_reg_exe() {
    assert_eq!(os_is_dark(&Cancel::new()), Ok(reg_says_dark()));
}

#[test]
fn s02_17_a_cancelled_token_reads_nothing() {
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(os_is_dark(&cancel), Err(Halt::Cancelled));
}
