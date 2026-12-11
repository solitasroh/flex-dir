//! View modes and the geometry of the item area. Spec 03 §5, §6.2-§6.3, §7, §9.1, §11.2;
//! 05 뷰별 배치 수치, 선택 사각형, 포커스 규칙.
//!
//! Core owns the item-area geometry. Item sizes are fixed per mode (Tiles share the line
//! width out), so hit testing, marquee, arrow/page moves, the visible window (virtualization),
//! scroll-into-view and scroll keeping are arithmetic here. Slint draws the cells core places.
//!
//! Two index spaces: *slots* are what is drawn (entries, and group headers in grouped
//! Details); `step` works on *navigable* items, the entries the keyboard can land on.
use std::collections::HashSet;
use std::ops::Range;

use crate::item::ListOp;
use crate::text::WStr;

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

impl Rect {
    fn right(&self) -> f32 {
        self.x + self.w
    }
    fn bottom(&self) -> f32 {
        self.y + self.h
    }
    fn contains(&self, p: Point) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    /// WPF `Rect.IntersectsWith`: touching edges count.
    fn touches(&self, other: &Rect) -> bool {
        other.x <= self.right()
            && other.right() >= self.x
            && other.y <= self.bottom()
            && other.bottom() >= self.y
    }
    /// WPF `Rect.Intersect`: `None` when apart, a zero-size rectangle when only touching.
    fn intersect(&self, other: &Rect) -> Option<Rect> {
        if !self.touches(other) {
            return None;
        }
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Some(Rect {
            x,
            y,
            w: self.right().min(other.right()) - x,
            h: self.bottom().min(other.bottom()) - y,
        })
    }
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Width {
    /// The item spans the line (Details rows); a line holds one item.
    Line,
    Fixed(f32),
    /// At least this wide: the per-line count divides by it, then the cells share the line
    /// width equally (Tiles), so a short last line keeps the same cell width.
    AtLeast(f32),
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
    pub width: Width,
    pub height: f32,
    /// Outer margin (left, top, right, bottom). A click there is an empty-space click; the
    /// marquee counts it as the item's (spec 03 §7.1, 05 뷰별 배치 수치).
    pub margin: [f32; 4],
    pub icon_px: u32,
    /// Group headers are drawn only in this mode (spec 03 §6.2).
    pub shows_group_headers: bool,
    pub cell_template: &'static str,
}

#[rustfmt::skip]
pub const VIEW_MODES: &[ViewModeSpec] = &[
    ViewModeSpec { mode: ViewMode::Details, json: "Details", legacy_json: None, label: "자세히", glyph: '\u{E8A4}',
        fill: Fill::RowsThenDown, width: Width::Line, height: 28.0, margin: [0.0, 0.0, 0.0, 0.0], icon_px: 16,
        shows_group_headers: true, cell_template: "details-row" },
    ViewModeSpec { mode: ViewMode::List, json: "List", legacy_json: None, label: "목록", glyph: '\u{E8FD}',
        fill: Fill::ColumnsThenRight, width: Width::Fixed(220.0), height: 26.0, margin: [0.0, 0.0, 16.0, 0.0], icon_px: 16,
        shows_group_headers: false, cell_template: "list-cell" },
    ViewModeSpec { mode: ViewMode::Tiles, json: "Tiles", legacy_json: None, label: "타일", glyph: '\u{E8A9}',
        fill: Fill::RowsThenDown, width: Width::AtLeast(220.0), height: 56.0, margin: [0.0, 2.0, 8.0, 2.0], icon_px: 32,
        shows_group_headers: false, cell_template: "tile-cell" },
    ViewModeSpec { mode: ViewMode::LargeIcons, json: "LargeIcons", legacy_json: None, label: "큰 아이콘", glyph: '\u{E15B}',
        fill: Fill::RowsThenDown, width: Width::Fixed(116.0), height: 140.0, margin: [0.0, 4.0, 8.0, 4.0], icon_px: 96,
        shows_group_headers: false, cell_template: "large-cell" },
];

/// Group header row in grouped Details. The spec gives no value; this is the C# header button
/// (`MainWindow.xaml:921`).
pub const GROUP_HEADER_HEIGHT: f32 = 28.0;

/// The size, in the screen's pixels, of the pictures `mode` draws at `scale`: the renderer
/// draws a picture of that size as it is and shrinks or stretches any other.
pub fn picture_px(mode: ViewMode, scale: f32) -> u32 {
    (spec(mode).icon_px as f32 * scale).round().max(1.0) as u32
}

pub fn spec(mode: ViewMode) -> &'static ViewModeSpec {
    VIEW_MODES
        .iter()
        .find(|s| s.mode == mode)
        .expect("every mode has a row")
}

