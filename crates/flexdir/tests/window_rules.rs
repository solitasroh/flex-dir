//! The window's rules that need no window: where the self-drawn title bar is a caption, a
//! button or a resize edge, and how a saved placement becomes the window's pixels and back.
#![cfg(windows)]

use flexdir::window::{placement_in_dips, placement_in_pixels, title_chrome};
use flexdir_core::layout::ScreenRect;
use flexdir_core::persist::WindowPlacement;
use flexdir_win::window::{hit_test, Hit};

/// A window whose client area is `w` wide and 600 high.
struct Frame {
    w: i32,
    title: i32,
    border: i32,
    scale: f32,
}

const NORMAL: Frame = Frame {
    w: 1000,
    title: 32,
    border: 8,
    scale: 1.0,
};
const AT_150: Frame = Frame {
    w: 1500,
    title: 48,
    border: 12,
    scale: 1.5,
};
/// A maximized window has no resize border.
const MAXIMIZED: Frame = Frame {
    w: 1000,
    title: 32,
    border: 0,
    scale: 1.0,
};

#[rustfmt::skip]
const HITS: &[(&Frame, (i32, i32), Hit)] = &[
    // The empty middle of the bar moves the window; its top edge resizes.
    (&NORMAL, (500, 20), Hit::Caption),
    (&NORMAL, (500, 3), Hit::Top),
    (&NORMAL, (500, 31), Hit::Caption),
    // Right under the bar is the tab strip, not a caption.
    (&NORMAL, (500, 32), Hit::Client),
    // The controls at the left end and the buttons at the right stay pressable.
    (&NORMAL, (100, 20), Hit::Client),
    (&NORMAL, (319, 20), Hit::Client),
    (&NORMAL, (320, 20), Hit::Caption),
    (&NORMAL, (861, 20), Hit::Caption),
    (&NORMAL, (862, 20), Hit::Client),
    (&NORMAL, (907, 20), Hit::Client),
    (&NORMAL, (908, 20), Hit::MaxButton),
    (&NORMAL, (953, 20), Hit::MaxButton),
    (&NORMAL, (954, 20), Hit::Client),
    (&NORMAL, (999, 1), Hit::Client),
    // The edges resize, the corners both ways.
    (&NORMAL, (500, 597), Hit::Bottom),
    (&NORMAL, (3, 300), Hit::Left),
    (&NORMAL, (997, 300), Hit::Right),
    (&NORMAL, (3, 597), Hit::BottomLeft),
    (&NORMAL, (997, 597), Hit::BottomRight),
    (&NORMAL, (500, 300), Hit::Client),
    // At 150 % everything is half as large again.
    (&AT_150, (750, 47), Hit::Caption),
    (&AT_150, (750, 48), Hit::Client),
    (&AT_150, (479, 30), Hit::Client),
    (&AT_150, (480, 30), Hit::Caption),
    (&AT_150, (1362, 30), Hit::MaxButton),
    (&AT_150, (1430, 30), Hit::MaxButton),
    (&AT_150, (1431, 30), Hit::Client),
    (&AT_150, (750, 11), Hit::Top),
    // Maximized: the bar is a caption from the very top and no edge resizes.
    (&MAXIMIZED, (500, 0), Hit::Caption),
    (&MAXIMIZED, (500, 31), Hit::Caption),
    (&MAXIMIZED, (500, 32), Hit::Client),
    (&MAXIMIZED, (0, 300), Hit::Client),
    (&MAXIMIZED, (930, 0), Hit::MaxButton),
];

#[test]
fn the_title_bar_is_caption_buttons_and_resize_edges() {
    for (frame, point, hit) in HITS {
        let chrome = title_chrome(frame.w, frame.title, frame.border, frame.scale);
        let border = (frame.border, frame.border);
        assert_eq!(
            hit_test(*point, (frame.w, 600), border, &chrome),
            *hit,
            "{point:?} of a {}-wide window at scale {}",
            frame.w,
            frame.scale
        );
    }
}

#[test]
fn the_maximize_button_is_the_middle_one_of_three_at_the_right_end() {
    let chrome = title_chrome(1000, 32, 8, 1.0);
    let button = ScreenRect {
        x: 908,
        y: 0,
        w: 46,
        h: 32,
    };
    assert_eq!(chrome.max_button, Some(button));
    assert_eq!(chrome.caption_height, 24);
}

/// Left, top, width, height.
type Quad<T> = (T, T, T, T);

/// What the C# app saved (left, top, width, height) at a system DPI, and the window's
/// pixels. Halves round away from zero.
#[rustfmt::skip]
const PLACED: &[(Quad<f64>, u32, Quad<i32>)] = &[
    ((10.0, 20.0, 900.0, 600.0),      96, (10, 20, 900, 600)),
    ((10.0, 20.0, 900.0, 600.0),     120, (13, 25, 1125, 750)),
    ((10.0, 20.0, 900.0, 600.0),     144, (15, 30, 1350, 900)),
    ((10.0, 20.0, 900.0, 600.0),     192, (20, 40, 1800, 1200)),
    // A window on a monitor left of and above the primary one.
    ((136.0, -1589.0, 1350.0, 1020.0), 96, (136, -1589, 1350, 1020)),
    ((136.0, -1589.0, 1350.0, 1020.0), 120, (170, -1986, 1688, 1275)),
    // What this port itself saved at 150 %: fractions that come back as the same pixels.
    ((66.666_67, 33.333_33, 853.333_3, 400.0), 144, (100, 50, 1280, 600)),
];

#[test]
fn a_saved_placement_becomes_pixels_at_the_system_dpi() {
    for &((x, y, w, h), dpi, pixels) in PLACED {
        let placement = WindowPlacement {
            x,
            y,
            w,
            h,
            maximized: false,
        };
        let px = placement_in_pixels(&placement, dpi);
        assert_eq!(
            (px.x, px.y, px.w, px.h),
            pixels,
            "{x}, {y}, {w}, {h} at {dpi}"
        );
    }
}

#[test]
fn the_pixels_a_window_stands_at_come_back_from_what_is_saved_of_them() {
    for dpi in [96, 120, 144, 168, 192, 240] {
        for start in [-2567, -1, 0, 1, 7, 100, 1279, 3841] {
            let rect = ScreenRect {
                x: start,
                y: start + 3,
                w: start.abs() + 900,
                h: start.abs() + 561,
            };
            let (x, y, w, h) = placement_in_dips(rect, dpi);
            let saved = WindowPlacement {
                x: f64::from(x),
                y: f64::from(y),
                w: f64::from(w),
                h: f64::from(h),
                maximized: false,
            };
            assert_eq!(placement_in_pixels(&saved, dpi), rect, "{rect:?} at {dpi}");
        }
    }
}
