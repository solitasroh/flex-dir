//! Spec 02 §6.1-6.2 (type and item icons) and spec 01 §16.11 (the pixel buffer contract).
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/sta.rs"]
mod sta;
#[path = "common/temp.rs"]
mod temp;

use std::time::Duration;

use flexdir_core::location::Location;
use flexdir_core::state::Pixels;
use flexdir_win::shell_info::{fit, image_list, item_icon, opaque_if_blank, pixels, type_icon};
use flexdir_win::storage::{known_folders, KnownKind};
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use sta::on_sta;
use temp::TempDir;

const LIMIT: Duration = Duration::from_secs(30);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// The lists' real sizes in a process at 120 DPI: 16, 32, 48 and 256 scaled, but the jumbo.
const AT_120: &[(i32, u32)] = &[(1, 20), (0, 40), (2, 60), (4, 256)];

#[rustfmt::skip]
const LISTS: &[(u32, i32)] = &[
    (1, 1), (16, 1), (20, 1),   // SHIL_SMALL
    (21, 0), (32, 0), (40, 0),  // SHIL_LARGE
    (41, 2), (60, 2),           // SHIL_EXTRALARGE
    (61, 4), (120, 4), (256, 4), (300, 4), // SHIL_JUMBO
];

#[test]
fn s02_6_1_the_smallest_list_that_holds_the_request() {
    for &(px, list) in LISTS {
        assert_eq!(image_list(px, AT_120), list, "{px}");
    }
}

/// A picture of `w`×`h` BGRA, white with a grey outer ring one pixel wide.
fn ringed(w: u32, h: u32) -> Vec<u8> {
    let mut bgra = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let edge = x == 0 || y == 0 || x == w - 1 || y == h - 1;
            let v = if edge { 0x80 } else { 0xff };
            bgra.extend([v, v, v, 0xff]);
        }
    }
    bgra
}

/// Shrinking a picture to the size asked keeps every edge of it: no row or column is dropped.
#[test]
fn s02_6_1_a_larger_picture_is_shrunk_to_the_size_without_losing_an_edge() {
    for (from, to) in [(20, 16), (40, 32), (60, 48), (256, 120)] {
        let out = fit(from, from, &ringed(from, from), to);
        assert_eq!(out.len(), (to * to * 4) as usize, "{from} to {to}");
        let at = |x: u32, y: u32| out[((y * to + x) * 4) as usize];
        for i in 0..to {
            for (x, y) in [(i, 0), (i, to - 1), (0, i), (to - 1, i)] {
                assert!(
                    at(x, y) < 0xff,
                    "{from} to {to}: the edge at {x},{y} is white"
                );
            }
        }
        assert_eq!(
            at(to / 2, to / 2),
            0xff,
            "{from} to {to}: the middle stays white"
        );
    }
    let same = ringed(16, 16);
    assert_eq!(fit(16, 16, &same, 16), same, "the size asked is left alone");
}

#[rustfmt::skip]
const BUFFERS: &[(u32, u32, usize, bool)] = &[
    (2, 3, 24, true),
    (2, 2, 15, false),
    (2, 2, 17, false),
    (2, 2, 0, false),
    (96, 96, 9216, false),
    (0, 3, 0, false),
    (2, 0, 0, false),
];

#[test]
fn s01_16_11_a_buffer_must_match_its_size() {
    for &(w, h, len, ok) in BUFFERS {
        let r = pixels(w, h, &vec![0u8; len]);
        assert_eq!(r.is_ok(), ok, "{w}x{h} {len}");
    }
    assert_eq!(
        pixels(2, 2, &[0; 15]).unwrap_err(),
        "BGRA32 픽셀 길이가 맞지 않는다. 2×2 는 16 바이트여야 하는데 15 바이트다."
    );
}

#[test]
fn s02_6_bgra_becomes_rgba_without_touching_premultiplied_alpha() {
    let p = pixels(2, 1, &[10, 20, 30, 128, 1, 2, 3, 0]).unwrap();
    assert_eq!((p.w, p.h), (2, 1));
    assert_eq!(&p.rgba[..], &[30, 20, 10, 128, 3, 2, 1, 0]);
}

#[rustfmt::skip]
const OPAQUE: &[(&[u8], &[u8])] = &[
    (&[1, 2, 3, 0, 4, 5, 6, 0], &[1, 2, 3, 255, 4, 5, 6, 255]),
    (&[1, 2, 3, 0, 4, 5, 6, 9], &[1, 2, 3, 0, 4, 5, 6, 9]),
    (&[1, 2, 3, 255], &[1, 2, 3, 255]),
];

