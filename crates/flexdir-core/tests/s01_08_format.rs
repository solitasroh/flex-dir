//! Spec 01 §8.1-§8.2: size and modified-date column strings, and the N0 count.
use std::panic::catch_unwind;

use flexdir_core::item::format::{self, count, modified, size};
use flexdir_core::item::{Culture, TimeZone, UtcTicks};

fn invariant() -> Culture {
    Culture {
        group_separator: ",".into(),
        decimal_separator: ".".into(),
        date_separator: "/".into(),
        time_separator: ":".into(),
        short_date: "MM/dd/yyyy".into(),
        short_time: "HH:mm".into(),
        am: "AM".into(),
        pm: "PM".into(),
    }
}

/// Every separator differs from the invariant one, so a hard-coded separator shows.
fn custom(short_date: &str, short_time: &str) -> Culture {
    Culture {
        group_separator: ".".into(),
        decimal_separator: ",".into(),
        date_separator: "-".into(),
        time_separator: ".".into(),
        short_date: short_date.into(),
        short_time: short_time.into(),
        am: "AMX".into(),
        pm: "PMX".into(),
    }
}

struct Offset(i32);
impl TimeZone for Offset {
    fn offset_minutes_at(&self, _utc: UtcTicks) -> i32 {
        self.0
    }
}

#[rustfmt::skip]
const SIZES: &[(i64, &str)] = &[
    (0, "0 KB"),
    (1, "1 KB"),
    (1023, "1 KB"),
    (1024, "1 KB"),
    (1025, "2 KB"),
    (1_048_575, "1,024 KB"),
    (1_048_576, "1.0 MB"),
    (1_048_577, "1.0 MB"),
    (1_572_864, "1.5 MB"),
    (1_073_741_823, "1,024.0 MB"),
    (1_073_741_824, "1.0 GB"),
    (1_610_612_736, "1.5 GB"),
    // Derived from code: exact decimal division, no TB unit.
    (i64::MAX, "8,589,934,592.0 GB"),
    (213 * 1024 * 1024 * 1024, "213.0 GB"),
];

#[test]
fn s01_8_1_size() {
    for &(bytes, expected) in SIZES {
        assert_eq!(size(bytes, false, &invariant()), expected, "{bytes}");
    }
}

#[test]
fn s01_8_1_size_uses_the_culture_separators() {
    let c = custom("", "");
    assert_eq!(size(1_048_575, false, &c), "1.024 KB");
    assert_eq!(size(1_073_741_823, false, &c), "1.024,0 MB");
}

#[test]
fn s01_8_1_folders_have_no_size() {
    for bytes in [0, 4096, -1] {
        assert_eq!(size(bytes, true, &invariant()), "", "folder of {bytes}");
    }
}

#[test]
fn s01_8_1_negative_size_is_a_bug() {
    for bytes in [-1, i64::MIN] {
        assert!(
            catch_unwind(|| size(bytes, false, &invariant())).is_err(),
            "{bytes} formatted"
        );
    }
}

#[rustfmt::skip]
const COUNTS: &[(u64, &str)] = &[
    (0, "0"),
    (232, "232"),
    (1_204, "1,204"),
    (12_345, "12,345"),
    (1_234_567, "1,234,567"),
];

#[test]
fn s01_8_3_count() {
    for &(n, expected) in COUNTS {
        assert_eq!(count(n, &invariant()), expected, "{n}");
    }
    assert_eq!(count(1_234_567, &custom("", "")), "1.234.567");
}

/// (total, selected, selected bytes, status text)
#[rustfmt::skip]
const SUMMARIES: &[(u64, u64, i64, &str)] = &[
    (232, 3, 1_258_291, "232개 중 3개 선택 \u{00B7} 1.2 MB"),
    (10, 2, 0, "10개 중 2개 선택 \u{00B7} 0 KB"),
    (12_345, 1_204, 1, "12,345개 중 1,204개 선택 \u{00B7} 1 KB"),
    (232, 0, 0, "항목 232개"),
];

