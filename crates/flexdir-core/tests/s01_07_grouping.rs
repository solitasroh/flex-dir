//! Spec 01 §7: group labels and the group key in front of the sort.
use std::sync::Arc;

use flexdir_core::item::{group_label, with_group_key, Entry, Flags, RowTexts, TimeZone, UtcTicks};
use flexdir_core::sort::{Criterion, SortKey, SortSpec};
use flexdir_core::text::WStr;

use SortKey::{Modified, Name, Size, Type};

/// 2026-08-06T00:00Z as .NET ticks (`DateTimeOffset.UtcTicks`); a Thursday.
const AUG_6: i64 = 639_215_712_000_000_000;
const DAY: i64 = 864_000_000_000;
const HOUR: i64 = 36_000_000_000;
const NOW: UtcTicks = UtcTicks(AUG_6 + 12 * HOUR);

struct Offset(i32);
impl TimeZone for Offset {
    fn offset_minutes_at(&self, _utc: UtcTicks) -> i32 {
        self.0
    }
}
const UTC: Offset = Offset(0);

fn texts() -> RowTexts {
    let empty: Arc<str> = Arc::from("");
    RowTexts {
        size: empty.clone(),
        modified: empty.clone(),
        type_name: empty,
    }
}

fn file(name: &str, size: i64, modified: Option<UtcTicks>) -> Entry {
    Entry::new(WStr::from(name), size, modified, Flags::NONE, texts())
}

fn label(e: &Entry, key: SortKey, tz: &dyn TimeZone) -> String {
    group_label(e, key, NOW, tz).to_display()
}

#[rustfmt::skip]
const NAMES: &[(&str, &str)] = &[
    ("apple.txt", "A"),
    ("Apple.txt", "A"),
    ("zebra.txt", "Z"),
    ("3장.txt", "0-9"),
    ("10.txt", "0-9"),
    ("007.bin", "0-9"),
    ("가나다.txt", "ㄱ"),
    ("까치.txt", "ㄱ"),
    ("나비.txt", "ㄴ"),
    ("하늘.txt", "ㅎ"),
    ("_temp.txt", "_"),
    ("(1).txt", "("),
    ("#tag.txt", "#"),
    // Derived from code: the doubled initials fold into their base consonant.
    ("따옴.txt", "ㄷ"),
    ("빠름.txt", "ㅂ"),
    ("쌀.txt", "ㅅ"),
    ("짜장.txt", "ㅈ"),
    ("힣.txt", "ㅎ"),
];

#[test]
fn s01_7_2_name_labels() {
    for &(name, expected) in NAMES {
        assert_eq!(
            label(&file(name, 0, Some(NOW)), Name, &UTC),
            expected,
            "{name}"
        );
    }
}

// Spec 01 uncertain 3, kept as is: only the first UTF-16 unit counts, so a name starting with
// an emoji gets the lone high surrogate as its label.
#[test]
fn s01_7_2_name_label_is_one_code_unit() {
    let e = file("\u{1F600}a.txt", 0, Some(NOW));
    assert_eq!(group_label(&e, Name, NOW, &UTC).units(), &[0xD83D]);
}

#[rustfmt::skip]
const SIZES: &[(i64, &str)] = &[
    (0, "0 KB"),
    (1, "매우 작음 (0\u{2013}10 KB)"),
    (10_239, "매우 작음 (0\u{2013}10 KB)"),
    (10_240, "작음 (10\u{2013}100 KB)"),
    (102_400, "보통 (100 KB\u{2013}1 MB)"),
    (1_048_576, "큼 (1\u{2013}16 MB)"),
    (16_777_216, "매우 큼 (16\u{2013}128 MB)"),
    (134_217_728, "거대 (128 MB 이상)"),
    // Derived from code: each band ends just below the next boundary; negatives read as 0.
    (102_399, "작음 (10\u{2013}100 KB)"),
    (1_048_575, "보통 (100 KB\u{2013}1 MB)"),
    (16_777_215, "큼 (1\u{2013}16 MB)"),
    (134_217_727, "매우 큼 (16\u{2013}128 MB)"),
    (i64::MAX, "거대 (128 MB 이상)"),
    (-1, "0 KB"),
];

#[test]
fn s01_7_2_size_labels() {
    for &(bytes, expected) in SIZES {
        assert_eq!(
            label(&file("a.bin", bytes, Some(NOW)), Size, &UTC),
            expected,
            "{bytes}"
        );
    }
}

