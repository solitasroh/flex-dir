//! The screen, the bridge and the real reducer on the windowless Slint test backend. The test
//! plays the executor: it takes the effects the core asked for and feeds the replies back.
//! Every assertion reads what reached the screen, through `accessible-id`.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use flexdir::runtime::{Machine, Now, Runtime};
use flexdir::ui::Main;
use flexdir_core::effect::{CancelKey, Effect, IoReply, Job, Reply, Slot};
use flexdir_core::item::{Culture, Entry, FolderChange, TimeZone, UtcTicks};
use flexdir_core::msg::{Input, Life, Msg};
use flexdir_core::testing::{dir, file};
use flexdir_core::text::WStr;
use i_slint_backend_testing::{ElementHandle, ElementRoot, TestingBackend, TestingBackendOptions};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalSize, SharedString};
use std::sync::Arc;

struct Utc;
impl TimeZone for Utc {
    fn offset_minutes_at(&self, _utc: UtcTicks) -> i32 {
        0
    }
}

fn culture() -> Culture {
    Culture {
        group_separator: ",".into(),
        decimal_separator: ".".into(),
        date_separator: "-".into(),
        time_separator: ":".into(),
        short_date: "yyyy-MM-dd".into(),
        short_time: "tt h:mm".into(),
        am: "오전".into(),
        pm: "오후".into(),
    }
}

fn machine(clock: impl Fn() -> Now + 'static) -> Machine {
    Machine {
        culture: culture(),
        tz: Box::new(Utc),
        clock: Box::new(clock),
        double_click_ms: 500,
        drag_threshold: (4.0, 4.0),
        profile_folder: None,
        state_folder: None,
    }
}

fn fixed_clock() -> Now {
    Now {
        utc: UtcTicks(639_028_224_000_000_000),
        mono_ms: 1_000_000,
    }
}

fn tick() {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
}

/// The window with the runtime behind it and the test in the executor's seat.
struct Screen {
    ui: Main,
    rt: Rc<Runtime>,
    asked: Rc<RefCell<Vec<Effect>>>,
}

fn screen_with(clock: impl Fn() -> Now + 'static) -> Screen {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .expect("one backend per test thread");
    let ui = Main::new().expect("the window builds");
    let asked = Rc::new(RefCell::new(Vec::new()));
    let sink = asked.clone();
    let rt = flexdir::start(&ui, machine(clock), move |e| sink.borrow_mut().push(e));
    // A zero-sized item area would never ask for cells.
    ui.window().set_size(LogicalSize::new(1000.0, 600.0));
    ui.show().expect("the window shows");
    tick();
    tick();
    Screen { ui, rt, asked }
}

fn screen() -> Screen {
    screen_with(fixed_clock)
}

impl Screen {
    fn by_id(&self, id: &str) -> ElementHandle {
        self.all(id)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no element with accessible-id {id}"))
    }

    fn all(&self, id: &str) -> Vec<ElementHandle> {
        let id = id.to_string();
        self.ui
            .root_element()
            .query_descendants()
            .match_predicate(move |e| e.accessible_id().as_deref() == Some(id.as_str()))
            .find_all()
    }

    fn label(&self, id: &str) -> String {
        self.by_id(id)
            .accessible_label()
            .unwrap_or_default()
            .to_string()
    }

    fn status(&self) -> String {
        self.label("status-left")
    }

    fn items(&self) -> ElementHandle {
        self.ui
            .root_element()
            .query_descendants()
            .match_id("ItemArea::items")
            .find_first()
            .expect("the item area's scroll view")
    }

    /// Names of the rows inside the item area's viewport, top to bottom.
    fn rows(&self) -> Vec<String> {
        let items = self.items();
        let top = items.absolute_position().y;
        let bottom = top + items.size().height;
        let mut rows: Vec<(f32, String)> = self
            .all("row")
            .into_iter()
            .map(|r| {
                let (y, h) = (r.absolute_position().y, r.size().height);
                let name = r.accessible_label().unwrap_or_default().to_string();
                (y, h, name)
            })
            .filter(|(y, h, _)| y + h > top && *y < bottom)
            .map(|(y, _, name)| (y, name))
            .collect();
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        rows.into_iter().map(|(_, name)| name).collect()
    }

