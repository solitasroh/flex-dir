//! Spec 05 `## 뷰별 배치 수치` (10th `##` heading): where each item sits, what a click hits,
//! and which slots the screen materializes.
//!
//! Click hits use the item without its margin: the C# item `Border` is the hit-testable
//! element (MainWindow.xaml:968-1025), so a click in a margin is an empty-space click.
use flexdir_core::viewmode::{
    cell_rect, grid, hit_test, viewport_usable, visible_window, Point, Rect, ViewMode, Viewport,
    GROUP_HEADER_HEIGHT,
};

use ViewMode::{Details, LargeIcons, List, Tiles};

fn vp(w: f32, h: f32, y: f32) -> Viewport {
    Viewport {
        size: (w, h),
        offset: (0.0, y),
    }
}
const fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

/// (reported item-area size, may replace the viewport). ViewportSyncTests.cs:21-38.
#[rustfmt::skip]
const USABLE: &[((f32, f32), bool)] = &[
    ((1000.0, 600.0), true),
    ((0.5, 0.5), true),
    ((0.0, 600.0), false),
    ((1000.0, 0.0), false),
    ((-1.0, 600.0), false),
    ((f32::NAN, 600.0), false),
    ((1000.0, f32::INFINITY), false),
];

#[test]
fn s05_10_only_a_usable_size_is_taken() {
    for &(size, expected) in USABLE {
        assert_eq!(viewport_usable(size), expected, "size {size:?}");
    }
}

const TILE: f32 = 700.0 / 3.0;

