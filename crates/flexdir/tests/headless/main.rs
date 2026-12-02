//! The screen, the bridge and the real reducer on the windowless Slint test backend. The test
//! plays the executor: it takes the effects the core asked for and feeds the replies back.
//! Every assertion reads what reached the screen, through `accessible-id`.
mod chrome;
mod elements;
mod input;
mod panes;
#[path = "../png/mod.rs"]
mod png;
mod scene;
mod screen;
mod shots;
mod titlebar;
#[cfg(windows)]
mod wired;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use flexdir::runtime::{Now, Runtime};
use flexdir::ui::{FocusZone, Main};
use flexdir_core::command::Vk;
use flexdir_core::effect::{Effect, Job, Reply, Slot};
use flexdir_core::item::{FolderChange, TimeZone, UtcTicks};
use flexdir_core::msg::{Input, Life, Msg};
use flexdir_core::testing::{dir, file};
use flexdir_core::text::WStr;
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::ComponentHandle;

use screen::{
    files, fixed_clock, machine, screen, screen_on_machine, screen_with, testing_backend, tick,
};

#[test]
fn typing_an_address_and_enter_fills_the_list_progressively() {
    let s = screen();
    s.submit_address("C:\\work");

    let (view, _) = s.take(Slot::ViewState);
    s.reply(view, Reply::FolderView(None));
    assert_eq!(s.status(), "항목 0개 읽는 중\u{2026}");
    assert_eq!(s.rows(), Vec::<String>::new());

    let (listing, _) = s.take(Slot::Enumerate);
    s.reply(listing, Reply::Batch(vec![dir("sub")]));
    assert_eq!(s.status(), "항목 1개 읽는 중\u{2026}");
    assert_eq!(s.rows(), ["sub"]);

    s.reply(listing, Reply::Batch(files("b", 256)));
    s.reply(listing, Reply::End(Ok(())));
    s.settle();
    assert_eq!(s.status(), "항목 257개");
    assert_eq!(s.rows()[..3], ["sub", "b0000.txt", "b0001.txt"]);
    assert_eq!(s.label("status-view"), "자세히");
    assert_eq!(
        s.all("status-left").len(),
        1,
        "one status bar for the one pane"
    );
    assert_eq!(s.label("tab"), "work");
    let crumbs: Vec<String> = s
        .all("crumb")
        .iter()
        .map(|c| c.accessible_label().unwrap_or_default().to_string())
        .collect();
    assert_eq!(crumbs, ["C:", "work"]);
}

#[test]
fn only_the_visible_window_is_drawn_and_the_wheel_moves_it() {
    let s = screen();
    s.submit_address("C:\\big");
    s.serve(files("f", 3000));

    let before = s.rows();
    assert_eq!(before[0], "f0000.txt");
    assert!(s.all("row").len() < 60, "{} rows drawn", s.all("row").len());

    s.wheel(10);
    let after = s.rows();
    assert_ne!(after[0], before[0]);
    assert!(!after.contains(&"f0000.txt".to_string()));
    assert!(s.all("row").len() < 60, "{} rows drawn", s.all("row").len());
    assert_eq!(s.status(), "항목 3,000개");
}

#[test]
fn a_late_batch_of_the_folder_left_behind_never_reaches_the_screen() {
    let s = screen();
    s.submit_address("C:\\second\\first");
    let (view, _) = s.take(Slot::ViewState);
    s.reply(view, Reply::FolderView(None));
    let (first, _) = s.take(Slot::Enumerate);
    s.reply(first, Reply::Batch(vec![file("from-first.txt", 1)]));
    assert_eq!(s.rows(), ["from-first.txt"]);

    // Up to `C:\second`: an address is not taken while the open it started still runs.
    s.click("nav-up");
    let (view, _) = s.take(Slot::ViewState);
    s.reply(view, Reply::FolderView(None));
    s.reply(first, Reply::Batch(files("stale", 50)));
    s.reply(first, Reply::End(Ok(())));
    assert_eq!(s.rows(), ["from-first.txt"]);
    assert_eq!(s.status(), "항목 0개 읽는 중\u{2026}");

    let (second, _) = s.take(Slot::Enumerate);
    s.reply(second, Reply::Batch(vec![file("from-second.txt", 1)]));
    s.reply(second, Reply::End(Ok(())));
    assert_eq!(s.rows(), ["from-second.txt"]);
    assert_eq!(s.status(), "항목 1개");
}