    fn key(&self, pressed: SharedString) {
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::KeyPressed {
            text: pressed.clone(),
        });
        window.dispatch_event(WindowEvent::KeyReleased { text: pressed });
        tick();
    }

    fn type_text(&self, text: &str) {
        for c in text.chars() {
            self.key(c.to_string().into());
        }
    }

    fn click(&self, id: &str) {
        self.by_id(id).mock_single_click(PointerEventButton::Left);
        tick();
    }

    /// Clicks the empty part of the address row, types `path` and presses Enter.
    fn submit_address(&self, path: &str) {
        self.click("address-blank");
        self.type_text(path);
        self.key(Key::Return.into());
    }

    fn wheel(&self, notches: u32) {
        let items = self.items();
        for _ in 0..notches {
            items.scroll(0.0, -120.0);
            tick();
        }
    }

    /// The latest request the core made in `slot`; everything asked so far is consumed.
    fn take(&self, slot: Slot) -> (CancelKey, Job) {
        let asked = std::mem::take(&mut *self.asked.borrow_mut());
        asked
            .into_iter()
            .rev()
            .find_map(|e| match e {
                Effect::Io(r) if r.key.slot == slot => Some((r.key, r.job)),
                _ => None,
            })
            .unwrap_or_else(|| panic!("the core asked for no {slot:?}"))
    }

    fn count(&self, slot: Slot) -> usize {
        let asked = self.asked.borrow();
        let io = asked.iter().filter(|e| match e {
            Effect::Io(r) => r.key.slot == slot,
            _ => false,
        });
        io.count()
    }

    fn reply(&self, key: CancelKey, body: Reply) {
        self.rt.dispatch(Msg::Io(IoReply { key, body }));
        tick();
    }

    /// Answers the open in progress the way the executor does: no remembered view, batches
    /// of 1 then 256, the end, then the sort the core asks a worker for.
    fn serve(&self, entries: Vec<Arc<Entry>>) -> Opened {
        let watch = self.peek(Slot::Watch);
        let (view, _) = self.take(Slot::ViewState);
        self.reply(view, Reply::FolderView(None));
        let (listing, _) = self.take(Slot::Enumerate);
        let mut rest = entries.as_slice();
        let mut size = 1;
        while !rest.is_empty() {
            let (batch, tail) = rest.split_at(size.min(rest.len()));
            self.reply(listing, Reply::Batch(batch.to_vec()));
            rest = tail;
            size = 256;
        }
        self.reply(listing, Reply::End(Ok(())));
        self.settle();
        Opened { watch }
    }

    /// Key of the latest request in `slot`, left in place.
    fn peek(&self, slot: Slot) -> CancelKey {
        let asked = self.asked.borrow();
        let key = asked.iter().rev().find_map(|e| match e {
            Effect::Io(r) if r.key.slot == slot => Some(r.key),
            _ => None,
        });
        key.unwrap_or_else(|| panic!("the core asked for no {slot:?}"))
    }

    /// Runs the pure job the core handed to a worker, if it asked for one.
    fn settle(&self) {
        if self.count(Slot::Compute) == 0 {
            return;
        }
        let (key, job) = self.take(Slot::Compute);
        let Job::Compute(job) = job else {
            panic!("the compute slot carries a compute job");
        };
        self.reply(key, job.run());
    }
}

struct Opened {
    watch: CancelKey,
}

fn files(prefix: &str, n: usize) -> Vec<Arc<Entry>> {
    (0..n)
        .map(|i| file(&format!("{prefix}{i:04}.txt"), 10))
        .collect()
}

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
    assert_eq!(s.label("status-split"), "1분할");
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
    s.submit_address("C:\\first");
    let (view, _) = s.take(Slot::ViewState);
    s.reply(view, Reply::FolderView(None));
    let (first, _) = s.take(Slot::Enumerate);
    s.reply(first, Reply::Batch(vec![file("from-first.txt", 1)]));
    assert_eq!(s.rows(), ["from-first.txt"]);

    s.submit_address("C:\\second");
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

    s.click("address-blank");
    assert_eq!(s.ui.get_focus_zone(), "address");
    assert_eq!(
        s.by_id("address").accessible_value().as_deref(),
        Some("not a path"),
        "the typed text is kept so the typo can be fixed"
    );
    s.key(Key::Escape.into());
    assert_eq!(s.ui.get_focus_zone(), "list");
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
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .expect("one backend per test thread");
    let ui = Main::new().expect("the window builds");
    let slot: Rc<RefCell<Option<Rc<Runtime>>>> = Rc::new(RefCell::new(None));
    let view_reads = Rc::new(RefCell::new(Vec::new()));
    let (inner, seen) = (slot.clone(), view_reads.clone());
    // `submit` runs in the middle of a dispatch, like a drop inside a drag-out loop. The
    // first open's watch request sends a second open from in there.
    let rt = flexdir::start(&ui, machine(fixed_clock), move |e| {
        let Effect::Io(r) = e else { return };
        match (r.key.slot, r.key.gen) {
            (Slot::Watch, 1) => {
                let rt = inner.borrow().clone().expect("the runtime is up");
                rt.dispatch(Msg::Input(Input::AddressSubmit {
                    tab: flexdir_core::state::TabId(2),
                    text: "C:\\second".into(),
                }));
            }
            (Slot::ViewState, gen) => seen.borrow_mut().push(gen),
            _ => {}
        }
    });
    *slot.borrow_mut() = Some(rt.clone());

    rt.dispatch(Msg::Input(Input::AddressSubmit {
        tab: flexdir_core::state::TabId(2),
        text: "C:\\first".into(),
    }));
    assert_eq!(
        *view_reads.borrow(),
        [1, 2],
        "the first open's effects all went out before the second open was handled"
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
    let submits = (0..10).map(|i| {
        Msg::Input(Input::AddressSubmit {
            tab: flexdir_core::state::TabId(2),
            text: format!("C:\\dir{i}"),
        })
    });
    s.rt.dispatch_all(submits);
    let first_wake = s.count(Slot::ViewState);
    assert!(
        (1..10).contains(&first_wake),
        "{first_wake} of 10 handled in one wake"
    );
    for _ in 0..20 {
        tick();
    }
    assert_eq!(s.count(Slot::ViewState), 10);
}

#[test]
fn a_panicking_step_does_not_take_the_window_down() {
    let s = screen();
    // The lifecycle rules are not written yet, so this message panics inside the reducer.
    s.rt.dispatch(Msg::Life(Life::WindowDeactivated));
    s.submit_address("C:\\work");
    s.serve(vec![file("still-here.txt", 1)]);
    assert_eq!(s.rows(), ["still-here.txt"]);
}
