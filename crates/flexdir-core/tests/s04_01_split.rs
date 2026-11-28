//! Spec 04 §1 (split geometry) and spec 05 `## 분할 배치` (7th `##` heading).
use flexdir_core::layout::{
    clamp_ratio, split, split_count, splitter_ratio, tree_columns, Cell, MIN_COLUMN_WIDTH,
    MIN_PANE_AREA_WIDTH, MIN_ROW_HEIGHT, SPLITTER, TREE_DEFAULT_WIDTH,
};

const fn at(row: u8, row_span: u8, col: u8, col_span: u8) -> Option<Cell> {
    Some(Cell {
        row,
        row_span,
        col,
        col_span,
    })
}
const HIDDEN: Option<Cell> = None;

/// (split count, pane 0..3, column splitter, row splitter)
type Row = (i32, [Option<Cell>; 4], Option<Cell>, Option<Cell>);

#[rustfmt::skip]
const PLACEMENT: &[Row] = &[
    (1, [at(0, 3, 0, 3), HIDDEN,          HIDDEN,          HIDDEN],          HIDDEN,          HIDDEN),
    (2, [at(0, 3, 0, 1), at(0, 3, 2, 1), HIDDEN,          HIDDEN],          at(0, 3, 1, 1), HIDDEN),
    (3, [at(0, 3, 0, 1), at(0, 1, 2, 1), at(2, 1, 2, 1), HIDDEN],          at(0, 3, 1, 1), at(1, 1, 2, 1)),
    (4, [at(0, 1, 0, 1), at(0, 1, 2, 1), at(2, 1, 2, 1), at(2, 1, 0, 1)], at(0, 3, 1, 1), at(1, 1, 0, 3)),
];

#[test]
fn s04_01_1_placement_table() {
    for &(count, panes, columns, rows) in PLACEMENT {
        let s = split(count);
        assert_eq!(s.panes, panes, "panes for split {count}");
        assert_eq!(
            s.columns_splitter, columns,
            "column splitter for split {count}"
        );
        assert_eq!(s.rows_splitter, rows, "row splitter for split {count}");
    }
}

#[test]
fn s04_01_1_visible_panes_are_the_first_n() {
    for count in 1..=4 {
        let shown: Vec<bool> = split(count).panes.iter().map(Option::is_some).collect();
        let expected: Vec<bool> = (0..4).map(|i| i < count).collect();
        assert_eq!(shown, expected, "split {count}");
    }
}

/// (requested, split count)
#[rustfmt::skip]
const COUNT: &[(i32, u8)] = &[
    (0, 1),
    (-3, 1),
    (5, 4),
    // derived: in-range values pass through (SplitLayout.cs:95)
    (1, 1),
    (4, 4),
];

#[test]
fn s04_01_2_split_count_is_clamped() {
    for &(requested, expected) in COUNT {
        assert_eq!(split_count(requested), expected, "requested {requested}");
        assert_eq!(
            split(requested),
            split(i32::from(expected)),
            "layout for requested {requested}"
        );
    }
}

#[test]
fn s04_01_1_grid_sizes() {
    assert_eq!(SPLITTER, 6.0);
    assert_eq!(MIN_COLUMN_WIDTH, 320.0);
    assert_eq!(MIN_ROW_HEIGHT, 120.0);
    assert_eq!(
        MIN_PANE_AREA_WIDTH,
        MIN_COLUMN_WIDTH + SPLITTER + MIN_COLUMN_WIDTH
    );
}

/// (stored ratio, clamped). NaN goes to the lower bound (WorkspaceViewModel.cs:1262-1265).
#[rustfmt::skip]
const RATIO_CLAMP: &[(f64, f64)] = &[
    (0.01, 0.15),
    (0.0, 0.15),
    (-3.0, 0.15),
    (0.15, 0.15),
    (0.5, 0.5),
    (0.85, 0.85),
    (0.99, 0.85),
    (12.0, 0.85),
    (f64::NAN, 0.15),
];

#[test]
fn s04_01_7_ratio_is_clamped() {
    for &(value, expected) in RATIO_CLAMP {
        assert_eq!(clamp_ratio(value), expected, "ratio {value}");
    }
}

/// (front size, back size, ratio). Non-finite becomes 0.5.
#[rustfmt::skip]
const RATIO_AFTER_DRAG: &[(f32, f32, f64)] = &[
    (700.0, 300.0, 0.7),
    (320.0, 320.0, 0.5),
    (1.0, 3.0, 0.25),
    (0.0, 0.0, 0.5),
];

#[test]
fn s04_01_7_ratio_after_a_splitter_drag() {
    for &(front, back, expected) in RATIO_AFTER_DRAG {
        let got = splitter_ratio(front, back);
        assert!(
            (got - expected).abs() < 1e-9,
            "({front}, {back}) -> {got}, expected {expected}"
        );
    }
}

/// (tree visible, stored width, (tree column, splitter column)). Spec 05 `### 트리 열`.
#[rustfmt::skip]
const TREE: &[(bool, f32, (f32, f32))] = &[
    (true, 300.0, (300.0, 6.0)),
    (true, 0.0, (TREE_DEFAULT_WIDTH, 6.0)),
    (true, -5.0, (TREE_DEFAULT_WIDTH, 6.0)),
    (true, f32::NAN, (TREE_DEFAULT_WIDTH, 6.0)),
    (false, 300.0, (0.0, 0.0)),
    // derived: infinity is not a usable width either (TreeSync.cs:73 `IsFinite`)
    (true, f32::INFINITY, (TREE_DEFAULT_WIDTH, 6.0)),
];

#[test]
fn s05_07_tree_column() {
    assert_eq!(TREE_DEFAULT_WIDTH, 220.0);
    for &(visible, width, expected) in TREE {
        assert_eq!(
            tree_columns(visible, width),
            expected,
            "visible {visible}, width {width}"
        );
    }
}
