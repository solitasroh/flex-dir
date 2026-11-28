//! Window-level layout arithmetic. Spec 04 §1 (split geometry); 05 분할 배치, 툴바 접기,
//! 창 동작 (maximized margin, bringing an off-screen window back).
//!
//! Widths that depend on the screen design (the toolbar's usable width, natural widths of its
//! items) are arguments; only values the spec fixes as behavior are constants here.
use crate::viewmode::Rect;

pub const SPLITTER: f32 = 6.0;
pub const MIN_COLUMN_WIDTH: f32 = 320.0;
pub const MIN_ROW_HEIGHT: f32 = 120.0;
pub const MIN_PANE_AREA_WIDTH: f32 = MIN_COLUMN_WIDTH + SPLITTER + MIN_COLUMN_WIDTH;
pub const TREE_DEFAULT_WIDTH: f32 = 220.0;
pub const WINDOW_DEFAULT_SIZE: (f32, f32) = (1280.0, 800.0);
pub const WINDOW_MIN_SIZE: (f32, f32) = (900.0, 560.0);
pub const CAPTION_HEIGHT: f32 = 32.0;
/// Natural widths the toolbar fold counts with (spec 05 툴바 접기): a button or dropdown,
/// `···` included, and a separator.
pub const TOOL_BUTTON_WIDTH: f32 = 32.0;
pub const TOOL_SEPARATOR_WIDTH: f32 = 9.0;

/// A place on the fixed 3×3 pane grid: columns [left, splitter, right], rows [top, splitter,
/// bottom].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub row: u8,
    pub row_span: u8,
    pub col: u8,
    pub col_span: u8,
}

/// Where everything sits for one split count. `None` is hidden, never removed: a hidden pane
/// keeps its tabs and scroll position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    pub panes: [Option<Cell>; 4],
    pub columns_splitter: Option<Cell>,
    pub rows_splitter: Option<Cell>,
}

const fn at(row: u8, row_span: u8, col: u8, col_span: u8) -> Option<Cell> {
    Some(Cell {
        row,
        row_span,
        col,
        col_span,
    })
}

/// Indexed by split count − 1. Growing the split never moves a pane to another column.
#[rustfmt::skip]
pub const SPLITS: [Split; 4] = [
    Split { panes: [at(0, 3, 0, 3), None, None, None],
        columns_splitter: None, rows_splitter: None },
    Split { panes: [at(0, 3, 0, 1), at(0, 3, 2, 1), None, None],
        columns_splitter: at(0, 3, 1, 1), rows_splitter: None },
    Split { panes: [at(0, 3, 0, 1), at(0, 1, 2, 1), at(2, 1, 2, 1), None],
        columns_splitter: at(0, 3, 1, 1), rows_splitter: at(1, 1, 2, 1) },
    Split { panes: [at(0, 1, 0, 1), at(0, 1, 2, 1), at(2, 1, 2, 1), at(2, 1, 0, 1)],
        columns_splitter: at(0, 3, 1, 1), rows_splitter: at(1, 1, 0, 3) },
];

pub fn split_count(requested: i32) -> u8 {
    requested.clamp(1, 4) as u8
}

pub fn split(requested: i32) -> &'static Split {
    &SPLITS[usize::from(split_count(requested)) - 1]
}

/// Ratio after a splitter drag ends: front / (front + back), 0.5 when that is not finite.
pub fn splitter_ratio(front: f32, back: f32) -> f64 {
    let ratio = f64::from(front) / (f64::from(front) + f64::from(back));
    if ratio.is_finite() {
        ratio
    } else {
        0.5
    }
}

/// Splitter ratios stay in [0.15, 0.85]. Not `f64::clamp`: NaN would pass through it and one
/// pane would vanish.
pub fn clamp_ratio(ratio: f64) -> f64 {
    const MIN: f64 = 0.15;
    const MAX: f64 = 0.85;
    if (MIN..=MAX).contains(&ratio) {
        ratio
    } else if ratio > MAX {
        MAX
    } else {
        MIN
    }
}

