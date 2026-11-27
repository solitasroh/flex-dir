//! View modes and the geometry of the item area. Spec 03 §6.3, §7, §9.1, §11.2, 05 뷰별 배치.
//!
//! Core owns the item-area geometry. Cell sizes are fixed per mode, so hit testing,
//! marquee, arrow/page moves, the visible window (virtualization), scroll-into-view and
//! drop targets are arithmetic here. Slint draws the cells core places.

/// Logical pixels (Slint `px` == WPF DIP).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Px(pub f32);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewMode {
    Details,
    List,
    Tiles,
    LargeIcons,
}

/// Which way cells fill: Details/Tiles/LargeIcons fill rows and scroll vertically;
/// List fills columns and scrolls horizontally. Navigation math is generic over this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    RowsThenDown,
    ColumnsThenRight,
}

/// One row per mode. A fifth mode is one variant + one row here + one cell template in Slint.
pub struct ViewModeSpec {
    pub mode: ViewMode,
    /// Name written to view-state.json `mode` (spec 02 §19.5). See `persist` for 5th-mode rule.
    pub json: &'static str,
    /// Written to `mode` when `json` is new, so the C# app (rollback) still reads the file;
    /// the real name then goes to `modeEx`. `None` for the four original modes.
    pub legacy_json: Option<&'static str>,
    pub label: &'static str,
    pub glyph: char,
    pub fill: Fill,
    /// Cell size along (cross axis, scroll axis). Details cross size = full width.
    pub cell: (f32, f32),
    /// Gap after each cell along (cross, scroll).
    pub gap: (f32, f32),
    pub icon_px: u32,
    /// Group headers are drawn only in this mode (spec 03 §6.2).
    pub shows_group_headers: bool,
    pub cell_template: &'static str,
}

pub const VIEW_MODES: &[ViewModeSpec] = &[
    ViewModeSpec { mode: ViewMode::Details, json: "Details", legacy_json: None, label: "자세히", glyph: '\u{E8A4}',
        fill: Fill::RowsThenDown, cell: (0.0, 24.0), gap: (0.0, 0.0), icon_px: 16,
        shows_group_headers: true, cell_template: "details-row" },
    ViewModeSpec { mode: ViewMode::List, json: "List", legacy_json: None, label: "목록", glyph: '\u{E8FD}',
        fill: Fill::ColumnsThenRight, cell: (22.0, 200.0), gap: (0.0, 12.0), icon_px: 16,
        shows_group_headers: false, cell_template: "list-cell" },
    ViewModeSpec { mode: ViewMode::Tiles, json: "Tiles", legacy_json: None, label: "타일", glyph: '\u{E8A9}',
        fill: Fill::RowsThenDown, cell: (220.0, 56.0), gap: (8.0, 4.0), icon_px: 32,
        shows_group_headers: false, cell_template: "tile-cell" },
    ViewModeSpec { mode: ViewMode::LargeIcons, json: "LargeIcons", legacy_json: None, label: "큰 아이콘", glyph: '\u{E15B}',
        fill: Fill::RowsThenDown, cell: (116.0, 140.0), gap: (8.0, 8.0), icon_px: 96,
        shows_group_headers: false, cell_template: "large-cell" },
];

pub fn spec(mode: ViewMode) -> &'static ViewModeSpec {
    VIEW_MODES.iter().find(|s| s.mode == mode).expect("every mode has a row")
}

/// Viewport as Slint reports it: size of the item area and the scroll offset.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viewport {
    pub size: (f32, f32),
    pub offset: (f32, f32),
}

/// Derived per (mode, viewport): how many cells per line and the content size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub mode: ViewMode,
    pub per_line: usize,
    pub lines: usize,
    pub content: (f32, f32),
}

/// One displayed thing in the item area: an entry or (Details + grouping) a group header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Entry(usize),
    Header(usize),
}

pub fn grid(mode: ViewMode, viewport: &Viewport, slots: usize) -> Grid {
    todo!("per_line = max(1, floor(axis / (cell+gap))) (spec 03 §7.1)")
}

/// The window of slots to materialize for the current offset (+ one line of overscan).
pub fn visible_window(g: &Grid, viewport: &Viewport) -> std::ops::Range<usize> {
    todo!()
}

/// Rect of slot `i` in content coordinates.
pub fn cell_rect(g: &Grid, i: usize) -> Rect {
    todo!()
}

pub fn hit_test(g: &Grid, content_point: Point) -> Option<usize> {
    todo!()
}

/// Slots intersecting a normalized rectangle, limited to what is on screen (spec 03 §11.2).
pub fn slots_in(g: &Grid, viewport: &Viewport, r: Rect) -> Vec<usize> {
    todo!()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Move {
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
}

/// Destination index among navigable items (spec 03 §9.1 table), generic over `Fill`.
pub fn step(g: &Grid, viewport: &Viewport, n: usize, from: Option<usize>, mv: Move) -> Option<usize> {
    todo!()
}

/// Smallest offset change that brings slot `i` fully into view (spec 05 포커스 따라 스크롤).
pub fn reveal(g: &Grid, viewport: &Viewport, i: usize) -> (f32, f32) {
    todo!()
}

/// Scroll anchor rule when the list changes under the viewport (merge path).
/// Decision: keep the first visible entry's index offset, like WPF item scrolling.
/// One function, so a different rule is a one-place change.
pub fn anchor_after(ops: &[crate::item::ListOp], g: &Grid, viewport: &Viewport) -> (f32, f32) {
    todo!()
}
