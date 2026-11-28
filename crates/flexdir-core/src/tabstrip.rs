//! Tab strip geometry. Spec 04 §6.13, §6.16; 05 탭 줄 배치와 스크롤, 휠, 탭 끌기.
//!
//! The strip has no scrollbar: tabs share the width the screen gives (`available`), overflow is
//! hidden behind a horizontal offset, and the wheel and "reveal the newly active tab" move it.
//! Positions are in strip coordinates; the offset shifts them left on screen.
use crate::policy;

pub const TAB_HEIGHT: f32 = 24.0;
/// Pinned tabs show only their icon and take no part in sharing the width.
pub const PINNED_WIDTH: f32 = 28.0;
/// Below this the title has no room; tabs stop shrinking and the strip overflows.
pub const MIN_TAB_WIDTH: f32 = 90.0;
pub const MAX_TAB_WIDTH: f32 = 180.0;
pub const TAB_GAP: f32 = 2.0;
/// Pixels one wheel notch moves the strip.
pub const WHEEL_STEP: f32 = 120.0;
/// Thickness of the insertion line drawn while dragging a tab.
pub const INSERTION_WIDTH: f32 = 2.0;

/// Width of each tab in drawing order. `available` is the strip width; `f32::INFINITY` means
/// unconstrained, which gives every unpinned tab the maximum.
pub fn widths(pinned: &[bool], available: f32) -> Vec<f32> {
    let pins = pinned.iter().filter(|&&p| p).count();
    let loose = pinned.len() - pins;
    let each = if loose > 0 && available.is_finite() {
        let room = available - (pinned.len() - 1) as f32 * TAB_GAP - pins as f32 * PINNED_WIDTH;
        (room / loose as f32).clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH)
    } else {
        MAX_TAB_WIDTH
    };
    pinned
        .iter()
        .map(|&p| if p { PINNED_WIDTH } else { each })
        .collect()
}

/// Tabs laid out left to right with `TAB_GAP` between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    pub widths: Vec<f32>,
    pub starts: Vec<f32>,
    /// From the first tab's left edge to the last tab's right edge.
    pub extent: f32,
}

impl Strip {
    pub fn new(widths: Vec<f32>) -> Strip {
        let mut x = 0.0;
        let starts = widths
            .iter()
            .map(|w| {
                let start = x;
                x += w + TAB_GAP;
                start
            })
            .collect();
        let extent = if widths.is_empty() { 0.0 } else { x - TAB_GAP };
        Strip {
            widths,
            starts,
            extent,
        }
    }

    fn on_screen(&self, offset: f32) -> impl Iterator<Item = (f32, f32)> + '_ {
        self.starts
            .iter()
            .zip(&self.widths)
            .map(move |(s, w)| (s - offset, *w))
    }
}

/// Offset that shows the tab at `start..start + width`. Already visible: unchanged. A tab wider
/// than the strip aligns its left edge, where the title is.
pub fn reveal(offset: f32, start: f32, width: f32, viewport: f32) -> f32 {
    if start < offset || width >= viewport {
        return start;
    }
    let overflow = start + width - (offset + viewport);
    if overflow > 0.0 {
        offset + overflow
    } else {
        offset
    }
}

fn clamp_offset(offset: f32, extent: f32, viewport: f32) -> f32 {
    offset.clamp(0.0, (extent - viewport).max(0.0))
}

/// The offset after laying the strip out in `viewport`. `newly_active` is the active tab only
/// when it differs from the last one revealed; revealing on every layout would undo the wheel.
/// Clamping runs every time, so closing tabs or widening the strip leaves no empty right end.
pub fn arrange(strip: &Strip, offset: f32, viewport: f32, newly_active: Option<usize>) -> f32 {
    let offset = newly_active.map_or(offset, |i| {
        reveal(offset, strip.starts[i], strip.widths[i], viewport)
    });
    clamp_offset(offset, strip.extent, viewport)
}

/// Wheel over the strip scrolls it sideways; wheel up (positive delta) goes left.
pub fn wheel(strip: &Strip, offset: f32, viewport: f32, delta: i32) -> f32 {
    let moved = offset - policy::tab_strip_wheel_notches(delta) as f32 * WHEEL_STEP;
    clamp_offset(moved, strip.extent, viewport)
}

/// Gap under on-screen `x`: the number of tabs whose centre is left of it. The boundary is the
/// centre, not the edge, or dragging a tab one place right would be impossible.
pub fn gap_at(strip: &Strip, offset: f32, x: f32) -> usize {
    strip
        .on_screen(offset)
        .filter(|&(left, w)| left + w / 2.0 < x)
        .count()
}

/// Drawing position to move the dragged tab to. Dragging right pulls back one place, because
/// the tab leaves its old place before it is inserted.
pub fn drop_index(from: usize, gap: usize) -> usize {
    if gap > from {
        gap - 1
    } else {
        gap
    }
}

/// On-screen x of the insertion line's centre for `gap`.
pub fn insertion_x(strip: &Strip, offset: f32, gap: usize) -> f32 {
    let tabs: Vec<(f32, f32)> = strip.on_screen(offset).collect();
    match tabs.as_slice() {
        [] => 0.0,
        [(left, _), ..] if gap == 0 => *left,
        [.., (left, w)] if gap >= tabs.len() => left + w,
        _ => {
            let (before, bw) = tabs[gap - 1];
            let (after, _) = tabs[gap];
            (before + bw + after) / 2.0
        }
    }
}