/// (tree column, splitter column) widths. A hidden tree takes no room at all.
pub fn tree_columns(visible: bool, width: f32) -> (f32, f32) {
    if !visible {
        return (0.0, 0.0);
    }
    let usable = if width.is_finite() && width > 0.0 {
        width
    } else {
        TREE_DEFAULT_WIDTH
    };
    (usable, SPLITTER)
}

/// Narrowest a column edge drag or autofit leaves a Details column (spec 05 컬럼 경계 끌기).
/// The pane clamps again to its own range (spec 03 §24).
pub const COLUMN_EDGE_MIN: f32 = 32.0;

/// The width while a column edge is dragged: the width at the start plus how far the pointer
/// is from where it started, not a sum of per-move steps (the handle moves with the edge, so
/// steps come back with the opposite sign). NaN is the minimum too.
pub fn column_drag_width(start_width: f32, start_x: f32, x: f32) -> f32 {
    (start_width + (x - start_x)).max(COLUMN_EDGE_MIN)
}

/// Double click on a column edge: the widest of the measured header and visible cells, plus
/// 2. Measurements that are not a positive finite width are dropped; with none left the
/// width does not change.
pub fn autofit_width(measured: &[f32]) -> Option<f32> {
    measured
        .iter()
        .copied()
        .filter(|w| w.is_finite() && *w > 0.0)
        .reduce(f32::max)
        .map(|w| (w + 2.0).max(COLUMN_EDGE_MIN))
}

/// Which toolbar items fold. `items` are (fold rank, natural width) in declaration order,
/// right-aligned ones included and `···` left out. Rank 0 never folds; the lowest rank folds
/// first and a rank folds as one group. Nothing folds while everything fits (`f32::INFINITY`
/// always fits); once folding starts `more` (the `···` width) comes off the budget. When the
/// ranks run out the toolbar overflows.
pub fn fold_toolbar(items: &[(u8, f32)], available: f32, more: f32) -> Vec<bool> {
    let mut folded = vec![false; items.len()];
    let mut remaining: f32 = items.iter().map(|&(_, w)| w).sum();
    if remaining <= available {
        return folded;
    }
    let budget = available - more;
    let mut ranks: Vec<u8> = items.iter().map(|&(r, _)| r).filter(|&r| r > 0).collect();
    ranks.sort_unstable();
    ranks.dedup();
    for rank in ranks {
        for (fold, &(r, w)) in folded.iter_mut().zip(items) {
            if r == rank {
                *fold = true;
                remaining -= w;
            }
        }
        if remaining <= budget {
            break;
        }
    }
    folded
}

/// X where the right-aligned group (known folders, `···`) starts. When the two groups would
/// overlap the left one wins and the right one is clipped.
pub fn right_group_start(left_end: f32, total: f32, right_width: f32) -> f32 {
    left_end.max(total - right_width)
}

/// Physical pixels on the virtual screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Where a window that touches no monitor goes: centred in the primary work area, shrunk to
/// fit it. Halves truncate toward zero.
pub fn fit_onscreen(window: ScreenRect, work: ScreenRect) -> ScreenRect {
    let w = window.w.min(work.w);
    let h = window.h.min(work.h);
    let centre =
        |start: i32, room: i32, size: i32| (f64::from(start) + f64::from(room - size) / 2.0) as i32;
    ScreenRect {
        x: centre(work.x, work.w, w),
        y: centre(work.y, work.h, h),
        w,
        h,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// How far the window sticks out past the work area on each edge, never negative.
pub fn overflow(window: Rect, work: Rect) -> Edges {
    Edges {
        left: (work.x - window.x).max(0.0),
        top: (work.y - window.y).max(0.0),
        right: (window.x + window.w - (work.x + work.w)).max(0.0),
        bottom: (window.y + window.h - (work.y + work.h)).max(0.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Margin around the window content.
    pub margin: Edges,
    /// Height of the caption (drag) band.
    pub caption_height: f32,
}

/// A maximized window with resize borders is larger than the work area by the border width;
/// the content is pulled back by that much and the caption band grows by the top part.
/// Logical pixels.
pub fn maximized_frame(maximized: bool, window: Rect, work: Rect) -> Frame {
    let margin = if maximized {
        overflow(window, work)
    } else {
        Edges::default()
    };
    Frame {
        margin,
        caption_height: CAPTION_HEIGHT + margin.top,
    }
}