#[test]
fn a_new_folder_starts_at_the_top_even_when_the_last_one_was_scrolled() {
    let s = screen();
    s.submit_address("C:\\big");
    s.serve(files("f", 3000));
    s.wheel(10);
    assert_ne!(s.rows()[0], "f0000.txt");

    s.submit_address("C:\\other");
    s.serve(files("g", 3000));
    assert_eq!(s.rows()[0], "g0000.txt");
}

#[test]
fn a_watched_change_updates_the_rows_and_keeps_the_scroll_position() {
    let s = screen();
    s.submit_address("C:\\big");
    let opened = s.serve(files("f", 3000));
    s.wheel(10);
    let before = s.rows();
    let anchor = before[2].clone();
    let added = format!("{}-added", anchor.trim_end_matches(".txt"));

    s.reply(
        opened.watch,
        Reply::Changes(vec![FolderChange::Added(WStr::from(added.as_str()))]),
    );
    let (stat, job) = s.take(Slot::Stat);
    let Job::Stat { names, .. } = job else {
        panic!("the stat slot carries a stat job");
    };
    s.reply(
        stat,
        Reply::Stat(vec![(names[0].clone(), Some(file(&added, 5)))]),
    );
    s.settle();

    let after = s.rows();
    assert_eq!(s.status(), "항목 3,001개");
    assert_eq!(after[0], before[0], "the first visible row stayed");
    assert_eq!(
        after[2], added,
        "it sorts just before the row it was named after"
    );
    assert_eq!(after[3], anchor);
}

#[test]
fn navigation_buttons_and_breadcrumbs_open_folders() {
    let s = screen();
    s.submit_address("C:\\a\\b");
    s.serve(vec![file("in-b.txt", 1)]);

    s.click("nav-up");
    s.serve(vec![dir("b")]);
    assert_eq!(s.label("tab"), "a");
    assert_eq!(s.rows(), ["b"]);

    s.click("nav-back");
    s.serve(vec![file("in-b.txt", 1)]);
    assert_eq!(s.label("tab"), "b");

    s.click("nav-refresh");
    assert_eq!(s.count(Slot::ViewState), 1, "refresh rereads the folder");
    s.serve(vec![file("in-b.txt", 1), file("new.txt", 1)]);
    assert_eq!(s.rows(), ["in-b.txt", "new.txt"]);

    s.all("crumb")[0].mock_single_click(PointerEventButton::Left);
    tick();
    s.serve(vec![dir("a")]);
    assert_eq!(s.label("tab"), "C:\\");

    s.click("nav-back");
    s.serve(vec![file("in-b.txt", 1)]);
    assert_eq!(s.label("tab"), "b");
    s.click("nav-forward");
    s.serve(vec![dir("a")]);
    assert_eq!(s.label("tab"), "C:\\");
}

#[test]
fn a_rejected_address_shows_its_reason_and_escape_leaves_the_edit_box() {
    let s = screen();
    s.submit_address("not a path");
    assert_eq!(s.count(Slot::ViewState), 0);
    assert!(!s.status().is_empty());

    assert_eq!(s.ui.get_focus_zone(), FocusZone::Address);
    assert_eq!(
        s.by_id("address").accessible_value().as_deref(),
        Some("not a path"),
        "the typed text is kept so the typo can be fixed"
    );
    s.press(&[], Vk::ESCAPE, Key::Escape);
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);
    assert!(s.all("address").is_empty());
}

#[test]
fn an_empty_folder_says_so_in_the_item_area_and_the_status_bar() {
    let s = screen();
    s.submit_address("C:\\empty");
    s.serve(Vec::new());
    assert_eq!(s.label("empty-text"), "이 폴더는 비어 있습니다.");
    assert_eq!(s.status(), "빈 폴더");
}

#[test]
fn closing_the_window_hides_it() {
    let s = screen();
    s.ui.window().dispatch_event(WindowEvent::CloseRequested);
    tick();
    assert!(!s.ui.window().is_visible());
}