#[rustfmt::skip]
const TYPES: &[(&str, &str)] = &[
    ("a.PNG", "PNG"),
    ("b.png", "PNG"),
    ("report.tar.gz", "GZ"),
    ("Makefile", "확장자 없음"),
    (".bashrc", "확장자 없음"),
];

#[test]
fn s01_7_2_type_labels() {
    for &(name, expected) in TYPES {
        assert_eq!(
            label(&file(name, 0, Some(NOW)), Type, &UTC),
            expected,
            "{name}"
        );
    }
}

#[test]
fn s01_7_2_folders_are_one_group() {
    let folder = Entry::new(
        WStr::from("2026 사진.v2"),
        999_999,
        None,
        Flags::DIRECTORY,
        texts(),
    );
    for key in [Name, Size, Type, Modified] {
        assert_eq!(label(&folder, key, &UTC), "폴더", "{key:?}");
    }
}

/// (modified date in days from 2026-08-06, at 09:00 UTC; label) with now = 2026-08-06 12:00 UTC.
#[rustfmt::skip]
const DATES: &[(i64, &str)] = &[
    (0, "오늘"),
    (1, "오늘"),
    (-1, "어제"),
    (-3, "이번 주"),
    (-4, "지난주"),
    (-10, "지난주"),
    (-11, "지난달"),
    (-36, "지난달"),
    (-37, "올해"),
    (-217, "올해"),
    (-218, "오래 전"),
];

#[test]
fn s01_7_2_modified_labels() {
    for &(days, expected) in DATES {
        let at = UtcTicks(AUG_6 + days * DAY + 9 * HOUR);
        assert_eq!(
            label(&file("a.txt", 0, Some(at)), Modified, &UTC),
            expected,
            "{days} days"
        );
    }
}

// Derived from code: both instants move into the zone before their dates are compared.
#[test]
fn s01_7_2_modified_dates_are_local() {
    let late_evening = file("a.txt", 0, Some(UtcTicks(AUG_6 - 4 * HOUR)));
    assert_eq!(label(&late_evening, Modified, &UTC), "어제");
    assert_eq!(label(&late_evening, Modified, &Offset(9 * 60)), "오늘");
}

/// +60 before 2026-08-06T00:00Z, 0 after: the two instants straddle a clock change.
struct Shift;
impl TimeZone for Shift {
    fn offset_minutes_at(&self, utc: UtcTicks) -> i32 {
        if utc.0 < AUG_6 {
            60
        } else {
            0
        }
    }
}

// Derived from code: each instant converts with its own offset (`TimeZoneInfo.ConvertTime`).
#[test]
fn s01_7_2_each_instant_uses_its_own_offset() {
    let e = file("a.txt", 0, Some(UtcTicks(AUG_6 - HOUR / 2)));
    assert_eq!(label(&e, Modified, &Shift), "오늘");
}

// Spec 01 uncertain 4, kept as is: an unknown time converts like .NET's default 0001-01-01.
// C# throws for zones west of UTC; here it is `오래 전` everywhere.
#[test]
fn s01_7_2_unknown_time_is_long_ago() {
    for offset in [0, 9 * 60, -5 * 60] {
        assert_eq!(
            label(&file("a.txt", 0, None), Modified, &Offset(offset)),
            "오래 전",
            "{offset}"
        );
    }
}

fn spec(criteria: &[(SortKey, bool)]) -> SortSpec {
    SortSpec::new(
        criteria
            .iter()
            .map(|&(key, descending)| Criterion { key, descending })
            .collect(),
    )
    .expect("non-empty")
}

const UP: bool = false;
const DOWN: bool = true;

/// (key, descending)
type Criteria = &'static [(SortKey, bool)];

/// (sort, group key, result)
#[rustfmt::skip]
const KEYED: &[(Criteria, Option<SortKey>, Criteria)] = &[
    (&[(Size, DOWN)], None, &[(Size, DOWN)]),
    (&[(Name, UP)], Some(Type), &[(Type, UP), (Name, UP)]),
    (&[(Size, DOWN)], Some(Size), &[(Size, DOWN), (Size, DOWN)]),
    // Derived from code: the first criterion with the same key gives the direction.
    (&[(Name, UP), (Size, DOWN), (Size, UP)], Some(Size), &[(Size, DOWN), (Name, UP), (Size, DOWN), (Size, UP)]),
    (&[(Name, DOWN)], Some(Modified), &[(Modified, UP), (Name, DOWN)]),
];

#[test]
fn s01_7_3_group_key_leads_the_sort() {
    for &(sort, group, expected) in KEYED {
        assert_eq!(
            with_group_key(&spec(sort), group),
            spec(expected),
            "{sort:?} by {group:?}"
        );
    }
}
