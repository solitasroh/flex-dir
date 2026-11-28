//! The window drawn by the software renderer in the states mockup d1 shows. Each test checks
//! a few colours the state is known by; with `FLEXDIR_SHOTS` naming a directory the whole
//! picture is saved there as a PNG, to be looked at beside the mockup.
use std::path::PathBuf;

use flexdir_core::command::Vk;
use flexdir_core::effect::{Effect, Job, Reply};
use slint::platform::Key;
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

use crate::scene::{desk, listing};
use crate::screen::{tick, Held, Screen};

const ACCENT_DARK: (u8, u8, u8) = (0xe8, 0xa1, 0x3a);
const SELECTION_DARK: (u8, u8, u8) = (0x28, 0x3a, 0x52);
const SELECTION_INACTIVE_DARK: (u8, u8, u8) = (0x27, 0x2a, 0x30);
const EDITOR_DARK: (u8, u8, u8) = (0x1f, 0x22, 0x26);
const EDITOR_INACTIVE_DARK: (u8, u8, u8) = (0x1b, 0x1d, 0x21);
const SIDE_DARK: (u8, u8, u8) = (0x18, 0x1a, 0x1e);
const UPDATE_DARK: (u8, u8, u8) = (0x2a, 0x23, 0x18);

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (!(crc & 1)).wrapping_add(1));
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend(data);
    out.extend(&body);
    out.extend(crc32(&body).to_be_bytes());
}

/// An RGBA picture as a PNG whose data is stored, not compressed.
fn png(shot: &SharedPixelBuffer<Rgba8Pixel>) -> Vec<u8> {
    let (width, height) = (shot.width(), shot.height());
    let mut raw = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for line in shot.as_bytes().chunks(width as usize * 4) {
        raw.push(0);
        raw.extend(line);
    }
    let mut data = vec![0x78, 0x01];
    let mut blocks = raw.chunks(65_535).peekable();
    while let Some(block) = blocks.next() {
        data.push(u8::from(blocks.peek().is_none()));
        data.extend((block.len() as u16).to_le_bytes());
        data.extend((!(block.len() as u16)).to_le_bytes());
        data.extend(block);
    }
    data.extend(adler32(&raw).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &data);
    chunk(&mut out, b"IEND", &[]);
    out
}

struct Shot(SharedPixelBuffer<Rgba8Pixel>);

impl Shot {
    fn at(&self, x: f32, y: f32) -> (u8, u8, u8) {
        let pixel = self.0.as_slice()[y as usize * self.0.width() as usize + x as usize];
        (pixel.r, pixel.g, pixel.b)
    }

    /// How many pixels of the rectangle are of `colour`.
    fn count(&self, (x, y): (f32, f32), (w, h): (f32, f32), colour: (u8, u8, u8)) -> usize {
        let mut found = 0;
        for row in y as usize..(y + h) as usize {
            for column in x as usize..(x + w) as usize {
                let pixel = self.0.as_slice()[row * self.0.width() as usize + column];
                found += usize::from((pixel.r, pixel.g, pixel.b) == colour);
            }
        }
        found
    }
}

/// The window as drawn now; saved as `name`.png when the run asks for pictures.
fn shoot(s: &Screen, name: &str) -> Shot {
    tick();
    let shot = s.ui.window().take_snapshot().expect("a snapshot");
    if let Some(dir) = std::env::var_os("FLEXDIR_SHOTS") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("the pictures' directory");
        std::fs::write(dir.join(format!("{name}.png")), png(&shot)).expect("the picture");
    }
    Shot(shot)
}

fn pane_rect(s: &Screen, place: usize) -> ((f32, f32), (f32, f32)) {
    let i = place as i32;
    (
        (s.ui.invoke_pane_x(i), s.ui.invoke_pane_y(i)),
        (s.ui.invoke_pane_width(i), s.ui.invoke_pane_height(i)),
    )
}

