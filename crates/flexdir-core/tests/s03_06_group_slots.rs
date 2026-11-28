//! Spec 03 §6.2: the slot list of grouped Details (group headers mixed with entries).
//!
//! The labels come from `item::group_label`; whether to group at all (a group key, Details,
//! a non-empty list) is the caller's.
use std::collections::HashSet;

use flexdir_core::text::WStr;
use flexdir_core::viewmode::{group_slots, GroupHeader, Slot};

use Slot::{Entry, Header};

/// (label per entry in list order, collapsed labels, headers as (label, count, collapsed, slot), slots)
type Row = (
    &'static [&'static str],
    &'static [&'static str],
    &'static [(&'static str, usize, bool, usize)],
    &'static [Slot],
);

#[rustfmt::skip]
const CASES: &[Row] = &[
    (&["폴더", "MD", "PNG", "PNG", "TXT", "TXT", "TXT"], &[],
        &[("폴더", 1, false, 0), ("MD", 1, false, 2), ("PNG", 2, false, 4), ("TXT", 3, false, 7)],
        &[Header(0), Entry(0), Header(1), Entry(1), Header(2), Entry(2), Entry(3), Header(3), Entry(4), Entry(5), Entry(6)]),
    // a collapsed group keeps its header and count, drops its rows
    (&["폴더", "MD", "PNG", "PNG", "TXT", "TXT", "TXT"], &["PNG"],
        &[("폴더", 1, false, 0), ("MD", 1, false, 2), ("PNG", 2, true, 4), ("TXT", 3, false, 5)],
        &[Header(0), Entry(0), Header(1), Entry(1), Header(2), Header(3), Entry(4), Entry(5), Entry(6)]),
    // collapsed labels compare ordinally (PaneViewModel.cs:369)
    (&["MD", "MD"], &["md"],
        &[("MD", 2, false, 0)],
        &[Header(0), Entry(0), Entry(1)]),
    (&["A", "B"], &["A", "B"],
        &[("A", 1, true, 0), ("B", 1, true, 1)],
        &[Header(0), Header(1)]),
    (&[], &[], &[], &[]),
];

#[test]
fn s03_06_2_group_headers_and_rows() {
    for &(labels, collapsed, headers, slots) in CASES {
        let labels: Vec<WStr> = labels.iter().map(|&l| WStr::from(l)).collect();
        let collapsed: HashSet<WStr> = collapsed.iter().map(|&l| WStr::from(l)).collect();
        let expected: Vec<GroupHeader> = headers
            .iter()
            .map(|&(label, count, collapsed, slot)| GroupHeader {
                label: WStr::from(label),
                count,
                collapsed,
                slot,
            })
            .collect();
        let (got_headers, got_slots) = group_slots(&labels, &collapsed);
        assert_eq!(
            got_headers, expected,
            "labels {labels:?}, collapsed {collapsed:?}"
        );
        assert_eq!(
            got_slots, slots,
            "labels {labels:?}, collapsed {collapsed:?}"
        );
    }
}
