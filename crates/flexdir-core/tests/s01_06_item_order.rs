//! Spec 01 §6: item order.
use std::sync::Arc;

use flexdir_core::item::{Entry, Flags, RowTexts, UtcTicks};
use flexdir_core::sort::{Criterion, ItemOrder, SortKey, SortSpec};
use flexdir_core::text::WStr;

use SortKey::{Modified, Name, Size, Type};

const HOUR: i64 = 36_000_000_000;
const BASE: i64 = 639_000_000_000_000_000;

/// (name, directory, size, modified in hours from a base; `None` = unknown)
type Item = (&'static str, bool, i64, Option<i64>);

const fn file(name: &'static str, size: i64) -> Item {
    (name, false, size, Some(0))
}
const fn dir(name: &'static str, size: i64) -> Item {
    (name, true, size, Some(0))
}

fn entry(&(name, is_dir, size, hours): &Item) -> Arc<Entry> {
    let empty: Arc<str> = Arc::from("");
    let texts = RowTexts {
        size: empty.clone(),
        modified: empty.clone(),
        type_name: empty,
    };
    let flags = if is_dir {
        Flags::DIRECTORY
    } else {
        Flags::NONE
    };
    let modified = hours.map(|h| UtcTicks(BASE + h * HOUR));
    Arc::new(Entry::new(WStr::from(name), size, modified, flags, texts))
}

const UP: bool = false;
const DOWN: bool = true;

/// (items, criteria as (key, descending), folders first, expected order)
type Row = (
    &'static [Item],
    &'static [(SortKey, bool)],
    bool,
    &'static [&'static str],
);

#[rustfmt::skip]
const CASES: &[Row] = &[
    (&[file("a.txt", 0), dir("zz", 0)], &[(Name, UP)], true, &["zz", "a.txt"]),
    (&[file("zz.txt", 0), dir("aa", 0)], &[(Name, DOWN)], true, &["aa", "zz.txt"]),
    (&[dir("a", 0), dir("b", 0), file("x.txt", 0), file("y.txt", 0)], &[(Name, DOWN)], true, &["b", "a", "y.txt", "x.txt"]),
    (&[file("big.bin", 9000), dir("folder", 0), file("small.bin", 1)], &[(Size, DOWN)], true, &["folder", "big.bin", "small.bin"]),
    (&[dir("m", 0), file("a.txt", 0), file("z.txt", 0)], &[(Name, UP)], false, &["a.txt", "m", "z.txt"]),
    (&[file("file10.txt", 0), file("file2.txt", 0), file("file1.txt", 0)], &[(Name, UP)], true, &["file1.txt", "file2.txt", "file10.txt"]),
    (&[file("b.txt", 100), file("a.txt", 100), file("c.txt", 500)], &[(Size, DOWN), (Name, UP)], true, &["c.txt", "a.txt", "b.txt"]),
    (&[file("a.txt", 100), file("b.txt", 100)], &[(Size, UP), (Name, DOWN)], true, &["b.txt", "a.txt"]),
    (&[file("z.txt", 10), file("a.txt", 10)], &[(Size, UP)], true, &["a.txt", "z.txt"]),
    // The final name tie-break never flips with the direction.
    (&[file("z.txt", 10), file("a.txt", 10)], &[(Size, DOWN)], true, &["a.txt", "z.txt"]),
    (&[file("tiny.bin", 1), dir("folder", 999_999)], &[(Size, UP)], false, &["folder", "tiny.bin"]),
    (&[dir("z", 1), dir("a", 900)], &[(Size, UP)], true, &["a", "z"]),
    (&[file("b.bin", 2), file("a.bin", 30)], &[(Size, UP)], true, &["b.bin", "a.bin"]),
    (&[file("a.txt", 0), file("z.doc", 0)], &[(Type, UP)], true, &["z.doc", "a.txt"]),
    (&[file("z.txt", 0), file("a.txt", 0), file("m.txt", 0)], &[(Type, UP)], true, &["a.txt", "m.txt", "z.txt"]),
    (&[file("a.part10", 0), file("b.part2", 0)], &[(Type, UP)], true, &["b.part2", "a.part10"]),
    (&[file("z.TXT", 0), file("a.txt", 0)], &[(Type, UP)], true, &["a.txt", "z.TXT"]),
    (&[("new.txt", false, 0, Some(1)), ("old.txt", false, 0, Some(-1))], &[(Modified, UP)], true, &["old.txt", "new.txt"]),
    (&[("new.txt", false, 0, Some(1)), ("old.txt", false, 0, Some(-1))], &[(Modified, DOWN)], true, &["new.txt", "old.txt"]),
    // §3.1: an unknown time is the earliest one (.NET default 0001-01-01).
    (&[("known.txt", false, 0, Some(-1)), ("unknown.txt", false, 0, None)], &[(Modified, UP)], true, &["unknown.txt", "known.txt"]),
];

fn order(criteria: &[(SortKey, bool)], folders_first: bool) -> ItemOrder {
    let criteria = criteria
        .iter()
        .map(|&(key, descending)| Criterion { key, descending })
        .collect();
    ItemOrder {
        sort: SortSpec::new(criteria).expect("non-empty"),
        folders_first,
        by_location: None,
    }
}

fn sorted(items: &[Item], order: &ItemOrder) -> Vec<String> {
    let mut entries: Vec<Arc<Entry>> = items.iter().map(entry).collect();
    order.sort(&mut entries);
    entries.iter().map(|e| e.name.raw().to_display()).collect()
}

#[test]
fn s01_6_item_order() {
    for &(items, criteria, folders_first, expected) in CASES {
        let order = order(criteria, folders_first);
        assert_eq!(
            sorted(items, &order),
            expected,
            "{criteria:?} folders_first={folders_first}"
        );
        let reversed: Vec<Item> = items.iter().rev().copied().collect();
        assert_eq!(
            sorted(&reversed, &order),
            expected,
            "{criteria:?} from reversed input"
        );
    }
}

#[test]
fn s01_6_default_order_is_name_ascending_folders_first() {
    let order = ItemOrder {
        sort: SortSpec::name_ascending(),
        folders_first: true,
        by_location: None,
    };
    let items = [file("file10.txt", 0), file("file2.txt", 0), dir("sub", 0)];
    assert_eq!(sorted(&items, &order), ["sub", "file2.txt", "file10.txt"]);
}

#[test]
fn s01_6_empty_criteria_are_rejected() {
    assert_eq!(SortSpec::new(Vec::new()), None);
}
