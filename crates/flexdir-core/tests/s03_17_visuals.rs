//! Spec 03 §17: which icons and thumbnails are asked for, and when. How many run at once
//! is the executor's.
use std::sync::Arc;

use flexdir_core::command::Command;
use flexdir_core::effect::{CancelKey, Job, Reply, Slot};
use flexdir_core::item::{Entry, Flags};
use flexdir_core::msg::{Input, Target};
use flexdir_core::state::Pixels;
use flexdir_core::testing::{dir, entry, file, loc, Effects, Harness};
use flexdir_core::viewmode::{ViewMode, Viewport};

fn pixels(shade: u8) -> Pixels {
    Pixels {
        w: 1,
        h: 1,
        rgba: Arc::from([shade, shade, shade, 255]),
    }
}

/// Paths thumbnails were asked for, with the size, in order.
fn thumbs(fx: &Effects) -> Vec<(String, u32)> {
    let asked = fx.jobs().into_iter().filter_map(|(_, job)| match job {
        Job::Thumbnail { at, px } => Some((at.name().to_display(), *px)),
        _ => None,
    });
    asked.collect()
}

/// (extension, is folder, size) type icons were asked for, sorted.
fn icons(fx: &Effects) -> Vec<(String, bool, u32)> {
    let asked = fx.jobs().into_iter().filter_map(|(_, job)| match job {
        Job::TypeIcon { ext, dir, px } => Some((ext.to_display(), *dir, *px)),
        _ => None,
    });
    let mut asked: Vec<_> = asked.collect();
    asked.sort();
    asked
}

/// Key of the latest thumbnail request for `name`: while a folder fills, every batch that
/// changes the drawn rows starts a new generation.
fn thumb_key(fx: &Effects, name: &str) -> CancelKey {
    let found = fx.jobs().into_iter().rev().find(
        |(_, job)| matches!(job, Job::Thumbnail { at, .. } if at.name().to_display() == name),
    );
    found
        .unwrap_or_else(|| panic!("no thumbnail asked for {name}"))
        .0
}

fn image_of(h: &Harness, name: &str) -> Option<Pixels> {
    let cell = h.area().cells.into_iter().find(|c| c.name == name)?;
    h.pixels(cell.image?)
}

fn mixed() -> Vec<Arc<Entry>> {
    vec![
        dir("sub"),
        file("a.txt", 1),
        file("b.PNG", 2),
        entry("cloud.png", 3, Flags::CLOUD),
        entry("tape.png", 3, Flags::OFFLINE),
    ]
}

/// §17.2: the visible rows get their type icon, one request per (extension, kind, size);
/// thumbnails are asked for ordinary files only. A folder has none, and touching a cloud
/// placeholder or an offline file would download it.
#[test]
fn s03_17_2_what_is_asked_for_visible_rows() {
    let mut h = Harness::new();
    h.open("C:\\pics", mixed());
    let fx = h.take_pictures();
    assert_eq!(
        icons(&fx),
        [
            ("".to_string(), true, 16),
            ("png".to_string(), false, 16),
            ("txt".to_string(), false, 16),
        ]
    );
    let mut asked = thumbs(&fx);
    asked.sort();
    asked.dedup();
    assert_eq!(
        asked,
        [("a.txt".to_string(), 16), ("b.PNG".to_string(), 16)]
    );

    // A thousand files of one type are one icon request.
    let mut h = Harness::new();
    let many = (0..1_000)
        .map(|i| file(&format!("f{i:04}.log"), 1))
        .collect();
    h.open("C:\\logs", many);
    assert_eq!(icons(&h.take_pictures()), [("log".to_string(), false, 16)]);
}

/// §17.2-4: the type icons of the drawn rows are filled first; their thumbnails are asked
/// for once every one of those icons is in, as a picture or as none.
#[test]
fn s03_17_2_icons_are_filled_before_thumbnails_are_asked() {
    let mut h = Harness::new();
    h.hold_icons();
    h.open("C:\\pics", vec![file("a.txt", 1), file("b.png", 2)]);
    let fx = h.take_pictures();
    assert_eq!(icons(&fx).len(), 2);
    assert!(thumbs(&fx).is_empty(), "asked {:?}", thumbs(&fx));
    let asked = fx.jobs().into_iter();
    let keys: Vec<CancelKey> = asked
        .filter(|(_, job)| matches!(job, Job::TypeIcon { .. }))
        .map(|(key, _)| key)
        .collect();

    h.reply(keys[0], Reply::Image(Some(pixels(1))));
    assert!(h.take_pictures().is_empty(), "one icon is still out");
    h.reply(keys[1], Reply::Image(None));
    let mut asked = thumbs(&h.take_pictures());
    asked.sort();
    assert_eq!(
        asked,
        [("a.txt".to_string(), 16), ("b.png".to_string(), 16)]
    );

    // Icons that are in already hold nothing back.
    h.open("C:\\more", vec![file("c.png", 1)]);
    let fx = h.take_pictures();
    assert_eq!(thumbs(&fx).last(), Some(&("c.png".to_string(), 16)));
}

