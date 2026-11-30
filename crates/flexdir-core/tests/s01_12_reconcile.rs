//! Spec 01 §12: merging external changes into the list while keeping the selection.
use std::sync::Arc;

use flexdir_core::item::{diff, reconcile, Entry, Flags, ListOp, RowTexts, UtcTicks};
use flexdir_core::location::Location;
use flexdir_core::sort::{ItemOrder, SortSpec};
use flexdir_core::text::{Name, WStr};

/// (name, directory, size)
type Item = (&'static str, bool, i64);

const fn f(name: &'static str) -> Item {
    (name, false, 0)
}
const fn sized(name: &'static str, size: i64) -> Item {
    (name, false, size)
}
const fn dir(name: &'static str) -> Item {
    (name, true, 0)
}

fn entry(&(name, is_dir, size): &Item) -> Arc<Entry> {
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
    Arc::new(Entry::new(
        WStr::from(name),
        size,
        Some(UtcTicks(0)),
        flags,
        texts,
    ))
}

fn order() -> ItemOrder {
    ItemOrder {
        sort: SortSpec::name_ascending(),
        folders_first: true,
        by_location: None,
    }
}

fn name(s: &str) -> Name {
    Name::new(WStr::from(s))
}

fn w(s: &str) -> WStr {
    WStr::from(s)
}

type Names = &'static [&'static str];
type Items = &'static [Item];
type Renames = &'static [(&'static str, &'static str)];

/// (current, selection, reread, removals, renames, resulting list, resulting selection)
#[rustfmt::skip]
const CASES: &[(Items, Names, Items, Names, Renames, Items, Names)] = &[
    (&[f("a.txt"), f("c.txt")], &[], &[f("b.txt")], &[], &[], &[f("a.txt"), f("b.txt"), f("c.txt")], &[]),
    (&[f("a.txt"), f("c.txt")], &[], &[dir("zz")], &[], &[], &[dir("zz"), f("a.txt"), f("c.txt")], &[]),
    (&[sized("a.txt", 1), f("b.txt")], &[], &[sized("a.txt", 4096)], &[], &[], &[sized("a.txt", 4096), f("b.txt")], &[]),
    (&[f("a.txt"), f("b.txt")], &[], &[], &["a.txt"], &[], &[f("b.txt")], &[]),
    (&[f("a.txt"), f("c.txt")], &[], &[], &[], &[("a.txt", "b.txt")], &[f("b.txt"), f("c.txt")], &[]),
    (&[f("report.txt")], &[], &[], &[], &[("report.txt", "report.md")], &[f("report.md")], &[]),
    (&[f("a.txt")], &[], &[sized("b.txt", 7)], &[], &[("a.txt", "b.txt")], &[sized("b.txt", 7)], &[]),
    (&[f("a.txt"), f("c.txt")], &[], &[], &["b.txt"], &[("a.txt", "b.txt")], &[f("c.txt")], &[]),
    (&[f("Report.txt")], &["report.TXT"], &[sized("REPORT.TXT", 12)], &[], &[], &[sized("REPORT.TXT", 12)], &["REPORT.TXT"]),
    (&[f("Report.txt")], &["Report.txt"], &[], &["REPORT.TXT"], &[], &[], &[]),
    (&[f("a.txt"), f("c.txt")], &["a.txt"], &[], &[], &[("a.txt", "b.txt")], &[f("b.txt"), f("c.txt")], &["b.txt"]),
    (&[f("a.txt")], &["a.txt"], &[f("b.txt")], &[], &[("a.txt", "b.txt")], &[f("b.txt")], &["b.txt"]),
    (&[f("a.txt"), f("c.txt")], &["c.txt"], &[], &[], &[("a.txt", "b.txt")], &[f("b.txt"), f("c.txt")], &["c.txt"]),
    (&[f("a.txt"), f("b.txt")], &["a.txt", "b.txt"], &[], &["a.txt"], &[], &[f("b.txt")], &["b.txt"]),
    (&[f("a.txt"), f("b.txt")], &["b.txt"], &[sized("a.txt", 99), f("c.txt")], &["d.txt"], &[], &[sized("a.txt", 99), f("b.txt"), f("c.txt")], &["b.txt"]),
    (&[f("a.txt")], &["a.txt", "ghost.txt"], &[], &[], &[], &[f("a.txt")], &["a.txt"]),
    (&[dir("sub"), f("a.txt"), f("b.txt")], &["b.txt", "sub"], &[], &[], &[], &[dir("sub"), f("a.txt"), f("b.txt")], &["sub", "b.txt"]),
    // Derived from code: a rename chain applies in order.
    (&[f("a.txt")], &["a.txt"], &[], &[], &[("a.txt", "b.txt"), ("b.txt", "c.txt")], &[f("c.txt")], &["c.txt"]),
    // Derived from code: the selection moves even when the old name is not listed.
    (&[f("c.txt")], &["a.txt"], &[f("b.txt")], &[], &[("a.txt", "b.txt")], &[f("b.txt"), f("c.txt")], &["b.txt"]),
    // Derived from code: names differing only in case collapse to the last one, no panic.
    (&[f("a.txt"), f("A.txt")], &[], &[], &[], &[], &[f("A.txt")], &[]),
];