#[test]
fn s01_8_3_status_summary() {
    let c = invariant();
    assert_eq!(format::items(232, &c), "항목 232개");
    assert_eq!(format::items(1_204, &c), "항목 1,204개");
    assert_eq!(format::items(0, &c), "항목 0개");
    assert_eq!(format::reading(1_204, &c), "항목 1,204개 읽는 중\u{2026}");
    assert_eq!(format::EMPTY_FOLDER, "빈 폴더");
    assert_eq!(
        format::free_space(213 * 1024 * 1024 * 1024, &c),
        "여유 공간 213.0 GB"
    );
    for &(total, selected, bytes, expected) in SUMMARIES {
        assert_eq!(
            format::selection(total, selected, bytes, &c),
            expected,
            "{total} {selected} {bytes}"
        );
    }
    assert_ne!(format::reading(5, &c), format::items(5, &c));
    assert!(!format::items(5, &c).contains('\u{00B7}'));
}

/// 2026-08-03T15:30:47Z as .NET ticks (`DateTimeOffset.UtcTicks`).
const AUG_3: i64 = 639_213_678_470_000_000;

#[rustfmt::skip]
const MODIFIED: &[(i32, &str)] = &[
    (9 * 60, "08/04/2026 00:30"),
    (-5 * 60, "08/03/2026 10:30"),
    (0, "08/03/2026 15:30"),
];

#[test]
fn s01_8_2_modified() {
    for &(offset, expected) in MODIFIED {
        let text = modified(Some(UtcTicks(AUG_3)), &Offset(offset), &invariant());
        assert_eq!(text, expected, "offset {offset}");
        assert!(!text.contains("47"), "seconds shown: {text}");
    }
}

#[test]
fn s01_8_2_unknown_time_is_empty() {
    for offset in [-12 * 60, 0, 14 * 60] {
        assert_eq!(modified(None, &Offset(offset), &invariant()), "");
    }
}

/// UTC instants used by the pattern rows, as .NET ticks.
const JAN_5: i64 = 639_031_684_290_000_000; // 2026-01-05T00:07:09Z
const NOV_25: i64 = 633_947_472_000_000_000; // 2009-11-25T12:00:00Z
const YEAR_9: i64 = 2_551_719_000_000_000; // 0009-02-01T09:05:00Z

// Expected strings measured with .NET 10 `DateTime.ToString(pattern, culture)` on a clone of
// the invariant culture with the `custom` separators and designators, at offset 0.
/// (short date, short time, UTC ticks, expected)
#[rustfmt::skip]
const PATTERNS: &[(&str, &str, i64, &str)] = &[
    ("MM/dd/yyyy", "HH:mm", AUG_3, "08-03-2026 15.30"),
    ("yy/M/d", "tt h:mm", AUG_3, "26-8-3 PMX 3.30"),
    ("yy/M/d", "tt h:mm", JAN_5, "26-1-5 AMX 12.07"),
    ("yyyy-MM-dd", "hh:mm tt", NOV_25, "2009-11-25 12.00 PMX"),
    ("y/M", "t h:mm", NOV_25, "9-11 P 12.00"),
    ("yyy", "H:mm", YEAR_9, "009 9.05"),
    ("yyyyy", "h:m:s", JAN_5, "02026 12.7.9"),
    ("d.M.yyyy", "'at' HH\\:mm", AUG_3, "3.8.2026 at 15:30"),
    ("\"x\"yyyy", "HHH", JAN_5, "x2026 00"),
    ("%d", "hhh", AUG_3, "3 03"),
    ("ddMMyyyy", "HH:mm:ss", JAN_5, "05012026 00.07.09"),
    ("ttt", "mmm", AUG_3, "PMX 30"),
    ("a b c", "sss", AUG_3, "a b c 47"),
];

#[test]
fn s01_8_2_short_patterns_follow_dotnet() {
    for &(date, time, ticks, expected) in PATTERNS {
        let c = custom(date, time);
        assert_eq!(
            modified(Some(UtcTicks(ticks)), &Offset(0), &c),
            expected,
            "{date:?} {time:?}"
        );
    }
}