/// The desk in a 2-way split: the log folder on the left with three rows selected, the
/// capture folder on the right in large icons.
fn two_panes() -> Screen {
    let s = desk();
    s.click_row("meter-01_2026-11-14.csv", &[], crate::scene::LEFT);
    s.wait(1_000);
    s.click_row(
        "meter-01_2026-11-16.csv",
        &[Held::Shift],
        crate::scene::LEFT,
    );
    s.all("split-preset")[1].mock_single_click(crate::scene::LEFT);
    tick();
    s.serve_opens(listing);
    // A click on its tab makes the right pane the active one.
    s.click_in(1, "tab");
    s.submit_address("D:\\측정\\캡처");
    s.serve_opens(listing);
    s.press(&[Held::Ctrl, Held::Shift], Vk::digit(4), "$");
    s.finish_work();
    s.serve_pictures();
    s.click_row("scope_2026-11-20_10-02.png", &[], crate::scene::LEFT);
    // Back to the left pane, which is the active one in the mockup.
    s.wait(1_000);
    s.press(&[], Vk::f(6), Key::F6);
    s.serve_pictures();
    s
}

#[test]
fn the_dark_two_way_split_shows_the_active_pane_alive_and_the_other_sunk() {
    let s = two_panes();
    let shot = shoot(&s, "dark-2-split");
    let ((left, top), (width, height)) = pane_rect(&s, 0);
    assert!(
        shot.count((left, top), (width, 4.0), ACCENT_DARK) > 100,
        "the active pane's active tab carries the accent line"
    );
    assert!(shot.count((left, top), (width, height), SELECTION_DARK) > 1000);
    assert_eq!(
        shot.at(left + width - 40.0, top + height - 40.0),
        EDITOR_DARK
    );

    let ((right, top), (width, height)) = pane_rect(&s, 1);
    assert_eq!(
        shot.count((right, top), (width, 4.0), ACCENT_DARK),
        0,
        "no accent line on the pane that is not active"
    );
    assert!(shot.count((right, top), (width, height), SELECTION_INACTIVE_DARK) > 1000);
    assert_eq!(shot.count((right, top), (width, height), SELECTION_DARK), 0);
    assert_eq!(
        shot.at(right + width - 40.0, top + height - 40.0),
        EDITOR_INACTIVE_DARK
    );
    assert_eq!(shot.at(60.0, 400.0), SIDE_DARK, "the side panel's face");
}

#[test]
fn the_four_way_split_puts_each_pane_in_its_quarter() {
    let s = two_panes();
    s.all("split-preset")[3].mock_single_click(crate::scene::LEFT);
    tick();
    s.serve_opens(listing);
    s.serve_pictures();
    let shot = shoot(&s, "4-split");
    assert_eq!(s.shown_places(), [0, 1, 2, 3]);
    let rects: Vec<_> = (0..4).map(|p| pane_rect(&s, p)).collect();
    // Places 0 and 1 are the top row, 3 and 2 the bottom row; 0 and 3 the left column.
    assert_eq!(rects[0].0 .1, rects[1].0 .1);
    assert_eq!(rects[3].0 .1, rects[2].0 .1);
    assert_eq!(rects[0].0 .0, rects[3].0 .0);
    assert_eq!(rects[1].0 .0, rects[2].0 .0);
    assert!(rects[2].0 .1 > rects[1].0 .1 && rects[1].0 .0 > rects[0].0 .0);
    let ((x, y), (w, _)) = rects[0];
    assert!(shot.count((x, y), (w, 4.0), ACCENT_DARK) > 50);
}

#[test]
fn the_settings_panel_covers_everything_below_the_title_bar() {
    let s = two_panes();
    s.click("activity-settings");
    let shot = shoot(&s, "settings");
    let panel = s.by_id("settings");
    let (at, size) = (panel.absolute_position(), panel.size());
    assert_eq!(size.width, 460.0);
    assert_eq!(shot.at(at.x + 10.0, at.y + size.height - 6.0), SIDE_DARK);
    // Outside the panel the window is dimmed, the title bar is not.
    assert_ne!(shot.at(60.0, 400.0), SIDE_DARK);
    assert_eq!(shot.at(700.0, 16.0), (0x13, 0x15, 0x18));
}