fn shown(entries: &[Arc<Entry>]) -> Vec<(String, bool, i64)> {
    entries
        .iter()
        .map(|e| (e.name.raw().to_display(), e.is_dir(), e.size))
        .collect()
}

/// Applies `ops` to `old` the way the item area would; `Insert`/`Replace` at `i` put `new[i]`.
fn replay(old: &[Arc<Entry>], new: &[Arc<Entry>], ops: &[ListOp]) -> Vec<Arc<Entry>> {
    let mut rows = old.to_vec();
    for op in ops {
        match *op {
            ListOp::Remove(i) => {
                rows.remove(i);
            }
            ListOp::Insert(i) => rows.insert(i, new[i].clone()),
            ListOp::Move { from, to } => {
                let r = rows.remove(from);
                rows.insert(to, r);
            }
            ListOp::Replace(i) => rows[i] = new[i].clone(),
        }
    }
    rows
}

fn same_rows(a: &[Arc<Entry>], b: &[Arc<Entry>]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y))
}

#[test]
fn s01_12_reconcile() {
    for &(current, selection, reread, removals, renames, list, carried) in CASES {
        let current: Vec<Arc<Entry>> = current.iter().map(entry).collect();
        let selection: Vec<Name> = selection.iter().map(|s| name(s)).collect();
        let reread: Vec<Arc<Entry>> = reread.iter().map(entry).collect();
        let removals: Vec<WStr> = removals.iter().map(|s| w(s)).collect();
        let renames: Vec<(WStr, WStr)> = renames.iter().map(|&(o, n)| (w(o), w(n))).collect();
        let r = reconcile(&current, &selection, reread, &removals, &renames, &order());
        let expected: Vec<(String, bool, i64)> = list
            .iter()
            .map(|&(n, d, s)| (n.to_string(), d, s))
            .collect();
        assert_eq!(shown(&r.entries), expected, "{current:?} list");
        let got: Vec<String> = r.selection.iter().map(|n| n.raw().to_display()).collect();
        assert_eq!(got, carried, "{current:?} selection");
        assert!(
            same_rows(&replay(&current, &r.entries, &r.ops), &r.entries),
            "{current:?} ops {:?}",
            r.ops
        );
    }
}

#[test]
fn s01_12_renamed_entry_takes_the_new_extension_and_location() {
    let current = vec![entry(&f("report.txt"))];
    let renames = vec![(w("report.txt"), w("report.md"))];
    let r = reconcile(&current, &[], Vec::new(), &[], &renames, &order());
    let e = &r.entries[0];
    assert_eq!(e.ext.raw().to_display(), "md");
    let docs = Location::parse(w("C:\\Docs").units()).expect("valid");
    let at = docs.child_of_listing(&e.name).expect("child");
    assert_eq!(at.display().to_display(), "C:\\Docs\\report.md");
}

// Spec 03 §4.3-8: a reread row whose content did not change keeps its old instance, so the
// merge sends no replace for it.
#[test]
fn s03_4_3_unchanged_reread_keeps_the_old_row() {
    let current: Vec<Arc<Entry>> = [f("a.txt"), sized("b.txt", 5)].iter().map(entry).collect();
    let reread = vec![entry(&f("a.txt")), entry(&sized("b.txt", 6))];
    let r = reconcile(&current, &[], reread, &[], &[], &order());
    assert!(Arc::ptr_eq(&r.entries[0], &current[0]), "a.txt replaced");
    assert!(!Arc::ptr_eq(&r.entries[1], &current[1]), "b.txt kept stale");
    assert_eq!(r.ops, [ListOp::Replace(1)]);
}

// Derived from code: content equality is ordinal on the name (C# record equality).
#[test]
fn s01_12_same_content_is_case_sensitive_on_the_name() {
    let a = entry(&f("a.txt"));
    assert!(a.same_content(&entry(&f("a.txt"))));
    assert!(!a.same_content(&entry(&f("A.txt"))));
    assert!(!a.same_content(&entry(&sized("a.txt", 1))));
    assert!(!a.same_content(&entry(&dir("a.txt"))));
}

#[test]
fn s01_12_diff_is_used_by_reconcile() {
    let current: Vec<Arc<Entry>> = [f("a.txt"), f("c.txt")].iter().map(entry).collect();
    let r = reconcile(&current, &[], vec![entry(&f("b.txt"))], &[], &[], &order());
    assert_eq!(r.ops, diff(&current, &r.entries));
    assert_eq!(r.ops, [ListOp::Insert(1)]);
}
