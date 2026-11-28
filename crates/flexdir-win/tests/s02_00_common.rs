//! Spec 02 §0.3 (HRESULT to Win32 code) and §0.4 (the cancellation token).
#![cfg(windows)]

use std::time::{Duration, Instant};

use flexdir_win::{win32_code, Cancel};

#[rustfmt::skip]
const HRESULTS: &[(u32, u32)] = &[
    (0x8007_0005, 5),
    (0x8007_0002, 2),
    (0x8007_04C3, 1219),
    // E_FAIL is not a Win32 facility code: no code, kind Unknown (test fixed value).
    (0x8000_4005, 0),
    // Derived from code: only the 0x8007 facility carries a code.
    (0x0000_0000, 0),
    (0x0007_0005, 0),
    (0x8004_0005, 0),
    (0xC007_0005, 0),
];

#[test]
fn s02_0_3_hresult_to_win32_code() {
    for &(hr, code) in HRESULTS {
        assert_eq!(win32_code(hr as i32), code, "hr {hr:#010x}");
    }
}

#[test]
fn s02_0_4_cancel_is_shared_by_clones() {
    let token = Cancel::new();
    let clone = token.clone();
    assert!(!clone.is_cancelled());
    token.cancel();
    assert!(clone.is_cancelled());
}

#[test]
fn s02_0_4_sleep_runs_out_when_not_cancelled() {
    let token = Cancel::new();
    let start = Instant::now();
    assert!(!token.sleep(Duration::from_millis(50)));
    assert!(start.elapsed() >= Duration::from_millis(50));
}

#[test]
fn s02_0_4_cancel_wakes_a_sleeper() {
    let token = Cancel::new();
    let sleeper = token.clone();
    let start = Instant::now();
    let woke = std::thread::spawn(move || sleeper.sleep(Duration::from_secs(10)));
    std::thread::sleep(Duration::from_millis(50));
    token.cancel();
    assert!(woke.join().expect("sleeper"));
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn s02_0_4_sleep_on_a_cancelled_token_returns_at_once() {
    let token = Cancel::new();
    token.cancel();
    let start = Instant::now();
    assert!(token.sleep(Duration::from_secs(10)));
    assert!(start.elapsed() < Duration::from_secs(1));
}
