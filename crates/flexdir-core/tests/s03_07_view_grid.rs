//! Spec 03 §7: how the four views pack items into lines.
//!
//! §7.2 "same row-list instance while the count per line holds" is the bridge's model reuse;
//! here it is the equal `per_line`.
use flexdir_core::viewmode::{grid, spec, Fill, ViewMode, Viewport, Width, VIEW_MODES};

use ViewMode::{Details, LargeIcons, List, Tiles};

fn vp(w: f32, h: f32) -> Viewport {
    Viewport {
        size: (w, h),
        offset: (0.0, 0.0),
    }
}

/// (mode, fill, item width, item height, margin l/t/r/b, icon px) — the §7.1 table.
type Dims = (ViewMode, Fill, Width, f32, [f32; 4], u32);

#[rustfmt::skip]
const DIMENSIONS: &[Dims] = &[
    (Details,    Fill::RowsThenDown,     Width::Line,           24.0,  [0.0, 0.0, 0.0, 0.0],  16),
    (List,       Fill::ColumnsThenRight, Width::Fixed(200.0),   22.0,  [0.0, 0.0, 12.0, 0.0], 16),
    (Tiles,      Fill::RowsThenDown,     Width::AtLeast(220.0), 56.0,  [0.0, 2.0, 8.0, 2.0],  32),
    (LargeIcons, Fill::RowsThenDown,     Width::Fixed(116.0),   140.0, [0.0, 4.0, 8.0, 4.0],  96),
];

#[test]
fn s03_07_1_dimension_table() {
    assert_eq!(VIEW_MODES.len(), DIMENSIONS.len());
    for &(mode, fill, width, height, margin, icon) in DIMENSIONS {
        let s = spec(mode);
        assert_eq!(s.fill, fill, "{mode:?} fill");
        assert_eq!(s.width, width, "{mode:?} width");
        assert_eq!(s.height, height, "{mode:?} height");
        assert_eq!(s.margin, margin, "{mode:?} margin");
        assert_eq!(s.icon_px, icon, "{mode:?} icon");
    }
}

/// (mode, viewport w×h, items per line)
#[rustfmt::skip]
const PER_LINE: &[(ViewMode, (f32, f32), usize)] = &[
    (Tiles, (684.0, 400.0), 3),
    (Tiles, (683.0, 400.0), 2),
    (Tiles, (228.0, 400.0), 1),
    (Tiles, (10.0, 400.0), 1),
    (LargeIcons, (496.0, 300.0), 4),
    (LargeIcons, (495.0, 300.0), 3),
    (LargeIcons, (700.0, 300.0), 5),
    (List, (400.0, 66.0), 3),
    (List, (400.0, 65.0), 2),
    (List, (400.0, 0.0), 1),
    // §7.1: Details is always one; the first 0×0 viewport gives one everywhere
    (Details, (400.0, 240.0), 1),
    (Details, (0.0, 0.0), 1),
    (Tiles, (0.0, 0.0), 1),
    (LargeIcons, (0.0, 0.0), 1),
    (List, (0.0, 0.0), 1),
];

#[test]
fn s03_07_2_items_per_line() {
    for &(mode, (w, h), expected) in PER_LINE {
        let g = grid(mode, &vp(w, h), 10, &[]);
        assert_eq!(g.per_line, expected, "{mode:?} {w}×{h}");
    }
}

/// (mode, viewport, items, (per line, lines)). Tiles 700 with 8 items is rows [3, 3, 2].
type LineRow = (ViewMode, (f32, f32), usize, (usize, usize));

#[rustfmt::skip]
const LINES: &[LineRow] = &[
    (Tiles, (700.0, 400.0), 8, (3, 3)),
    (Tiles, (750.0, 400.0), 8, (3, 3)),
    (Tiles, (912.0, 400.0), 8, (4, 2)),
    (Tiles, (700.0, 400.0), 4, (3, 2)),
    // derived: empty list has no lines; Details lines are items
    (Tiles, (700.0, 400.0), 0, (3, 0)),
    (Details, (400.0, 240.0), 25, (1, 25)),
];

#[test]
fn s03_07_2_lines() {
    for &(mode, (w, h), n, expected) in LINES {
        let g = grid(mode, &vp(w, h), n, &[]);
        assert_eq!(
            (g.per_line, g.lines),
            expected,
            "{mode:?} {w}×{h}, {n} items"
        );
    }
}

/// (mode, viewport, items, header slots, content size). Derived from the §7.1 pitches.
type ContentRow = (ViewMode, (f32, f32), usize, &'static [usize], (f32, f32));

#[rustfmt::skip]
const CONTENT: &[ContentRow] = &[
    (Details, (400.0, 240.0), 25, &[], (400.0, 600.0)),
    (List, (700.0, 66.0), 25, &[], (9.0 * 212.0, 66.0)),
    (Tiles, (700.0, 400.0), 25, &[], (700.0, 9.0 * 60.0)),
    (LargeIcons, (496.0, 300.0), 25, &[], (496.0, 7.0 * 148.0)),
    // grouped Details: headers are 28, rows 24
    (Details, (400.0, 240.0), 10, &[0, 4], (400.0, 8.0 * 24.0 + 2.0 * 28.0)),
    // headers mean nothing outside Details
    (Tiles, (700.0, 400.0), 25, &[0, 4], (700.0, 9.0 * 60.0)),
];

#[test]
fn s03_07_content_size() {
    for &(mode, (w, h), n, headers, expected) in CONTENT {
        let g = grid(mode, &vp(w, h), n, headers);
        assert_eq!(
            g.content, expected,
            "{mode:?} {w}×{h}, {n} slots, headers {headers:?}"
        );
    }
}
