//! Spec 06 §12.1 `perf.log` line. A negative elapsed time (rejected by the C# log) cannot be a
//! `Duration`. Not applicable here: "20 concurrent records keep 20 lines" and swallowed write
//! failures (the executor serializes the appends).
use std::time::Duration;

use flexdir_core::persist::{perf_line, PerfPoint};

const AT: &str = "2026-08-05T09:00:00+09:00";

/// §12.1 budgets (point, name, budget ms)
#[rustfmt::skip]
const BUDGETS: &[(PerfPoint, &str, u64)] = &[
    (PerfPoint::ColdStart, "ColdStart", 1500),
    (PerfPoint::WindowShown, "WindowShown", 100),
    (PerfPoint::FirstItem, "FirstItem", 150),
];

#[test]
fn s06_12_1_budgets() {
    for &(point, name, ms) in BUDGETS {
        assert_eq!(point.name(), name);
        assert_eq!(point.budget(), Duration::from_millis(ms), "{name}");
    }
}

/// §12.1 테스트 입력 (point, elapsed µs, line without the time)
#[rustfmt::skip]
const LINES: &[(PerfPoint, u64, &str)] = &[
    (PerfPoint::ColdStart, 812_000, "ColdStart\t812\t1500\tok"),
    (PerfPoint::FirstItem, 400_000, "FirstItem\t400\t150\tover"),
    (PerfPoint::WindowShown, 42_000, "WindowShown\t42\t100\tok"),
    (PerfPoint::FirstItem, 0, "FirstItem\t0\t150\tok"),
    // Derived from code: equal is ok, and the verdict uses the time before truncation.
    (PerfPoint::FirstItem, 150_000, "FirstItem\t150\t150\tok"),
    (PerfPoint::FirstItem, 150_001, "FirstItem\t150\t150\tover"),
    (PerfPoint::ColdStart, 1_500_999, "ColdStart\t1500\t1500\tover"),
];

#[test]
fn s06_12_1_line() {
    for &(point, micros, rest) in LINES {
        assert_eq!(
            perf_line(AT, point, Duration::from_micros(micros)),
            format!("{AT}\t{rest}\r\n"),
            "{point:?} {micros}µs"
        );
    }
}