/// (mode, viewport, slots, header slots, slot, item rect in content coordinates)
type CellRow = (ViewMode, (f32, f32), usize, &'static [usize], usize, Rect);

#[rustfmt::skip]
const CELLS: &[CellRow] = &[
    (Details, (400.0, 280.0), 8, &[], 0, r(0.0, 0.0, 400.0, 28.0)),
    (Details, (400.0, 280.0), 8, &[], 3, r(0.0, 84.0, 400.0, 28.0)),
    (List, (400.0, 78.0), 8, &[], 0, r(0.0, 0.0, 220.0, 26.0)),
    (List, (400.0, 78.0), 8, &[], 4, r(236.0, 26.0, 220.0, 26.0)),
    // Tiles share the line width out equally, minus the 8 right margin
    (Tiles, (700.0, 400.0), 8, &[], 0, r(0.0, 2.0, TILE - 8.0, 56.0)),
    (Tiles, (700.0, 400.0), 8, &[], 4, r(TILE, 62.0, TILE - 8.0, 56.0)),
    (Tiles, (700.0, 400.0), 8, &[], 7, r(TILE, 122.0, TILE - 8.0, 56.0)),
    (LargeIcons, (496.0, 300.0), 8, &[], 5, r(124.0, 152.0, 116.0, 140.0)),
    // grouped Details: headers at slots 0 and 3
    (Details, (400.0, 280.0), 6, &[0, 3], 0, r(0.0, 0.0, 400.0, 28.0)),
    (Details, (400.0, 280.0), 6, &[0, 3], 1, r(0.0, 28.0, 400.0, 28.0)),
    (Details, (400.0, 280.0), 6, &[0, 3], 2, r(0.0, 56.0, 400.0, 28.0)),
    (Details, (400.0, 280.0), 6, &[0, 3], 3, r(0.0, 84.0, 400.0, 28.0)),
    (Details, (400.0, 280.0), 6, &[0, 3], 4, r(0.0, 112.0, 400.0, 28.0)),
];

#[test]
fn s05_10_cell_rects() {
    assert_eq!(GROUP_HEADER_HEIGHT, 28.0);
    for &(mode, (w, h), n, headers, slot, expected) in CELLS {
        let g = grid(mode, &vp(w, h, 0.0), n, headers);
        assert_eq!(
            cell_rect(&g, slot),
            expected,
            "{mode:?} {w}×{h}, headers {headers:?}, slot {slot}"
        );
    }
}

/// (mode, viewport, slots, header slots, content point, slot hit)
type HitRow = (
    ViewMode,
    (f32, f32),
    usize,
    &'static [usize],
    (f32, f32),
    Option<usize>,
);

#[rustfmt::skip]
const HITS: &[HitRow] = &[
    (Details, (400.0, 280.0), 5, &[], (10.0, 30.0), Some(1)),
    (Details, (400.0, 280.0), 5, &[], (10.0, 28.0), Some(1)),
    (Details, (400.0, 280.0), 5, &[], (399.0, 27.5), Some(0)),
    (Details, (400.0, 280.0), 5, &[], (400.0, 10.0), None),
    (Details, (400.0, 280.0), 5, &[], (10.0, -1.0), None),
    (Details, (400.0, 280.0), 5, &[], (10.0, 200.0), None),
    // margins are empty space
    (Tiles, (700.0, 400.0), 8, &[], (10.0, 1.0), None),
    (Tiles, (700.0, 400.0), 8, &[], (10.0, 2.0), Some(0)),
    (Tiles, (700.0, 400.0), 8, &[], (230.0, 30.0), None),
    (Tiles, (700.0, 400.0), 8, &[], (240.0, 30.0), Some(1)),
    (Tiles, (700.0, 400.0), 8, &[], (10.0, 59.0), None),
    (Tiles, (700.0, 400.0), 8, &[], (10.0, 62.0), Some(3)),
    (Tiles, (700.0, 400.0), 8, &[], (699.0, 30.0), None),
    (Tiles, (700.0, 400.0), 8, &[], (10.0, 182.0), None),
    (LargeIcons, (496.0, 300.0), 5, &[], (120.0, 10.0), None),
    (LargeIcons, (496.0, 300.0), 5, &[], (130.0, 10.0), Some(1)),
    (LargeIcons, (496.0, 300.0), 5, &[], (10.0, 2.0), None),
    (LargeIcons, (496.0, 300.0), 5, &[], (10.0, 160.0), Some(4)),
    (LargeIcons, (496.0, 300.0), 5, &[], (130.0, 160.0), None),
    (LargeIcons, (500.0, 300.0), 5, &[], (498.0, 10.0), None),
    (List, (400.0, 78.0), 8, &[], (225.0, 5.0), None),
    (List, (400.0, 78.0), 8, &[], (237.0, 5.0), Some(3)),
    (List, (400.0, 78.0), 8, &[], (10.0, 52.0), Some(2)),
    (List, (400.0, 78.0), 8, &[], (10.0, 78.0), None),
    // grouped Details: a header is a slot too (the caller toggles the group)
    (Details, (400.0, 280.0), 6, &[0, 3], (10.0, 27.0), Some(0)),
    (Details, (400.0, 280.0), 6, &[0, 3], (10.0, 28.0), Some(1)),
    (Details, (400.0, 280.0), 6, &[0, 3], (10.0, 88.0), Some(3)),
    (Details, (400.0, 280.0), 6, &[0, 3], (10.0, 112.0), Some(4)),
    (Details, (400.0, 280.0), 6, &[0, 3], (10.0, 168.0), None),
];

#[test]
fn s05_10_hit_test() {
    for &(mode, (w, h), n, headers, (x, y), expected) in HITS {
        let g = grid(mode, &vp(w, h, 0.0), n, headers);
        assert_eq!(
            hit_test(&g, Point { x, y }),
            expected,
            "{mode:?} {w}×{h}, headers {headers:?}, at ({x}, {y})"
        );
    }
}

/// (mode, viewport w×h, scroll offset, slots, header slots, materialized slots).
/// Visible lines plus one line of overscan on each side.
type WindowRow = (
    ViewMode,
    (f32, f32),
    f32,
    usize,
    &'static [usize],
    std::ops::Range<usize>,
);

#[rustfmt::skip]
const WINDOWS: &[WindowRow] = &[
    (Details, (400.0, 280.0), 0.0, 100, &[], 0..11),
    (Details, (400.0, 280.0), 120.0, 100, &[], 3..16),
    (Details, (400.0, 280.0), 2520.0, 100, &[], 89..100),
    (Details, (400.0, 280.0), 0.0, 5, &[], 0..5),
    (Tiles, (700.0, 400.0), 0.0, 25, &[], 0..24),
    (LargeIcons, (496.0, 300.0), 148.0, 25, &[], 0..20),
    (Details, (400.0, 60.0), 35.0, 6, &[0, 3], 0..5),
    (Details, (0.0, 0.0), 0.0, 100, &[], 0..0),
    (Details, (400.0, 280.0), 0.0, 0, &[], 0..0),
];

#[test]
fn s05_10_visible_window() {
    for (mode, (w, h), y, n, headers, expected) in WINDOWS.iter().cloned() {
        let v = vp(w, h, y);
        let g = grid(mode, &v, n, headers);
        assert_eq!(
            visible_window(&g, &v),
            expected,
            "{mode:?} {w}×{h} at {y}, {n} slots"
        );
    }
}

#[test]
fn s05_10_visible_window_of_the_list_view_runs_sideways() {
    let v = Viewport {
        size: (700.0, 78.0),
        offset: (300.0, 0.0),
    };
    let g = grid(List, &v, 25, &[]);
    // columns at 236: visible 1..5 (x 300..1000), overscan 0..6, three per column
    assert_eq!(visible_window(&g, &v), 0..18);
}
