//! Spec 01 §11.3: watch backoff.
use std::time::Duration;

use flexdir_core::backoff::{
    delay, is_consecutive, is_throttled, CEILING, THROTTLE_AFTER, WINDOW_MS,
};

// The count is `u32` (the tab's overflow counter), so the spec's negative rows are not applicable.
#[rustfmt::skip]
const DELAYS: &[(u32, u64)] = &[
    (0, 0),
    (1, 500),
    (2, 1_000),
    (3, 2_000),
    (4, 4_000),
    (5, 8_000),
    (6, 16_000),
    (7, 30_000),
    // Derived from code: the step count is capped at 16 before shifting, so large counts cannot overflow.
    (17, 30_000),
    (i32::MAX as u32, 30_000),
    (u32::MAX, 30_000),
];

#[test]
fn s01_11_3_delay() {
    for &(n, ms) in DELAYS {
        assert_eq!(delay(n), Duration::from_millis(ms), "n={n}");
    }
}

#[test]
fn s01_11_3_delay_is_monotonic() {
    for n in 0..64u32 {
        assert!(delay(n) <= delay(n + 1), "n={n}");
    }
}

/// (interval since the previous overflow in ms, consecutive)
#[rustfmt::skip]
const INTERVALS: &[(i64, bool)] = &[
    (0, true),
    (3_000, true),
    (3_001, false),
    (300_000, false),
    // A clock that went back reads as "close", or the wait would collapse to zero.
    (-1, true),
    (-300_000, true),
];

#[test]
fn s01_11_3_is_consecutive() {
    for &(ms, expected) in INTERVALS {
        assert_eq!(is_consecutive(ms), expected, "interval={ms}ms");
    }
}

#[rustfmt::skip]
const THROTTLED: &[(u32, bool)] = &[
    (0, false),
    (1, false),
    (2, true),
    (3, true),
    (u32::MAX, true),
];

#[test]
fn s01_11_3_is_throttled() {
    for &(n, expected) in THROTTLED {
        assert_eq!(is_throttled(n), expected, "n={n}");
    }
}

#[test]
fn s01_11_3_constants() {
    assert_eq!(WINDOW_MS, 3_000);
    assert_eq!(CEILING, Duration::from_secs(30));
    assert_eq!(THROTTLE_AFTER, 2);
}
