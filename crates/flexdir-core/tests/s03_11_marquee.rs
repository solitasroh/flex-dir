//! Spec 03 §11.2 and spec 05 `### 선택 사각형` (under `## 마우스 동작`, 4th `##` heading).
//!
//! The marquee is in viewport coordinates, so its start stays put when the wheel scrolls the
//! content under it (05 uncertain 12, kept). An item counts with its margin: the C# marquee
//! takes the largest element per item, the cell's `ContentPresenter`, which includes it.
//! Combining hits with the original selection (Shift/Ctrl) works on names: `selection`.
use flexdir_core::viewmode::{
    grid, marquee_clip, marquee_rect, slots_in, Point, Rect, ViewMode, Viewport,
};

use ViewMode::{Details, List, Tiles};

const fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

#[test]
fn s03_11_2_rectangle_is_normalized() {
    let from = Point { x: 40.0, y: 60.0 };
    let to = Point { x: 10.0, y: 20.0 };
    assert_eq!(marquee_rect(from, to), r(10.0, 20.0, 30.0, 40.0));
    assert_eq!(marquee_rect(to, from), r(10.0, 20.0, 30.0, 40.0));
}

/// (marquee, list size, drawn rectangle)
#[rustfmt::skip]
const CLIP: &[(Rect, (f32, f32), Option<Rect>)] = &[
    (r(10.0, 20.0, 30.0, 40.0), (200.0, 200.0), Some(r(10.0, 20.0, 30.0, 40.0))),
    (r(50.0, 60.0, 400.0, 400.0), (200.0, 200.0), Some(r(50.0, 60.0, 150.0, 140.0))),
    (r(-20.0, -30.0, 50.0, 70.0), (200.0, 200.0), Some(r(0.0, 0.0, 30.0, 40.0))),
    (r(300.0, 300.0, 50.0, 50.0), (200.0, 200.0), None),
    // derived: WPF `Rect.Intersect` keeps an edge-touching rectangle with zero width
    (r(200.0, 10.0, 10.0, 10.0), (200.0, 200.0), Some(r(200.0, 10.0, 0.0, 10.0))),
];

#[test]
fn s05_04_drawn_rectangle_is_clipped_to_the_list() {
    for &(marquee, size, expected) in CLIP {
        assert_eq!(
            marquee_clip(marquee, size),
            expected,
            "marquee {marquee:?}, list {size:?}"
        );
    }
}

/// (mode, viewport w×h, scroll offset, slots, header slots, marquee in viewport coordinates, slots hit)
type Row = (
    ViewMode,
    (f32, f32),
    (f32, f32),
    usize,
    &'static [usize],
    Rect,
    &'static [usize],
);

#[rustfmt::skip]
const HITS: &[Row] = &[
    (Details, (400.0, 240.0), (0.0, 0.0), 20, &[], r(10.0, 30.0, 50.0, 20.0), &[1, 2]),
    // edges touch inclusively, as `Rect.IntersectsWith`
    (Details, (400.0, 240.0), (0.0, 0.0), 20, &[], r(10.0, 24.0, 5.0, 0.0), &[0, 1]),
    (Details, (400.0, 240.0), (0.0, 100.0), 20, &[], r(0.0, 0.0, 10.0, 10.0), &[4]),
    // only what is on screen: row 10 starts at the bottom edge, nothing below it is reached
    (Details, (400.0, 240.0), (0.0, 0.0), 20, &[], r(0.0, 200.0, 10.0, 400.0), &[8, 9]),
    // margins belong to the item
    (Tiles, (700.0, 400.0), (0.0, 0.0), 8, &[], r(228.0, 10.0, 2.0, 2.0), &[0]),
    (Tiles, (700.0, 400.0), (0.0, 0.0), 8, &[], r(0.0, 58.5, 1.0, 1.0), &[0]),
    (List, (400.0, 66.0), (0.0, 0.0), 8, &[], r(220.0, 0.0, 10.0, 66.0), &[3, 4, 5]),
    // group headers are not items
    (Details, (400.0, 240.0), (0.0, 0.0), 6, &[0, 3], r(0.0, 0.0, 400.0, 240.0), &[1, 2, 4, 5]),
    (Details, (400.0, 240.0), (0.0, 0.0), 20, &[], r(500.0, 0.0, 10.0, 10.0), &[]),
];

#[test]
fn s03_11_2_items_under_the_rectangle() {
    for &(mode, (w, h), offset, n, headers, marquee, expected) in HITS {
        let v = Viewport {
            size: (w, h),
            offset,
        };
        let g = grid(mode, &v, n, headers);
        assert_eq!(
            slots_in(&g, &v, marquee),
            expected,
            "{mode:?} {w}×{h} at {offset:?}, headers {headers:?}, marquee {marquee:?}"
        );
    }
}