/// §17.1: a row draws its thumbnail, else its type icon, else nothing yet. A thumbnail that
/// does not exist is a verdict too: the icon stays and it is not asked again.
#[test]
fn s03_17_1_what_a_row_draws() {
    let mut h = Harness::new();
    h.hold_icons();
    h.open("C:\\pics", vec![file("a.png", 1), file("b.png", 2)]);
    let fx = h.take_pictures();
    assert_eq!(image_of(&h, "a.png").map(|p| p.rgba[0]), None);

    let icon = fx.key_of(|j| matches!(j, Job::TypeIcon { .. })).unwrap();
    h.reply(icon, Reply::Image(Some(pixels(10))));
    assert_eq!(image_of(&h, "a.png").map(|p| p.rgba[0]), Some(10));
    assert_eq!(
        image_of(&h, "b.png").map(|p| p.rgba[0]),
        Some(10),
        "one icon for the type"
    );

    let fx = h.take_pictures();
    let at = |name: &str| loc(&format!("C:\\pics\\{name}"));
    h.reply(
        thumb_key(&fx, "a.png"),
        Reply::Thumbnail {
            at: at("a.png"),
            image: Some(pixels(200)),
        },
    );
    h.reply(
        thumb_key(&fx, "b.png"),
        Reply::Thumbnail {
            at: at("b.png"),
            image: None,
        },
    );
    assert_eq!(image_of(&h, "a.png").map(|p| p.rgba[0]), Some(200));
    assert_eq!(image_of(&h, "b.png").map(|p| p.rgba[0]), Some(10));
    assert!(
        h.take_pictures().jobs().is_empty(),
        "replies ask for nothing more"
    );
}

/// §17.2: scrolling starts a new generation. Requests still running are cancelled and asked
/// again if their row is still there; a row that left gives its picture back, keeps its
/// verdict, and is not asked for again when it returns.
#[test]
fn s03_17_2_scrolling() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    let small = |offset: f32| Input::Viewport {
        tab,
        viewport: Viewport {
            size: (800.0, 48.0),
            offset: (0.0, offset),
        },
    };
    h.input(small(0.0));
    let files = (0..10).map(|i| file(&format!("f{i}.png"), 1)).collect();
    h.open("C:\\pics", files);
    let fx = h.take_pictures();
    let first = thumb_key(&fx, "f0.png");
    h.reply(
        first,
        Reply::Thumbnail {
            at: loc("C:\\pics\\f0.png"),
            image: Some(pixels(7)),
        },
    );
    assert!(image_of(&h, "f0.png").is_some());
    h.take_pictures();

    // Scrolled down: f0 leaves, rows whose request was still running stay, others come.
    let asked_for = |drawn: Vec<String>| -> Vec<(String, u32)> {
        let undecided = drawn.into_iter().filter(|n| n != "f0.png");
        undecided.map(|n| (n, 16)).collect()
    };
    h.input(small(96.0));
    let fx = h.take_pictures();
    assert!(fx.cancels(tab, Slot::Visuals));
    assert!(!h.names().contains(&"f0.png".to_string()));
    assert!(!h.names().is_empty());
    assert_eq!(thumbs(&fx), asked_for(h.names()));
    let late = Reply::Thumbnail {
        at: loc("C:\\pics\\f1.png"),
        image: Some(pixels(9)),
    };
    h.reply(first, late);
    assert!(
        image_of(&h, "f1.png").is_none(),
        "an answer of the old generation is dropped"
    );

    // Back up: f0 has its verdict and is not asked for again; its picture is gone.
    h.input(small(0.0));
    assert!(h.names().contains(&"f0.png".to_string()));
    assert_eq!(thumbs(&h.take_pictures()), asked_for(h.names()));
    assert!(image_of(&h, "f0.png").is_none());

    // The same rows again ask nothing.
    h.input(small(0.0));
    h.select(&["f0.png"]);
    assert!(h.take_pictures().is_empty());
}

/// §17.2: the view mode sets the size; icons are per size, thumbnails already decided are
/// not asked again.
#[test]
fn s03_17_2_request_size_follows_the_view_mode() {
    #[rustfmt::skip]
    const CASES: &[(ViewMode, u32)] = &[
        (ViewMode::Details,    16),
        (ViewMode::List,       16),
        (ViewMode::Tiles,      32),
        (ViewMode::LargeIcons, 96),
    ];
    for &(mode, px) in CASES {
        let mut h = Harness::new();
        h.open("C:\\pics", vec![file("a.png", 1)]);
        h.command(Command::ViewAs(mode), Target::Active);
        let fx = h.take_pictures();
        assert_eq!(
            icons(&fx).last(),
            Some(&("png".to_string(), false, px)),
            "{mode:?}"
        );
        assert_eq!(
            thumbs(&fx).last(),
            Some(&("a.png".to_string(), px)),
            "{mode:?}"
        );
    }

    let mut h = Harness::new();
    h.open("C:\\pics", vec![file("a.png", 1)]);
    let fx = h.take_pictures();
    let reply = Reply::Thumbnail {
        at: loc("C:\\pics\\a.png"),
        image: Some(pixels(1)),
    };
    h.reply(thumb_key(&fx, "a.png"), reply);
    h.command(Command::ViewAs(ViewMode::Tiles), Target::Active);
    let fx = h.take_pictures();
    assert_eq!(icons(&fx), [("png".to_string(), false, 32)]);
    assert!(thumbs(&fx).is_empty(), "the verdict stands");
}