#[test]
fn folding_the_side_panel_gives_its_width_to_the_panes() {
    let s = two_panes();
    let before = pane_rect(&s, 0);
    s.click("activity-tree");
    let shot = shoot(&s, "tree-folded");
    let after = pane_rect(&s, 0);
    assert_eq!(after.0 .0, 44.0, "the panes start at the activity bar");
    assert!(after.1 .0 > before.1 .0);
    assert_ne!(shot.at(60.0, 400.0), SIDE_DARK);
}

#[test]
fn the_notice_bars_stand_above_the_status_bar() {
    let s = two_panes();
    s.click("activity-settings");
    let check = s
        .all("setting-button")
        .into_iter()
        .find(|b| b.accessible_label().as_deref() == Some("업데이트 확인"))
        .expect("the update button");
    check.mock_single_click(crate::scene::LEFT);
    tick();
    let (asked, _) = s.take_job(|j| matches!(j, Job::UpdateCheck));
    s.reply(asked, Reply::Text(Some("1.0.1".into())));
    let (fetched, _) = s.take_job(|j| matches!(j, Job::UpdateDownload(_)));
    s.reply(fetched, Reply::End(Ok(())));
    s.click("settings-close");
    let shot = shoot(&s, "notice-bars");
    let band = s.by_id("update-install");
    let (at, _) = (band.absolute_position(), band.size());
    assert_eq!(shot.at(300.0, at.y + 2.0), UPDATE_DARK);
    let status = s.by_id("status-left").absolute_position();
    assert!(at.y < status.y, "the update bar is above the status bar");
}

#[test]
fn large_icons_draw_the_pictures_the_core_was_given() {
    let s = two_panes();
    s.press(&[], Vk::f(6), Key::F6);
    let shot = shoot(&s, "large-icons");
    let ((x, y), (w, h)) = pane_rect(&s, 1);
    // The desk's thumbnails are one dark blue, its folder icons amber.
    assert!(shot.count((x, y), (w, h), (0x0f, 0x16, 0x20)) > 96 * 96);
    assert!(shot.count((x, y), (w, h), (0xf2, 0xb6, 0x30)) > 96 * 96);
}

#[test]
fn the_maximize_button_lights_up_when_the_window_says_the_pointer_is_on_it() {
    let s = desk();
    let button = s.by_id("caption-maximize");
    let (at, size) = (button.absolute_position(), button.size());
    // A corner of the button, clear of its glyph.
    let corner = (at.x + 4.0, at.y + 4.0);
    let rest = shoot(&s, "caption-rest").at(corner.0, corner.1);
    s.ui.set_max_hover(true);
    let lit = shoot(&s, "caption-hover");
    assert_ne!(lit.at(corner.0, corner.1), rest);
    assert_eq!(
        lit.count((at.x, at.y), (size.width, size.height), rest),
        0,
        "the whole button is lit"
    );
    s.ui.set_max_hover(false);
    assert_eq!(shoot(&s, "caption-rest").at(corner.0, corner.1), rest);
}

#[test]
fn an_icon_that_comes_larger_than_its_place_is_drawn_into_the_place() {
    const RED: (u8, u8, u8) = (0xd0, 0x10, 0x10);
    let s = crate::scene::work();
    // What the shell hands a DPI-aware process at 150 %: 24 pixels where 16 were asked for.
    let is_icon = |job: &Job| matches!(job, Job::TypeIcon { .. });
    let waiting = |s: &Screen| {
        let asked = s.asked.borrow();
        asked
            .iter()
            .any(|e| matches!(e, Effect::Io(r) if is_icon(&r.job)))
    };
    while waiting(&s) {
        let (key, _) = s.take_job(is_icon);
        s.reply(key, Reply::Image(Some(crate::scene::swatch(24, RED))));
    }
    let shot = shoot(&s, "icon-24");
    let row = s.row("alpha.txt");
    let (at, size) = (row.absolute_position(), row.size());
    assert_eq!(
        shot.count((at.x, at.y), (size.width, size.height), RED),
        16 * 16,
        "the row shows the whole icon in its 16-pixel place"
    );
}
