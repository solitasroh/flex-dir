//! Spec 05 `## 툴바 접기` (8th `##` heading).
//!
//! A mismatched ranks/widths length (C# throws) cannot be expressed: each item is one pair.
use flexdir_core::layout::{fold_toolbar, right_group_start};

/// (items as (fold rank, natural width), available, `···` width, folded per item)
type Row = (&'static [(u8, f32)], f32, f32, &'static [bool]);

const SMALL: &[(u8, f32)] = &[(0, 50.0), (1, 30.0), (2, 30.0)];

#[rustfmt::skip]
const RULES: &[Row] = &[
    (SMALL, 200.0, 10.0, &[false, false, false]),
    (SMALL, 110.0, 10.0, &[false, false, false]),
    (SMALL, 100.0, 10.0, &[false, true, false]),
    (SMALL, 70.0, 10.0, &[false, true, true]),
    (&[(0, 50.0), (0, 50.0)], 40.0, 10.0, &[false, false]),
    (&[(0, 50.0), (1, 30.0), (1, 30.0)], 105.0, 10.0, &[false, true, true]),
    (SMALL, 100.0, 25.0, &[false, true, true]),
    (&[(0, 500.0), (1, 300.0), (2, 300.0)], f32::INFINITY, 10.0, &[false, false, false]),
    (&[(0, 100.0), (1, 20.0)], 50.0, 5.0, &[false, true]),
    (&[], 100.0, 10.0, &[]),
];

#[test]
fn s05_08_fold_rules() {
    for &(items, available, more, expected) in RULES {
        assert_eq!(
            fold_toolbar(items, available, more),
            expected,
            "items {items:?}, available {available}, more {more}"
        );
    }
}

/// Toolbar before the external tools existed (ToolbarOverflowPanelTests.cs:123-171).
#[rustfmt::skip]
const OLD_TOOLBAR: &[(u8, f32)] = &[
    (0, 32.0), (0, 32.0), (0, 32.0), (0, 9.0), (0, 32.0),
    (3, 9.0), (3, 32.0), (3, 32.0), (3, 32.0), (3, 32.0),
    (2, 9.0), (2, 32.0),
    (0, 32.0),
];

/// The current toolbar: spec 05 table, total 420, `···` 32.
#[rustfmt::skip]
const TOOLBAR: &[(u8, f32)] = &[
    (0, 32.0), (0, 32.0), (0, 32.0), (0, 9.0), (0, 32.0),
    (1, 9.0), (1, 32.0), (1, 32.0),
    (3, 9.0), (3, 32.0), (3, 32.0), (3, 32.0), (3, 32.0),
    (2, 9.0), (2, 32.0),
    (0, 32.0),
];

const F: bool = false;
const T: bool = true;

#[rustfmt::skip]
const REAL: &[Row] = &[
    (OLD_TOOLBAR, 400.0, 32.0, &[F, F, F, F, F, F, F, F, F, F, F, F, F]),
    (OLD_TOOLBAR, 340.0, 32.0, &[F, F, F, F, F, F, F, F, F, F, T, T, F]),
    (OLD_TOOLBAR, 260.0, 32.0, &[F, F, F, F, F, T, T, T, T, T, T, T, F]),
    (OLD_TOOLBAR, 200.0, 32.0, &[F, F, F, F, F, T, T, T, T, T, T, T, F]),
    (TOOLBAR, 500.0, 32.0, &[F, F, F, F, F, F, F, F, F, F, F, F, F, F, F, F]),
    (TOOLBAR, 400.0, 32.0, &[F, F, F, F, F, T, T, T, F, F, F, F, F, F, F, F]),
    (TOOLBAR, 360.0, 32.0, &[F, F, F, F, F, T, T, T, F, F, F, F, F, T, T, F]),
    (TOOLBAR, 300.0, 32.0, &[F, F, F, F, F, T, T, T, T, T, T, T, T, T, T, F]),
    // spec 05 boundaries: 420 ≥ A ≥ 379 folds the tools, 379 > A ≥ 338 adds grouping
    (TOOLBAR, 420.0, 32.0, &[F, F, F, F, F, F, F, F, F, F, F, F, F, F, F, F]),
    (TOOLBAR, 419.0, 32.0, &[F, F, F, F, F, T, T, T, F, F, F, F, F, F, F, F]),
    (TOOLBAR, 379.0, 32.0, &[F, F, F, F, F, T, T, T, F, F, F, F, F, F, F, F]),
    (TOOLBAR, 378.0, 32.0, &[F, F, F, F, F, T, T, T, F, F, F, F, F, T, T, F]),
    (TOOLBAR, 338.0, 32.0, &[F, F, F, F, F, T, T, T, F, F, F, F, F, T, T, F]),
    (TOOLBAR, 337.0, 32.0, &[F, F, F, F, F, T, T, T, T, T, T, T, T, T, T, F]),
];

#[test]
fn s05_08_fold_the_real_toolbar() {
    for &(items, available, more, expected) in REAL {
        assert_eq!(
            fold_toolbar(items, available, more),
            expected,
            "{} items, available {available}",
            items.len()
        );
    }
}

#[test]
fn s05_08_navigation_and_known_folders_never_fold() {
    for available in [400.0, 360.0, 300.0, 200.0, 100.0, 1.0] {
        let folded = fold_toolbar(TOOLBAR, available, 32.0);
        for i in [0, 1, 2, 3, 4, 15] {
            assert!(!folded[i], "item {i} folded at available {available}");
        }
    }
}

/// (left group end, toolbar width, right group width, right group start x)
#[rustfmt::skip]
const RIGHT_GROUP: &[(f32, f32, f32, f32)] = &[
    (169.0, 400.0, 64.0, 336.0),
    // too narrow: the left group wins, the right group is clipped
    (300.0, 320.0, 64.0, 300.0),
];

#[test]
fn s05_08_right_aligned_group() {
    for &(left_end, total, right, expected) in RIGHT_GROUP {
        assert_eq!(
            right_group_start(left_end, total, right),
            expected,
            "left end {left_end}, total {total}, right {right}"
        );
    }
}
