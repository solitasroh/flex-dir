//! Spec 02 §6.3: real previews through `IShellItemImageFactory`, never an icon in their place.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/sta.rs"]
mod sta;
#[path = "common/temp.rs"]
mod temp;

use std::path::Path;
use std::time::Duration;

use flexdir_core::location::Location;
use flexdir_core::state::Pixels;
use flexdir_win::thumbs::{thumbnail, FLAGS};
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use sta::on_sta;
use temp::{location, TempDir};

const LIMIT: Duration = Duration::from_secs(30);

/// A 24-bit bottom-up BMP with a colour gradient, built byte by byte.
fn bmp(path: &Path, w: u32, h: u32) {
    let stride = (w * 3).div_ceil(4) * 4;
    let size = 54 + stride * h;
    let mut b = Vec::with_capacity(size as usize);
    b.extend(b"BM");
    b.extend(size.to_le_bytes());
    b.extend([0u8; 4]);
    b.extend(54u32.to_le_bytes());
    b.extend(40u32.to_le_bytes());
    b.extend((w as i32).to_le_bytes());
    b.extend((h as i32).to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(24u16.to_le_bytes());
    b.extend([0u8; 24]);
    for y in 0..h {
        for x in 0..w {
            b.extend([(x * 255 / w) as u8, (y * 255 / h) as u8, 0x80]);
        }
        b.extend(vec![0u8; (stride - w * 3) as usize]);
    }
    std::fs::write(path, b).unwrap();
}

fn thumb(at: Location, px: u32) -> Option<Pixels> {
    on_sta(LIMIT, move || thumbnail(&at, px, &Cancel::new()).unwrap())
}

#[test]
fn s02_6_3_thumbnail_only_and_nothing_else() {
    // SIIGBF_THUMBNAILONLY; the other bits 0 mean SIIGBF_RESIZETOFIT.
    assert_eq!(FLAGS.0, 0x8);
}

#[test]
fn s02_6_3_a_small_bmp_has_a_thumbnail() {
    let dir = TempDir::new("thumb-small");
    let file = dir.path().join("small.bmp");
    bmp(&file, 32, 32);
    let p = thumb(location(&file), 96).expect("thumbnail");
    assert!(p.w > 0 && p.h > 0);
    assert_eq!(p.rgba.len(), (p.w * p.h * 4) as usize);
    let alphas: std::collections::BTreeSet<u8> = p.rgba.chunks(4).map(|c| c[3]).collect();
    println!("{}x{} alpha values {alphas:?}", p.w, p.h);
    assert!(p.rgba.chunks(4).any(|c| c[3] != 0), "not fully transparent");
}

#[test]
fn s02_6_3_a_large_bmp_is_fitted_into_the_request() {
    let dir = TempDir::new("thumb-large");
    let file = dir.path().join("large.bmp");
    bmp(&file, 256, 256);
    let p = thumb(location(&file), 96).expect("thumbnail");
    assert!(p.w <= 96 && p.h <= 96, "{}x{}", p.w, p.h);
}

#[test]
fn s02_6_3_no_preview_is_none_not_an_icon() {
    let dir = TempDir::new("thumb-none");
    std::fs::write(dir.path().join("a.flexdirtest"), b"no handler").unwrap();
    std::fs::create_dir(dir.path().join("folder")).unwrap();
    for name in ["missing.bmp", "a.flexdirtest", "folder"] {
        assert!(
            thumb(location(&dir.path().join(name)), 96).is_none(),
            "{name}"
        );
    }
}

#[test]
fn s02_6_3_a_zero_size_is_refused() {
    let dir = TempDir::new("thumb-zero");
    let at = dir.location();
    let r = on_sta(LIMIT, move || thumbnail(&at, 0, &Cancel::new()));
    assert!(matches!(r, Err(Halt::Failed(Failure::Other(_)))), "{r:?}");
}

#[test]
fn s02_6_3_a_cancelled_token_asks_nothing() {
    let dir = TempDir::new("thumb-cancel");
    let at = dir.location();
    let r = on_sta(LIMIT, move || {
        let cancel = Cancel::new();
        cancel.cancel();
        thumbnail(&at, 96, &cancel)
    });
    assert_eq!(r.err(), Some(Halt::Cancelled));
}

#[test]
fn s02_6_3_off_an_sta_it_fails() {
    let dir = TempDir::new("thumb-mta");
    let at = dir.location();
    let r = within(LIMIT, move || thumbnail(&at, 96, &Cancel::new()));
    assert!(matches!(r, Err(Halt::Failed(Failure::Other(_)))), "{r:?}");
}
