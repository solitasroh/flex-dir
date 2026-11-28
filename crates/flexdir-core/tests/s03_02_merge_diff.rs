//! Spec 03 §2.4 (merge path): the per-row edit script from the old list to the new one.
use std::sync::Arc;

use flexdir_core::item::{diff, Entry, Flags, ListOp, RowTexts};
use flexdir_core::text::WStr;

use ListOp::{Insert, Move, Remove, Replace};

fn entry(name: &str) -> Arc<Entry> {
    let empty: Arc<str> = Arc::from("");
    let texts = RowTexts {
        size: empty.clone(),
        modified: empty.clone(),
        type_name: empty,
    };
    Arc::new(Entry::new(WStr::from(name), 0, None, Flags::NONE, texts))
}

/// `old` is a list of names; `new` names an old row by its name, or a fresh row with `name*`.
fn lists(old: &[&str], new: &[&str]) -> (Vec<Arc<Entry>>, Vec<Arc<Entry>>) {
    let old_rows: Vec<Arc<Entry>> = old.iter().map(|n| entry(n)).collect();
    let new_rows = new
        .iter()
        .map(|n| match n.strip_suffix('*') {
            Some(fresh) => entry(fresh),
            None => old_rows
                .iter()
                .find(|e| e.name.raw().to_display() == *n)
                .cloned()
                .unwrap_or_else(|| entry(n)),
        })
        .collect();
    (old_rows, new_rows)
}

fn replay(old: &[Arc<Entry>], new: &[Arc<Entry>], ops: &[ListOp]) -> Vec<Arc<Entry>> {
    let mut rows = old.to_vec();
    for op in ops {
        match *op {
            Remove(i) => {
                rows.remove(i);
            }
            Insert(i) => rows.insert(i, new[i].clone()),
            Move { from, to } => {
                let r = rows.remove(from);
                rows.insert(to, r);
            }
            Replace(i) => rows[i] = new[i].clone(),
        }
    }
    rows
}

type Names = &'static [&'static str];

/// (old names, new names, edit script)
#[rustfmt::skip]
const CASES: &[(Names, Names, &[ListOp])] = &[
    // Nothing changed: no notification at all.
    (&["a", "b", "c"], &["a", "b", "c"], &[]),
    // Emptied: individual removes, from the back.
    (&["a", "b", "c"], &[], &[Remove(2), Remove(1), Remove(0)]),
    // A new row goes to its sorted place, not the end.
    (&["a", "c"], &["a", "b", "c"], &[Insert(1)]),
    (&["a", "b", "c"], &["c", "a", "b"], &[Move { from: 2, to: 0 }]),
    (&["a", "b"], &["a", "b*"], &[Replace(1)]),
    (&["a", "b"], &["b*", "a"], &[Move { from: 1, to: 0 }, Replace(0)]),
    (&["a", "b", "c"], &["a", "d", "c"], &[Remove(1), Insert(1)]),
    (&[], &["a", "b"], &[Insert(0), Insert(1)]),
    // Names match case-insensitively; a new spelling is a new row instance.
    (&["a"], &["A"], &[Replace(0)]),
    // Derived: case duplicates (SMB) in the old list end as trailing removes.
    (&["a", "A"], &["a"], &[Remove(1)]),
];

#[test]
fn s03_2_4_merge_diff() {
    for &(old, new, expected) in CASES {
        let (old_rows, new_rows) = lists(old, new);
        let ops = diff(&old_rows, &new_rows);
        assert_eq!(ops, expected, "{old:?} -> {new:?}");
        let rows = replay(&old_rows, &new_rows, &ops);
        assert!(
            rows.len() == new_rows.len()
                && rows.iter().zip(&new_rows).all(|(a, b)| Arc::ptr_eq(a, b)),
            "{old:?} -> {new:?} replay"
        );
    }
}