/// §17.3: another folder cancels the generation and forgets the rows; the icon cache stays.
/// A reread keeps the verdicts of rows whose content did not change.
#[test]
fn s03_17_3_folder_change_and_reread() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\one", vec![file("a.png", 1), file("b.png", 1)]);
    let fx = h.take_pictures();
    for name in ["a.png", "b.png"] {
        let reply = Reply::Thumbnail {
            at: loc(&format!("C:\\one\\{name}")),
            image: None,
        };
        h.reply(thumb_key(&fx, name), reply);
    }

    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("a.png", 1), file("b.png", 999)]);
    assert_eq!(
        thumbs(&h.take_pictures()),
        [("b.png".to_string(), 16)],
        "only the file that changed is asked again"
    );

    h.open("C:\\two", vec![file("a.png", 1)]);
    let fx = h.take_pictures();
    assert!(fx.cancels(tab, Slot::Visuals));
    assert!(
        icons(&fx).is_empty(),
        "png was asked once and is not asked again"
    );
    assert_eq!(thumbs(&fx).last(), Some(&("a.png".to_string(), 16)));
}

/// §17.2: pictures are asked for in the screen's pixels, so a type icon is drawn at its own
/// size and not shrunk or stretched by the renderer.
#[test]
fn s03_17_2_request_size_is_in_the_screen_pixels() {
    #[rustfmt::skip]
    const CASES: &[(f32, ViewMode, u32)] = &[
        (1.0,  ViewMode::Details,    16),
        (1.25, ViewMode::Details,    20),
        (1.25, ViewMode::Tiles,      40),
        (1.25, ViewMode::LargeIcons, 120),
        (1.5,  ViewMode::List,       24),
    ];
    for &(scale, mode, px) in CASES {
        let mut h = Harness::new();
        h.input(Input::DisplayScale { scale });
        h.open("C:\\pics", vec![file("a.png", 1)]);
        h.command(Command::ViewAs(mode), Target::Active);
        let fx = h.take_pictures();
        assert_eq!(
            icons(&fx).last(),
            Some(&("png".to_string(), false, px)),
            "{scale} {mode:?}"
        );
        assert_eq!(
            thumbs(&fx).last(),
            Some(&("a.png".to_string(), px)),
            "{scale} {mode:?}"
        );
    }
}

/// §17.2: moved to a monitor of another scale, the rows ask for their icons again at the new
/// size and draw those; a thumbnail's verdict stands, as it does for a change of view mode.
#[test]
fn s03_17_2_a_new_scale_asks_the_icons_again() {
    let mut h = Harness::new();
    h.hold_icons();
    h.open("C:\\pics", vec![file("a.png", 1), file("b.txt", 1)]);
    let fx = h.take_pictures();
    let icon_of = |fx: &Effects, ext: &str| {
        fx.key_of(|j| matches!(j, Job::TypeIcon { ext: e, .. } if e.to_display() == ext))
            .unwrap()
    };
    h.reply(icon_of(&fx, "png"), Reply::Image(None));
    h.reply(icon_of(&fx, "txt"), Reply::Image(Some(pixels(16))));
    let fx = h.take_pictures();
    let reply = Reply::Thumbnail {
        at: loc("C:\\pics\\a.png"),
        image: Some(pixels(1)),
    };
    h.reply(thumb_key(&fx, "a.png"), reply);
    assert_eq!(image_of(&h, "b.txt").map(|p| p.rgba[0]), Some(16));

    h.input(Input::DisplayScale { scale: 1.25 });
    let fx = h.take_pictures();
    assert_eq!(
        icons(&fx),
        [
            ("png".to_string(), false, 20),
            ("txt".to_string(), false, 20)
        ]
    );
    assert!(thumbs(&fx).is_empty(), "the verdict stands");
    assert_eq!(
        image_of(&h, "b.txt").map(|p| p.rgba[0]),
        None,
        "the icon of the old size is not drawn"
    );
    h.reply(icon_of(&fx, "txt"), Reply::Image(Some(pixels(20))));
    assert_eq!(image_of(&h, "b.txt").map(|p| p.rgba[0]), Some(20));
    assert_eq!(image_of(&h, "a.png").map(|p| p.rgba[0]), Some(1));

    h.input(Input::DisplayScale { scale: 1.25 });
    assert!(h.take_pictures().is_empty(), "the same scale asks nothing");
}
