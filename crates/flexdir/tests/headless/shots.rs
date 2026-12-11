//! The window drawn by the software renderer in the states mockup d1 shows. Each test checks
//! a few colours the state is known by; with `FLEXDIR_SHOTS` naming a directory the whole
//! picture is saved there as a PNG, to be looked at beside the mockup.
use std::path::PathBuf;

use flexdir_core::command::Vk;
use flexdir_core::effect::{Effect, Job, Reply};
use slint::platform::Key;
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

use crate::scene::{desk, desk_in, listing};
use crate::screen::{tick, Held, Screen};

const ACCENT_DARK: (u8, u8, u8) = (0xe8, 0xa1, 0x3a);
const SELECTION_DARK: (u8, u8, u8) = (0x28, 0x3a, 0x52);
const SELECTION_INACTIVE_DARK: (u8, u8, u8) = (0x27, 0x2a, 0x30);
const EDITOR_DARK: (u8, u8, u8) = (0x1f, 0x22, 0x26);
const EDITOR_INACTIVE_DARK: (u8, u8, u8) = (0x1b, 0x1d, 0x21);
const SIDE_DARK: (u8, u8, u8) = (0x18, 0x1a, 0x1e);
const UPDATE_DARK: (u8, u8, u8) = (0x2a, 0x23, 0x18);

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

    /// How many pixels of the rectangle are within 32 of `colour` in each channel: small
    /// type is smoothed, so few of its pixels are of the colour exactly.
    fn count_near(&self, (x, y): (f32, f32), (w, h): (f32, f32), colour: (u8, u8, u8)) -> usize {
        let near = |a: u8, b: u8| a.abs_diff(b) <= 32;
        let mut found = 0;
        for row in y as usize..(y + h) as usize {
            for column in x as usize..(x + w) as usize {
                let pixel = self.0.as_slice()[row * self.0.width() as usize + column];
                found += usize::from(
                    near(pixel.r, colour.0) && near(pixel.g, colour.1) && near(pixel.b, colour.2),
                );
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
        let png = crate::png::encode(shot.width(), shot.height(), shot.as_bytes());
        std::fs::write(dir.join(format!("{name}.png")), png).expect("the picture");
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
    // Between the size and the type column, at the default widths.
    assert_eq!(
        shot.at(left + 9.0 + 320.0 + 90.0, top + height - 40.0),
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
fn the_notice_bars_stand_below_the_panes_and_their_status_bars() {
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
    for status in s.all("status-left") {
        let status = status.absolute_position();
        assert!(
            status.y < at.y,
            "the update bar is below every pane's status bar"
        );
    }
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

/// Spec 08 §3: the repository chip stands between the line and free space; its icon is
/// drawn in the chip's left part.
#[test]
fn the_repository_chip_stands_between_the_line_and_free_space() {
    let s = two_panes();
    s.submit_address("D:\\측정\\캡처");
    s.serve_opens(listing);
    let (free, _) = s.take_job(|j| matches!(j, Job::FreeSpace(_)));
    s.reply(free, Reply::FreeSpace(Some((213 << 30, 500 << 30))));
    let (git, _) = s.take_job(|j| matches!(j, Job::Git(_)));
    s.reply(
        git,
        Reply::GitHead(Some(flexdir_core::git::GitHead {
            root: flexdir_core::testing::loc("D:\\측정"),
            git_dir: flexdir_core::testing::loc("D:\\측정\\.git"),
            branch: "main".into(),
            detached: false,
            upstream: Some(flexdir_core::git::Upstream {
                name: "origin/main".into(),
                ahead: 2,
                behind: 1,
            }),
        })),
    );
    s.reply(git, Reply::GitChanges(None));
    let shot = shoot(&s, "git-chip");
    let place = s.place();
    let line = s.one_in(place, "status-left");
    let chip = s.one_in(place, "status-git");
    let free = s.one_in(place, "status-free");
    let (c, cs) = (chip.absolute_position(), chip.size());
    assert!(line.absolute_position().x < c.x);
    assert!(c.x + cs.width <= free.absolute_position().x + 0.5);
    assert_eq!(
        chip.accessible_label().as_deref(),
        Some("main \u{2191}2 \u{2193}1 \u{00B7} 변경 ?")
    );
    // The icon's strokes are lighter than the bar behind them.
    let icon = (c.x + 10.0, c.y + (cs.height - 12.0) / 2.0);
    let lit = (0..12)
        .flat_map(|dy| (0..12).map(move |dx| (dx, dy)))
        .filter(|&(dx, dy)| {
            let (r, g, b) = shot.at(icon.0 + dx as f32, icon.1 + dy as f32);
            u16::from(r) + u16::from(g) + u16::from(b) > 3 * 0x60
        })
        .count();
    assert!(lit > 8, "the branch icon is drawn: {lit} light pixels");
}

/// Spec 08 §5.1: a changed file's mark stands right after its name in the changed colour; an
/// ignored file's name is dimmed.
#[test]
fn a_changed_row_is_marked_and_an_ignored_one_dimmed() {
    let s = two_panes();
    s.submit_address("D:\\측정\\로그\\2026-11");
    s.serve_opens(listing);
    let (git, _) = s.take_job(|j| matches!(j, Job::Git(_)));
    s.reply(
        git,
        Reply::GitHead(Some(flexdir_core::git::GitHead {
            root: flexdir_core::testing::loc("D:\\측정"),
            git_dir: flexdir_core::testing::loc("D:\\측정\\.git"),
            branch: "main".into(),
            detached: false,
            upstream: None,
        })),
    );
    let name =
        |n: &str| flexdir_core::text::WStr::from_units(&n.encode_utf16().collect::<Vec<_>>());
    s.reply(
        git,
        Reply::GitChanges(Some(flexdir_core::git::GitStatus {
            rows: vec![
                (
                    name("meter-01_2026-11-02.csv"),
                    flexdir_core::git::RowMark::Modified,
                ),
                (
                    name("meter-01_2026-11-03.csv"),
                    flexdir_core::git::RowMark::Ignored,
                ),
            ],
            ..flexdir_core::git::GitStatus::default()
        })),
    );
    let shot = shoot(&s, "git-marks");
    let place = s.place();
    let marks = s.within(place, "git-mark");
    assert_eq!(marks.len(), 1);
    let (m, ms) = (marks[0].absolute_position(), marks[0].size());
    let changed = (0xe2, 0xc0, 0x8d);
    assert!(
        shot.count_near((m.x, m.y), (ms.width, ms.height), changed) > 4,
        "the M is drawn in the changed colour"
    );
    let row = s.row("meter-01_2026-11-02.csv");
    assert!(
        m.x > row.absolute_position().x + 30.0 + 100.0,
        "right of the name"
    );

    // The ignored name's brightest pixel is darker than a plain name's.
    let brightest = |n: &str| {
        let row = s.row(n);
        let (at, size) = (row.absolute_position(), row.size());
        let mut most = 0u16;
        for y in (at.y as i32 + 2)..(at.y + size.height) as i32 - 2 {
            for x in (at.x as i32 + 30)..(at.x as i32 + 150) {
                let (r, g, b) = shot.at(x as f32, y as f32);
                most = most.max(u16::from(r) + u16::from(g) + u16::from(b));
            }
        }
        most
    };
    let (plain, ignored) = (
        brightest("meter-01_2026-11-04.csv"),
        brightest("meter-01_2026-11-03.csv"),
    );
    assert!(ignored + 120 < plain, "ignored {ignored}, plain {plain}");
}

/// Spec 08 §5.1 in the light theme: the changed colour is the light one, and an ignored name
/// is lighter than a plain one on the white list.
#[test]
fn the_light_theme_has_its_own_git_colours() {
    let s = desk_in(flexdir_core::settings::Theme::Light);
    let (git, _) = s.take_job(|j| matches!(j, Job::Git(_)));
    s.reply(
        git,
        Reply::GitHead(Some(flexdir_core::git::GitHead {
            root: flexdir_core::testing::loc("D:\\측정"),
            git_dir: flexdir_core::testing::loc("D:\\측정\\.git"),
            branch: "main".into(),
            detached: false,
            upstream: None,
        })),
    );
    let name =
        |n: &str| flexdir_core::text::WStr::from_units(&n.encode_utf16().collect::<Vec<_>>());
    s.reply(
        git,
        Reply::GitChanges(Some(flexdir_core::git::GitStatus {
            rows: vec![
                (
                    name("meter-01_2026-11-02.csv"),
                    flexdir_core::git::RowMark::Modified,
                ),
                (
                    name("meter-01_2026-11-03.csv"),
                    flexdir_core::git::RowMark::Ignored,
                ),
                (
                    name("meter-01_2026-11-05.csv"),
                    flexdir_core::git::RowMark::Untracked,
                ),
            ],
            ..flexdir_core::git::GitStatus::default()
        })),
    );
    let shot = shoot(&s, "git-marks-light");
    let marks = s.within(s.place(), "git-mark");
    let drawn = |colour: (u8, u8, u8)| {
        marks
            .iter()
            .map(|m| {
                let (at, size) = (m.absolute_position(), m.size());
                shot.count_near((at.x, at.y), (size.width, size.height), colour)
            })
            .max()
            .unwrap_or(0)
    };
    assert!(
        drawn((0x89, 0x55, 0x03)) > 4,
        "M in the light changed colour"
    );
    assert!(drawn((0x58, 0x7c, 0x0c)) > 4, "U in the light added colour");

    // The darkest pixel of the ignored name is lighter than a plain name's.
    let darkest = |n: &str| {
        let row = s.row(n);
        let (at, size) = (row.absolute_position(), row.size());
        let mut least = u16::MAX;
        for y in (at.y as i32 + 2)..(at.y + size.height) as i32 - 2 {
            for x in (at.x as i32 + 30)..(at.x as i32 + 150) {
                let (r, g, b) = shot.at(x as f32, y as f32);
                least = least.min(u16::from(r) + u16::from(g) + u16::from(b));
            }
        }
        least
    };
    let (plain, ignored) = (
        darkest("meter-01_2026-11-04.csv"),
        darkest("meter-01_2026-11-03.csv"),
    );
    assert!(ignored > plain + 120, "ignored {ignored}, plain {plain}");
}
