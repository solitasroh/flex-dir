//! Spec 02 §19.6 `usage.log`. Expectations come from `FileUsageLog` itself
//! (`tools/persist-probe` at tag v1.0.1): `fixtures/persist/usage` and `golden/usage/written.log`.
//!
//! Not applicable here (the executor appends and remembers the day): "a new instance on the
//! same day" beyond what `usage_last_day` decides, the state folder being a file, a null or
//! blank directory, a cancelled token.
use std::fs;
use std::path::Path;

use flexdir_core::item::UtcTicks;
use flexdir_core::persist::{iso_local, usage_last_day, usage_line};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/persist");

/// `yyyy-MM-ddTHH:mm:sszzz` (UTC ticks, offset minutes, text). Ticks are .NET's: 100 ns
/// since 0001-01-01 UTC.
#[rustfmt::skip]
const ISO: &[(i64, i32, &str)] = &[
    (639_214_848_000_000_000, 540, "2026-08-05T09:00:00+09:00"),
    (639_215_928_050_000_000, -330, "2026-08-06T00:30:05-05:30"),
    (639_217_439_990_000_000, 0, "2026-08-07T23:59:59+00:00"),
    (639_220_225_910_000_000, 540, "2026-08-11T14:23:11+09:00"),
    // Derived from the format: leap day, both ends of the range, offsets across a year end,
    // fractions of a second dropped.
    (638_448_443_990_000_000, 60, "2024-02-29T23:59:59+01:00"),
    (0, 0, "0001-01-01T00:00:00+00:00"),
    (3_155_378_975_999_999_999, 0, "9999-12-31T23:59:59+00:00"),
    (639_027_720_000_000_000, 840, "2026-01-01T00:00:00+14:00"),
    (639_028_620_000_000_000, -720, "2025-12-31T23:00:00-12:00"),
    (639_214_848_009_999_999, 540, "2026-08-05T09:00:00+09:00"),
];

#[test]
fn s02_19_6_line_time_format() {
    for &(ticks, offset, text) in ISO {
        assert_eq!(
            iso_local(UtcTicks(ticks), offset),
            text,
            "{ticks} {offset:+}"
        );
    }
}

#[test]
fn s02_19_6_line() {
    assert_eq!(
        usage_line("2026-08-05T09:00:00+09:00"),
        "2026-08-05T09:00:00+09:00\r\n"
    );
}

/// The three lines `FileUsageLog` wrote for 5 (twice), 6 and 7 August.
#[test]
fn s02_19_6_matches_csharp_output() {
    let written = fs::read(Path::new(FIXTURES).join("golden/usage/written.log")).unwrap();
    let lines: String = ISO[..3]
        .iter()
        .map(|&(ticks, offset, _)| usage_line(&iso_local(UtcTicks(ticks), offset)))
        .collect();
    assert_eq!(lines.as_bytes(), written.as_slice());
}

/// Each case file followed by a record on 2026-08-05: the store appends exactly when the
/// file's last day is not that day.
#[test]
fn s02_19_6_last_day_matches_csharp_store() {
    let dir = Path::new(FIXTURES).join("usage");
    let expected = fs::read_to_string(dir.join("expected.tsv")).unwrap();
    let mut seen = 0;
    for line in expected.lines() {
        let (name, outcome) = line.split_once('\t').unwrap();
        let bytes = fs::read(dir.join("cases").join(name)).unwrap();
        let appended = usage_last_day(&bytes).as_deref() != Some("2026-08-05");
        assert_eq!(format!("appended={appended}"), outcome, "{name}");
        seen += 1;
    }
    assert_eq!(seen, fs::read_dir(dir.join("cases")).unwrap().count());
}

/// `DateOnly.TryParseExact(.., "yyyy-MM-dd")` on the first 10 units (line, day).
#[rustfmt::skip]
const DAYS: &[(&str, Option<&str>)] = &[
    ("2026-08-05T09:00:00+09:00", Some("2026-08-05")),
    ("2024-02-29", Some("2024-02-29")),
    ("2000-02-29", Some("2000-02-29")),
    ("1900-02-29", None),
    ("2023-02-29", None),
    ("2026-04-31", None),
    ("2026-13-01", None),
    ("2026-00-10", None),
    ("2026-01-00", None),
    ("0000-01-01", None),
    ("0001-01-01", Some("0001-01-01")),
    ("9999-12-31", Some("9999-12-31")),
    ("2026-8-05xx", None),
    ("2026/08/05", None),
    ("short", None),
];

#[test]
fn s02_19_6_last_day_parse() {
    for &(line, day) in DAYS {
        assert_eq!(usage_last_day(line.as_bytes()).as_deref(), day, "{line}");
    }
}
