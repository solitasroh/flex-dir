//! Spec 03 §5, scroll position across a same-folder update (refresh, watcher merge).
//!
//! C# keeps scroll by not resetting the list: the offset, counted in items, survives and is only
//! clamped to the new extent. So an entry arriving above the first visible line pushes the rows
//! down one line rather than the view following the old first entry. Inferred from WPF item
//! scrolling, not measured.
use flexdir_core::item::ListOp;
use flexdir_core::viewmode::{anchor_after, grid, ViewMode, Viewport};

use ViewMode::{Details, List};

/// (mode, viewport w×h, scroll offset before, edit script, slots after, offset after)
type Row = (
    ViewMode,
    (f32, f32),
    (f32, f32),
    &'static [ListOp],
    usize,
    (f32, f32),
);

#[rustfmt::skip]
const CASES: &[Row] = &[
    (Details, (400.0, 280.0), (0.0, 560.0), &[ListOp::Insert(0)], 101, (0.0, 560.0)),
    // the deciding row: at the top, a new first entry is shown, not scrolled past
    (Details, (400.0, 280.0), (0.0, 0.0), &[ListOp::Insert(0)], 101, (0.0, 0.0)),
    (Details, (400.0, 280.0), (0.0, 2520.0), &[ListOp::Remove(0)], 50, (0.0, 1120.0)),
    (Details, (400.0, 280.0), (0.0, 2520.0), &[ListOp::Remove(0)], 5, (0.0, 0.0)),
    (List, (700.0, 78.0), (1000.0, 0.0), &[ListOp::Insert(0)], 25, (1000.0, 0.0)),
    (List, (700.0, 78.0), (1000.0, 0.0), &[ListOp::Remove(0)], 10, (244.0, 0.0)),
];

#[test]
fn s03_05_scroll_offset_survives_an_update() {
    for &(mode, (w, h), offset, ops, n, expected) in CASES {
        let v = Viewport {
            size: (w, h),
            offset,
        };
        let after = grid(mode, &v, n, &[]);
        assert_eq!(
            anchor_after(ops, &after, &v),
            expected,
            "{mode:?} {w}×{h} at {offset:?}, ops {ops:?}, {n} slots after"
        );
    }
}
