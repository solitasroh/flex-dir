//! Spec 03 §9.1: keyboard focus destinations, over navigable items (collapsed groups left out
//! by the caller). Items are a00, a01, … in name order, so index i is a0i.
//!
//! The Shift and Ctrl rows move focus like a plain key; only their destination is here. What
//! they do to the selection (range from the anchor, or nothing) is `update::input`.
use flexdir_core::viewmode::{grid, step, Move, ViewMode, Viewport};

use Move::{Down, End, Home, Left, PageDown, PageUp, Right, Up};
use ViewMode::{Details, LargeIcons, List, Tiles};

/// (mode, viewport w×h, navigable items, focus before, keys, focus after each key)
type Row = (
    ViewMode,
    (f32, f32),
    usize,
    Option<usize>,
    &'static [Move],
    &'static [usize],
);

#[rustfmt::skip]
const CASES: &[Row] = &[
    (Details, (400.0, 240.0), 8, None, &[Down], &[0]),
    (Details, (400.0, 240.0), 8, None, &[End], &[7]),
    (Details, (400.0, 240.0), 8, None, &[Down, Down, Down, Up], &[0, 1, 2, 1]),
    (Details, (400.0, 240.0), 8, None, &[Down, Right, Left], &[0, 0, 0]),
    (Tiles, (700.0, 400.0), 8, None, &[Down, Down, Down], &[0, 3, 6]),
    (Tiles, (700.0, 400.0), 8, None, &[End, Down], &[7, 7]),
    (Tiles, (700.0, 400.0), 8, Some(5), &[Down], &[7]),
    (Tiles, (700.0, 400.0), 8, Some(1), &[Up], &[1]),
    (Tiles, (700.0, 400.0), 8, Some(0), &[Left, Right, Right, Right], &[0, 1, 2, 3]),
    (List, (400.0, 66.0), 8, Some(0), &[Down, Right, Left, Up], &[1, 4, 1, 0]),
    (List, (400.0, 66.0), 8, None, &[End, Right], &[7, 7]),
    (Details, (400.0, 240.0), 25, Some(0), &[PageDown, PageUp], &[10, 0]),
    (List, (700.0, 66.0), 25, Some(0), &[PageDown, PageUp], &[9, 0]),
    (Tiles, (700.0, 400.0), 25, Some(0), &[PageDown, PageUp], &[18, 0]),
    (LargeIcons, (496.0, 300.0), 25, Some(0), &[PageDown, PageUp], &[8, 0]),
    (Details, (400.0, 240.0), 8, Some(0), &[PageDown], &[7]),
    // Shift+↓ ↓, Shift+↓ in three tile columns, Ctrl+↓: destinations only
    (Details, (400.0, 240.0), 8, Some(0), &[Down, Down], &[1, 2]),
    (Tiles, (700.0, 400.0), 8, Some(0), &[Down], &[3]),
    (Details, (400.0, 240.0), 8, Some(0), &[Down], &[1]),
    // derived from the §9.1 formula table
    (Details, (400.0, 240.0), 8, Some(0), &[Up], &[0]),
    (Details, (400.0, 240.0), 8, Some(7), &[Down], &[7]),
    (Details, (400.0, 240.0), 8, Some(5), &[Home], &[0]),
    (Details, (400.0, 240.0), 8, None, &[PageDown], &[0]),
    (Tiles, (700.0, 400.0), 8, Some(2), &[Right], &[3]),
    (Tiles, (700.0, 400.0), 8, Some(3), &[Left], &[2]),
    (Tiles, (700.0, 400.0), 8, Some(7), &[Right], &[7]),
    (List, (400.0, 66.0), 8, Some(2), &[Down], &[3]),
    (List, (400.0, 66.0), 8, Some(3), &[Up], &[2]),
    (List, (400.0, 66.0), 8, Some(1), &[Left], &[1]),
    (List, (400.0, 66.0), 8, Some(4), &[Right], &[7]),
    (List, (400.0, 66.0), 8, Some(6), &[Right], &[6]),
    // §7.1: before the first viewport (0×0) a page is one line
    (Details, (0.0, 0.0), 8, Some(0), &[PageDown], &[1]),
    (Tiles, (0.0, 0.0), 8, Some(0), &[PageDown], &[1]),
];

#[test]
fn s03_09_1_focus_destinations() {
    for &(mode, (w, h), n, from, keys, path) in CASES {
        let v = Viewport {
            size: (w, h),
            offset: (0.0, 0.0),
        };
        let g = grid(mode, &v, n, &[]);
        let mut focus = from;
        let mut got = Vec::new();
        for &key in keys {
            focus = step(&g, &v, n, focus, key);
            got.push(focus.expect("non-empty list always lands"));
        }
        assert_eq!(
            got, path,
            "{mode:?} {w}×{h}, {n} items, from {from:?}, keys {keys:?}"
        );
    }
}

#[test]
fn s03_09_1_empty_list_does_nothing() {
    let v = Viewport {
        size: (400.0, 240.0),
        offset: (0.0, 0.0),
    };
    let g = grid(Details, &v, 0, &[]);
    for key in [Down, End, Home, PageDown] {
        assert_eq!(step(&g, &v, 0, None, key), None, "{key:?}");
    }
}
