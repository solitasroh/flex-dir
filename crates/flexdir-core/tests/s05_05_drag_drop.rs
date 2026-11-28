//! Spec 05 `## 드래그앤드롭` (5th `##` heading): when a press has left its starting point.
//! Drop effects and targets are in `s03_14_file_ops.rs`, the drag payload in `s05_04_mouse.rs`.
use flexdir_core::update::input::{logical_drag_threshold, past_drag_threshold};
use flexdir_core::viewmode::Point;

const fn p(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// Beyond the system drag distance on either axis, never at it. The origin is (0,0), as in
/// the C# test: a scaled distance like 3.2 is not exact in binary, and `(100 + 3.2) - 100`
/// lands just past it.
#[test]
fn s05_05_a_drag_starts_beyond_the_threshold() {
    #[rustfmt::skip]
    const CASES: &[((f32, f32), Point, bool)] = &[
        ((4.0, 4.0), p(0.0, 0.0), false),
        ((4.0, 4.0), p(4.0, 4.0), false),
        ((4.0, 4.0), p(5.0, 0.0), true),
        ((4.0, 4.0), p(0.0, -5.0), true),
        ((4.0, 4.0), p(-4.0, -4.0), false),
        // 125 % scaling: 4 physical pixels are 3.2 logical
        ((3.2, 3.2), p(3.2, 3.2), false),
        ((3.2, 3.2), p(4.2, 0.0), true),
    ];
    for &(threshold, to, starts) in CASES {
        assert_eq!(
            past_drag_threshold(p(0.0, 0.0), to, threshold),
            starts,
            "{threshold:?} {to:?}"
        );
    }
}

/// Spec 05 선택 사각형: the threshold is in logical coordinates, the system's distance in
/// device pixels divided by the display scale.
#[test]
fn s05_05_the_system_distance_becomes_logical_units() {
    type Row = ((i32, i32), f32, (f32, f32));
    #[rustfmt::skip]
    const CASES: &[Row] = &[
        ((4, 4), 1.0,  (4.0, 4.0)),
        ((4, 4), 1.25, (3.2, 3.2)),
        ((6, 6), 1.5,  (4.0, 4.0)),
        ((4, 2), 2.0,  (2.0, 1.0)),
    ];
    for &(pixels, scale, logical) in CASES {
        assert_eq!(
            logical_drag_threshold(pixels, scale),
            logical,
            "{pixels:?} at {scale}"
        );
    }
}