#[test]
fn s02_6_1_a_fully_transparent_icon_is_made_opaque() {
    for &(before, after) in OPAQUE {
        let mut b = before.to_vec();
        opaque_if_blank(&mut b);
        assert_eq!(b, after, "{before:?}");
    }
}

fn icon(ext: &str, dir: bool, px: u32) -> Option<Pixels> {
    let ext = wide(ext);
    on_sta(LIMIT, move || {
        type_icon(&ext, dir, px, &Cancel::new()).unwrap()
    })
}

fn visible(p: &Pixels) -> bool {
    p.rgba.chunks(4).any(|c| c[3] != 0)
}

/// The renderer draws a picture at its own size as it is; any other it shrinks or stretches.
#[test]
fn s02_6_1_a_type_icon_comes_at_the_size_asked() {
    for px in [16, 20, 24, 32, 40, 120] {
        let p = icon("txt", false, px).expect("txt icon");
        assert_eq!((p.w, p.h), (px, px));
        assert!(visible(&p), "{px}");
    }
}

#[test]
fn s02_6_1_type_icons_are_real_pictures() {
    let small = icon("txt", false, 16).expect("txt icon");
    assert!(small.w > 0 && small.h > 0);
    assert_eq!(small.rgba.len(), (small.w * small.h * 4) as usize);
    assert!(visible(&small));
    let large = icon("txt", false, 96).expect("txt 96");
    assert!(large.w > small.w, "{} vs {}", large.w, small.w);
    let pixels = |p: Option<Pixels>| p.expect("icon").rgba.to_vec();
    assert_ne!(
        pixels(icon("txt", false, 32)),
        pixels(icon("exe", false, 32))
    );
    assert_ne!(pixels(icon("", true, 32)), pixels(icon("", false, 32)));
    assert_eq!(
        pixels(icon("txt", false, 32)),
        pixels(icon("TXT", false, 32))
    );
    for ext in ["zzzzz", "존재하지않는확장자"] {
        assert!(icon(ext, false, 32).is_some(), "{ext}");
    }
}

fn item(at: Location, px: u32) -> Option<Pixels> {
    on_sta(LIMIT, move || item_icon(&at, px, &Cancel::new()).unwrap())
}

#[test]
fn s02_6_2_item_icons_look_at_the_real_item() {
    let folders = known_folders(&Cancel::new()).unwrap();
    let place = |kind| folders.iter().find(|f| f.kind == kind).unwrap().at.clone();
    let home = item(place(KnownKind::Home).unwrap(), 32).expect("home icon");
    assert!(visible(&home));
    if let (Some(downloads), Some(pictures)) =
        (place(KnownKind::Downloads), place(KnownKind::Pictures))
    {
        let d = item(downloads, 32).expect("downloads icon");
        let p = item(pictures, 32).expect("pictures icon");
        assert_ne!(d.rgba, p.rgba);
    }
    let dir = TempDir::new("item-icon");
    std::fs::write(dir.path().join("a.txt"), b"x").unwrap();
    let file = dir.location().child(&wide("a.txt")).unwrap();
    assert!(item(file, 16).is_some());
}

#[test]
fn s02_6_2_a_missing_item_has_no_icon() {
    let dir = TempDir::new("item-icon-missing");
    let gone = dir.location().child(&wide("flexdir-missing.txt")).unwrap();
    assert!(item(gone, 32).is_none());
}

#[test]
fn s02_6_a_zero_size_is_refused() {
    let r = on_sta(LIMIT, || type_icon(&wide("txt"), false, 0, &Cancel::new()));
    assert!(matches!(r, Err(Halt::Failed(Failure::Other(_)))), "{r:?}");
}

#[test]
fn s02_6_a_cancelled_token_asks_nothing() {
    let r = on_sta(LIMIT, || {
        let cancel = Cancel::new();
        cancel.cancel();
        type_icon(&wide("txt"), false, 16, &cancel)
    });
    assert_eq!(r.err(), Some(Halt::Cancelled));
}

#[test]
fn s02_6_off_an_sta_it_fails() {
    let r = within(LIMIT, || type_icon(&wide("txt"), false, 16, &Cancel::new()));
    assert!(matches!(r, Err(Halt::Failed(Failure::Other(_)))), "{r:?}");
}
