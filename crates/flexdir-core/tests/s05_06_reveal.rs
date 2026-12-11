//! Spec 05 `## 포커스 규칙` (6th `##` heading), "포커스 따라 스크롤": the smallest scroll
//! that shows the line holding a slot. When to call it (focus or rename target changed, pending
//! name) is `update::input`.
//!
//! C# scrolls in whole items (`ScrollUnit=Item`); core scrolls in pixels, so "shows the line"
//! is the smallest pixel change rather than snapping to a line boundary.
use flexdir_core::viewmode::{grid, reveal, ViewMode, Viewport};

use ViewMode::{Details, List, Tiles};

/// (mode, viewport w×h, scroll offset, slots, header slots, slot to show, new offset)
type Row = (
    ViewMode,
    (f32, f32),
    (f32, f32),
    usize,
    &'static [usize],
    usize,
    (f32, f32),
);

#[rustfmt::skip]
const CASES: &[Row] = &[
    (Details, (400.0, 280.0), (0.0, 0.0), 100, &[], 5, (0.0, 0.0)),
    (Details, (400.0, 280.0), (0.0, 0.0), 100, &[], 10, (0.0, 28.0)),
    (Details, (400.0, 280.0), (0.0, 120.0), 100, &[], 2, (0.0, 56.0)),
    (Details, (400.0, 280.0), (0.0, 120.0), 100, &[], 4, (0.0, 112.0)),
    (Details, (400.0, 280.0), (0.0, 0.0), 100, &[], 99, (0.0, 2520.0)),
    // the whole line, margins included, comes into view
    (Tiles, (700.0, 400.0), (0.0, 0.0), 25, &[], 24, (0.0, 140.0)),
    (Tiles, (700.0, 400.0), (0.0, 300.0), 25, &[], 4, (0.0, 60.0)),
    (List, (700.0, 78.0), (0.0, 0.0), 25, &[], 24, (1424.0, 0.0)),
    // a line taller than the viewport aligns its top
    (Details, (400.0, 10.0), (0.0, 0.0), 100, &[], 3, (0.0, 84.0)),
    // grouped Details: headers 28 at slots 0 and 3
    (Details, (400.0, 50.0), (0.0, 0.0), 6, &[0, 3], 4, (0.0, 90.0)),
    (Details, (400.0, 50.0), (0.0, 100.0), 6, &[0, 3], 3, (0.0, 84.0)),
];

#[test]
fn s05_06_reveal_the_focused_line() {
    for &(mode, (w, h), offset, n, headers, slot, expected) in CASES {
        let v = Viewport {
            size: (w, h),
            offset,
        };
        let g = grid(mode, &v, n, headers);
        assert_eq!(
            reveal(&g, &v, slot),
            expected,
            "{mode:?} {w}×{h} at {offset:?}, headers {headers:?}, slot {slot}"
        );
    }
}