#[test]
fn the_title_bar_close_button_hides_the_window_too() {
    let s = screen();
    assert!(s.ui.window().is_visible());
    s.click("caption-close");
    assert!(!s.ui.window().is_visible());
}

#[test]
fn a_message_sent_while_one_is_being_handled_waits_its_turn() {
    testing_backend();
    let ui = Main::new().expect("the window builds");
    let slot: Rc<RefCell<Option<Rc<Runtime>>>> = Rc::new(RefCell::new(None));
    let asked = Rc::new(RefCell::new(Vec::new()));
    let (inner, seen) = (slot.clone(), asked.clone());
    // `submit` runs in the middle of a dispatch, like a drop inside a drag-out loop. The
    // open's watch request sends a second message from in there: the window lost
    // activation, which asks for a save.
    let rt = flexdir::start(&ui, machine(fixed_clock), move |e| {
        let Effect::Io(r) = e else { return };
        match (r.key.slot, &r.job) {
            (Slot::Watch, _) => {
                let rt = inner.borrow().clone().expect("the runtime is up");
                rt.dispatch(Msg::Life(Life::WindowDeactivated));
            }
            (Slot::ViewState, _) => seen.borrow_mut().push("view"),
            (_, Job::SaveGlobal(_)) => seen.borrow_mut().push("save"),
            _ => {}
        }
    });
    *slot.borrow_mut() = Some(rt.clone());

    rt.dispatch(Msg::Input(Input::AddressSubmit {
        tab: flexdir_core::state::TabId(2),
        text: "C:\\first".into(),
    }));
    assert_eq!(
        *asked.borrow(),
        ["view", "save"],
        "the open's effects all went out before the second message was handled"
    );
}

#[test]
fn one_wake_handles_eight_milliseconds_of_messages_and_the_rest_comes_next() {
    // Every reading of this clock is 3 ms after the one before.
    let ms = Rc::new(Cell::new(0u64));
    let s = screen_with(move || {
        ms.set(ms.get() + 3);
        Now {
            utc: UtcTicks(639_028_224_000_000_000),
            mono_ms: ms.get(),
        }
    });
    // Each of these asks for one save: nothing was saved yet, so every one differs from it.
    let losses = (0..10).map(|_| Msg::Life(Life::WindowDeactivated));
    s.rt.dispatch_all(losses);
    let first_wake = s.count(Slot::Store);
    assert!(
        (1..10).contains(&first_wake),
        "{first_wake} of 10 handled in one wake"
    );
    for _ in 0..20 {
        tick();
    }
    assert_eq!(s.count(Slot::Store), 10);
}

/// A time zone that fails once after it is told to: the reducer asks it inside a step.
struct Faulty(Rc<Cell<bool>>);

impl TimeZone for Faulty {
    fn offset_minutes_at(&self, _utc: UtcTicks) -> i32 {
        assert!(!self.0.replace(false), "the time zone gave out");
        0
    }
}

#[test]
fn a_panicking_step_does_not_take_the_window_down_and_the_crash_bar_says_so() {
    let broken = Rc::new(Cell::new(false));
    let zone = Faulty(broken.clone());
    let s = screen_on_machine(|m| m.tz = Box::new(zone));
    assert!(s.all("crash-text").is_empty());

    // The first item of a folder is timed, and the note of it asks the zone.
    broken.set(true);
    s.submit_address("C:\\work");
    let (view, _) = s.take(Slot::ViewState);
    s.reply(view, Reply::FolderView(None));
    let (listing, _) = s.take(Slot::Enumerate);
    s.reply(listing, Reply::Batch(vec![file("a.txt", 1)]));
    s.reply(listing, Reply::End(Ok(())));
    tick();
    assert_eq!(
        s.label("crash-text"),
        "문제가 생겼지만 계속 쓸 수 있습니다 \u{2014} panic (error.log)"
    );
    assert_eq!(s.label("crash-dismiss"), "닫기");

    s.click("crash-dismiss");
    assert!(s.all("crash-text").is_empty());
    s.submit_address("C:\\other");
    s.serve(vec![file("still-here.txt", 1)]);
    assert_eq!(s.rows(), ["still-here.txt"]);
}
