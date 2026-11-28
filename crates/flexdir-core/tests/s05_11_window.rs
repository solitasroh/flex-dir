//! Spec 05 `## 창 동작` (11th `##` heading): maximized margin and bringing an off-screen
//! window back. Whether a window is off-screen is the OS's `MonitorFromRect`; not here.
use flexdir_core::layout::{fit_onscreen, maximized_frame, overflow, Edges, ScreenRect};
use flexdir_core::viewmode::Rect;

const fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
const fn e(left: f32, top: f32, right: f32, bottom: f32) -> Edges {
    Edges {
        left,
        top,
        right,
        bottom,
    }
}

/// (window, work area, overflow on each edge)
#[rustfmt::skip]
const OVERFLOW: &[(Rect, Rect, Edges)] = &[
    (r(-8.0, -8.0, 2576.0, 1408.0), r(0.0, 0.0, 2560.0, 1392.0), e(8.0, 8.0, 8.0, 8.0)),
    (r(2552.0, -186.0, 1096.0, 1888.0), r(2560.0, -178.0, 1080.0, 1872.0), e(8.0, 8.0, 8.0, 8.0)),
    (r(2700.0, 100.0, 800.0, 900.0), r(2560.0, -178.0, 1080.0, 1872.0), e(0.0, 0.0, 0.0, 0.0)),
    (r(2700.0, 100.0, 1000.0, 900.0), r(2560.0, -178.0, 1080.0, 1872.0), e(0.0, 0.0, 60.0, 0.0)),
    (r(100.0, 100.0, 300.0, 200.0), r(0.0, 0.0, 2560.0, 1392.0), e(0.0, 0.0, 0.0, 0.0)),
];

#[test]
fn s05_11_overflow_past_the_work_area() {
    for &(window, work, expected) in OVERFLOW {
        assert_eq!(
            overflow(window, work),
            expected,
            "window {window:?}, work {work:?}"
        );
    }
}

/// (maximized, window, work area, content margin, caption height)
#[rustfmt::skip]
const FRAME: &[(bool, Rect, Rect, Edges, f32)] = &[
    (true, r(-8.0, -8.0, 2576.0, 1408.0), r(0.0, 0.0, 2560.0, 1392.0), e(8.0, 8.0, 8.0, 8.0), 40.0),
    (false, r(-8.0, -8.0, 2576.0, 1408.0), r(0.0, 0.0, 2560.0, 1392.0), e(0.0, 0.0, 0.0, 0.0), 32.0),
    (false, r(2700.0, 100.0, 1000.0, 900.0), r(2560.0, -178.0, 1080.0, 1872.0), e(0.0, 0.0, 0.0, 0.0), 32.0),
];

#[test]
fn s05_11_maximized_frame() {
    for &(maximized, window, work, margin, caption) in FRAME {
        let got = maximized_frame(maximized, window, work);
        assert_eq!(
            got.margin, margin,
            "maximized {maximized}, window {window:?}"
        );
        assert_eq!(
            got.caption_height, caption,
            "maximized {maximized}, window {window:?}"
        );
    }
}

const fn s(x: i32, y: i32, w: i32, h: i32) -> ScreenRect {
    ScreenRect { x, y, w, h }
}

/// (window, primary work area, placed window). Physical pixels.
#[rustfmt::skip]
const FIT: &[(ScreenRect, ScreenRect, ScreenRect)] = &[
    (s(136, -1589, 1350, 1020), s(0, 0, 2560, 1380), s(605, 180, 1350, 1020)),
    (s(0, -5000, 3000, 2000), s(0, 0, 2560, 1380), s(0, 0, 2560, 1380)),
    (s(-9000, -9000, 800, 600), s(100, 48, 1000, 700), s(200, 98, 800, 600)),
    // derived: odd leftover halves truncate toward zero, as the C# `(int)` cast (ResidentWindow.cs:278-281)
    (s(0, 0, 100, 100), s(0, 0, 101, 101), s(0, 0, 100, 100)),
    (s(0, 0, 100, 100), s(-1001, -1001, 101, 101), s(-1000, -1000, 100, 100)),
];

#[test]
fn s05_11_fit_an_offscreen_window() {
    for &(window, work, expected) in FIT {
        assert_eq!(
            fit_onscreen(window, work),
            expected,
            "window {window:?}, work {work:?}"
        );
    }
}