/// Viewport as Slint reports it: size of the item area and the scroll offset (the content
/// coordinate at the viewport's top-left).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Viewport {
    pub size: (f32, f32),
    pub offset: (f32, f32),
}

/// Whether a reported item-area size may replace the viewport. A hidden pane reports 0×0;
/// taking it would collapse the per-line count and clear the visible window.
pub fn viewport_usable((w, h): (f32, f32)) -> bool {
    w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0
}

/// Derived per (mode, viewport, slots): how many cells per line and the content size.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub mode: ViewMode,
    pub per_line: usize,
    pub lines: usize,
    pub content: (f32, f32),
    slots: usize,
    /// One slot, margin included: (x, y). The y of a header line is `GROUP_HEADER_HEIGHT`.
    pitch: (f32, f32),
    /// Ascending header slot indices; only in a mode that shows group headers.
    headers: Vec<usize>,
}

/// One displayed thing in the item area: an entry or (Details + grouping) a group header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Entry(usize),
    Header(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupHeader {
    pub label: WStr,
    /// Entries in the group, collapsed ones included.
    pub count: usize,
    pub collapsed: bool,
    /// Where the header sits in the slot list.
    pub slot: usize,
}

/// Slots of grouped Details (spec 03 §6.2): a header wherever the label changes along the
/// sorted list, then the group's entries unless the group is collapsed. `labels` is one per
/// entry in list order; `collapsed` compares ordinally.
pub fn group_slots(labels: &[WStr], collapsed: &HashSet<WStr>) -> (Vec<GroupHeader>, Vec<Slot>) {
    let mut headers = Vec::new();
    let mut slots = Vec::with_capacity(labels.len() + 8);
    let folded = |l: &WStr| collapsed.contains(l);
    extend_group_slots(&mut headers, &mut slots, labels, 0, WStr::clone, folded);
    (headers, slots)
}

/// `group_slots` for the entries from `from` on, added to the headers and slots of the ones
/// before: appending to a list costs what the appended rows cost. Any per-entry label will
/// do; `name` is the header text of one and `folded` whether its group is collapsed.
pub fn extend_group_slots<L: PartialEq>(
    headers: &mut Vec<GroupHeader>,
    slots: &mut Vec<Slot>,
    labels: &[L],
    from: usize,
    name: impl Fn(&L) -> WStr,
    folded: impl Fn(&L) -> bool,
) {
    let mut start = from;
    // The last group goes on while the new entries carry its label.
    if let (Some(last), Some(before)) = (headers.last_mut(), from.checked_sub(1)) {
        let more = labels[from..]
            .iter()
            .take_while(|l| **l == labels[before])
            .count();
        last.count += more;
        if !last.collapsed {
            slots.extend((start..start + more).map(Slot::Entry));
        }
        start += more;
    }
    for run in labels[start..].chunk_by(|a, b| a == b) {
        let folded = folded(&run[0]);
        headers.push(GroupHeader {
            label: name(&run[0]),
            count: run.len(),
            collapsed: folded,
            slot: slots.len(),
        });
        slots.push(Slot::Header(headers.len() - 1));
        if !folded {
            slots.extend((start..start + run.len()).map(Slot::Entry));
        }
        start += run.len();
    }
}

fn count_in(axis: f32, pitch: f32) -> usize {
    ((axis / pitch) as usize).max(1)
}

/// `headers`: ascending slot indices of group headers, ignored unless the mode shows them.
pub fn grid(mode: ViewMode, viewport: &Viewport, slots: usize, headers: &[usize]) -> Grid {
    let s = spec(mode);
    let [left, top, right, bottom] = s.margin;
    let (vw, vh) = viewport.size;
    let pitch_y = s.height + top + bottom;
    let per_line = match (s.fill, s.width) {
        (_, Width::Line) => 1,
        (Fill::ColumnsThenRight, _) => count_in(vh, pitch_y),
        (Fill::RowsThenDown, Width::Fixed(w) | Width::AtLeast(w)) => count_in(vw, w + left + right),
    };
    let pitch_x = match s.width {
        Width::Line => vw,
        Width::Fixed(w) => w + left + right,
        Width::AtLeast(_) => vw / per_line as f32,
    };
    let headers = if s.shows_group_headers {
        headers.to_vec()
    } else {
        Vec::new()
    };
    let lines = slots.div_ceil(per_line);
    let content = match s.fill {
        Fill::RowsThenDown => (
            vw,
            lines as f32 * pitch_y + headers.len() as f32 * (GROUP_HEADER_HEIGHT - pitch_y),
        ),
        Fill::ColumnsThenRight => (lines as f32 * pitch_x, vh),
    };
    Grid {
        mode,
        per_line,
        lines,
        content,
        slots,
        pitch: (pitch_x, pitch_y),
        headers,
    }
}

impl Grid {
    fn rows(&self) -> bool {
        spec(self.mode).fill == Fill::RowsThenDown
    }
    /// (scroll axis, cross axis) of a pair given as (x, y).
    fn split<T>(&self, (x, y): (T, T)) -> (T, T) {
        if self.rows() {
            (y, x)
        } else {
            (x, y)
        }
    }
    fn join<T>(&self, (along, across): (T, T)) -> (T, T) {
        self.split((along, across))
    }
    fn is_header(&self, slot: usize) -> bool {
        self.headers.binary_search(&slot).is_ok()
    }
    /// Start and length of a line along the scroll axis. In grouped Details a line is a slot.
    fn line_span(&self, line: usize) -> (f32, f32) {
        let pitch = self.split(self.pitch).0;
        let before = self.headers.partition_point(|&h| h < line);
        let start = line as f32 * pitch + before as f32 * (GROUP_HEADER_HEIGHT - pitch);
        let len = if self.is_header(line) {
            GROUP_HEADER_HEIGHT
        } else {
            pitch
        };
        (start, len)
    }
    /// First line whose span satisfies `past`, by bisection (spans are ascending).
    fn first_line(&self, past: impl Fn((f32, f32)) -> bool) -> usize {
        let (mut lo, mut hi) = (0, self.lines);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if past(self.line_span(mid)) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        lo
    }
    /// Lines meeting `start..start + len` on the scroll axis.
    fn lines_over(&self, start: f32, len: f32) -> Range<usize> {
        let first = self.first_line(|(s, l)| s + l > start);
        let end = self.first_line(|(s, _)| s >= start + len);
        first..end.max(first)
    }
    fn slots_of(&self, lines: Range<usize>) -> Range<usize> {
        let end = (lines.end * self.per_line).min(self.slots);
        (lines.start * self.per_line).min(end)..end
    }
    /// The slot's cell, margin included.
    fn slot_rect(&self, slot: usize) -> Rect {
        let line = slot / self.per_line;
        let (start, len) = self.line_span(line);
        let across = self.split(self.pitch).1;
        let ((x, y), (w, h)) = (
            self.join((start, (slot % self.per_line) as f32 * across)),
            self.join((len, across)),
        );
        Rect { x, y, w, h }
    }
    fn max_offset(&self, viewport: &Viewport) -> (f32, f32) {
        (
            (self.content.0 - viewport.size.0).max(0.0),
            (self.content.1 - viewport.size.1).max(0.0),
        )
    }
    fn clamp(&self, viewport: &Viewport, (x, y): (f32, f32)) -> (f32, f32) {
        let (mx, my) = self.max_offset(viewport);
        (x.clamp(0.0, mx), y.clamp(0.0, my))
    }
}

/// The window of slots to materialize for the current offset: visible lines plus one line of
/// overscan on each side. Empty before the screen reports a size.
pub fn visible_window(g: &Grid, viewport: &Viewport) -> Range<usize> {
    let (w, h) = viewport.size;
    if w <= 0.0 || h <= 0.0 {
        return 0..0;
    }
    let (start, len) = (g.split(viewport.offset).0, g.split(viewport.size).0);
    let lines = g.lines_over(start, len);
    g.slots_of(lines.start.saturating_sub(1)..(lines.end + 1).min(g.lines))
}

/// Rect of slot `i` in content coordinates: the item without its margin, or the header row.
pub fn cell_rect(g: &Grid, i: usize) -> Rect {
    let cell = g.slot_rect(i);
    let [left, top, right, bottom] = spec(g.mode).margin;
    Rect {
        x: cell.x + left,
        y: cell.y + top,
        w: (cell.w - left - right).max(0.0),
        h: (cell.h - top - bottom).max(0.0),
    }
}

/// Slot whose item (not its margin) is under a content point. Headers are slots too.
pub fn hit_test(g: &Grid, content_point: Point) -> Option<usize> {
    let (along, across) = g.split((content_point.x, content_point.y));
    if along < 0.0 || across < 0.0 {
        return None;
    }
    let line = g.first_line(|(s, l)| s + l > along);
    let pos = (across / g.split(g.pitch).1) as usize;
    if line >= g.lines || pos >= g.per_line {
        return None;
    }
    let slot = line * g.per_line + pos;
    (slot < g.slots && cell_rect(g, slot).contains(content_point)).then_some(slot)
}

/// The marquee from its start and current point, in either drag direction.
pub fn marquee_rect(from: Point, to: Point) -> Rect {
    let (x, y) = (from.x.min(to.x), from.y.min(to.y));
    Rect {
        x,
        y,
        w: from.x.max(to.x) - x,
        h: from.y.max(to.y) - y,
    }
}

/// The marquee as drawn: clipped to the item area of `size`, `None` when wholly outside.
pub fn marquee_clip(r: Rect, size: (f32, f32)) -> Option<Rect> {
    r.intersect(&Rect {
        x: 0.0,
        y: 0.0,
        w: size.0,
        h: size.1,
    })
}

/// Entry slots the marquee `r` (viewport coordinates) touches. Only what is on screen counts:
/// each cell is clipped to the viewport first and must keep some area (spec 03 §11.2).
pub fn slots_in(g: &Grid, viewport: &Viewport, r: Rect) -> Vec<usize> {
    let screen = Rect {
        x: 0.0,
        y: 0.0,
        w: viewport.size.0,
        h: viewport.size.1,
    };
    let lines = g.lines_over(g.split(viewport.offset).0, g.split(viewport.size).0);
    g.slots_of(lines)
        .filter(|&i| !g.is_header(i))
        .filter(|&i| {
            let cell = g.slot_rect(i);
            let on_screen = Rect {
                x: cell.x - viewport.offset.0,
                y: cell.y - viewport.offset.1,
                ..cell
            };
            on_screen
                .intersect(&screen)
                .is_some_and(|c| c.w * c.h > 0.0 && c.touches(&r))
        })
        .collect()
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

/// Destination among `n` navigable items (spec 03 §9.1 table), generic over `Fill`. `from` is
/// the focused item's index, `None` when there is none or it left the list.
pub fn step(
    g: &Grid,
    viewport: &Viewport,
    n: usize,
    from: Option<usize>,
    mv: Move,
) -> Option<usize> {
    let last = n.checked_sub(1)?;
    let Some(i) = from else {
        return Some(if mv == Move::End { last } else { 0 });
    };
    let line = g.per_line;
    let (axis, pitch) = (g.split(viewport.size).0, g.split(g.pitch).0);
    let page = count_in(axis, pitch) * line;
    let (back, forward) = if g.rows() {
        (Move::Up, Move::Down)
    } else {
        (Move::Left, Move::Right)
    };
    Some(match mv {
        Move::Home => 0,
        Move::End => last,
        Move::PageUp => i.saturating_sub(page),
        Move::PageDown => (i + page).min(last),
        _ if mv == back => {
            if i < line {
                i
            } else {
                i - line
            }
        }
        _ if mv == forward => {
            if i >= last / line * line {
                i
            } else {
                (i + line).min(last)
            }
        }
        _ if spec(g.mode).width == Width::Line => i,
        Move::Up | Move::Left => i.saturating_sub(1),
        Move::Down | Move::Right => (i + 1).min(last),
    })
}

/// Offset after the smallest scroll that shows the line holding slot `i` (spec 05 포커스 따라
/// 스크롤). A line taller than the viewport aligns its start.
pub fn reveal(g: &Grid, viewport: &Viewport, i: usize) -> (f32, f32) {
    let (offset, across) = g.split(viewport.offset);
    let size = g.split(viewport.size).0;
    let (start, len) = g.line_span(i / g.per_line);
    let along = if start < offset || len >= size {
        start
    } else if start + len > offset + size {
        start + len - size
    } else {
        offset
    };
    g.clamp(viewport, g.join((along, across)))
}

/// Offset after the list changed under the viewport (merge path, spec 03 §5): the current
/// offset, clamped to the content of `g`, the grid after the change. This rule reads no `_ops`.
pub fn anchor_after(_ops: &[ListOp], g: &Grid, viewport: &Viewport) -> (f32, f32) {
    g.clamp(viewport, viewport.offset)
}
