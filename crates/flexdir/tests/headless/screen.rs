//! The window on the windowless Slint test backend, with the runtime behind it and the test
//! in the executor's seat.
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use flexdir::runtime::{Machine, Now, Runtime};
use flexdir::ui::Main;
use flexdir_core::command::Vk;
use flexdir_core::effect::{CancelKey, Effect, IoReply, Job, Reply, Slot};
use flexdir_core::item::{Culture, Entry, TimeZone, UtcTicks};
use flexdir_core::msg::Msg;
use flexdir_core::testing::file;
use i_slint_backend_testing::{ElementHandle, ElementRoot, TestingBackend, TestingBackendOptions};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, LogicalSize, SharedString};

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

pub fn machine(clock: impl Fn() -> Now + 'static) -> Machine {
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

pub fn fixed_clock() -> Now {
    Now {
        utc: UtcTicks(639_028_224_000_000_000),
        mono_ms: 1_000_000,
    }
}

pub fn tick() {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
}

pub fn testing_backend() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .expect("one backend per test thread");
}

/// A modifier key with the virtual key Windows reports for it.
#[derive(Clone, Copy)]
pub enum Held {
    Ctrl,
    Shift,
    Alt,
}

impl Held {
    fn key(self) -> (u16, Key) {
        match self {
            Held::Ctrl => (0x11, Key::Control),
            Held::Shift => (0x10, Key::Shift),
            Held::Alt => (0x12, Key::Alt),
        }
    }
}

pub struct Screen {
    pub ui: Main,
    pub rt: Rc<Runtime>,
    pub asked: Rc<RefCell<Vec<Effect>>>,
    /// What the machine's monotonic clock reads, for tests that let time pass.
    ms: Rc<Cell<u64>>,
}

pub fn screen_with(clock: impl Fn() -> Now + 'static) -> Screen {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let sink = asked.clone();
    start(clock, Rc::new(Cell::new(0)), asked, move |e| {
        sink.borrow_mut().push(e)
    })
}

/// The window with `submit` in the executor's seat instead of the test.
#[cfg(windows)]
pub fn screen_on(submit: impl Fn(Effect) + 'static) -> Screen {
    let started = std::time::Instant::now();
    let clock = move || Now {
        utc: UtcTicks(639_028_224_000_000_000),
        mono_ms: started.elapsed().as_millis() as u64,
    };
    let nothing = Rc::new(RefCell::new(Vec::new()));
    start(clock, Rc::new(Cell::new(0)), nothing, submit)
}

fn start(
    clock: impl Fn() -> Now + 'static,
    ms: Rc<Cell<u64>>,
    asked: Rc<RefCell<Vec<Effect>>>,
    submit: impl Fn(Effect) + 'static,
) -> Screen {
    testing_backend();
    let ui = Main::new().expect("the window builds");
    let rt = flexdir::start(&ui, machine(clock), submit);
    // A zero-sized item area would never ask for cells.
    ui.window().set_size(LogicalSize::new(1000.0, 600.0));
    ui.show().expect("the window shows");
    tick();
    tick();
    Screen { ui, rt, asked, ms }
}

/// The window at 1000x600 with a clock that moves only when the test says so.
pub fn screen() -> Screen {
    let ms = Rc::new(Cell::new(1_000_000u64));
    let read = ms.clone();
    let clock = move || Now {
        utc: UtcTicks(639_028_224_000_000_000),
        mono_ms: read.get(),
    };
    let asked = Rc::new(RefCell::new(Vec::new()));
    let sink = asked.clone();
    start(clock, ms, asked, move |e| sink.borrow_mut().push(e))
}

impl Screen {
    pub fn by_id(&self, id: &str) -> ElementHandle {
        self.all(id)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no element with accessible-id {id}"))
    }

    pub fn all(&self, id: &str) -> Vec<ElementHandle> {
        let id = id.to_string();
        self.ui
            .root_element()
            .query_descendants()
            .match_predicate(move |e| e.accessible_id().as_deref() == Some(id.as_str()))
            .find_all()
    }

    pub fn label(&self, id: &str) -> String {
        self.by_id(id)
            .accessible_label()
            .unwrap_or_default()
            .to_string()
    }

    pub fn status(&self) -> String {
        self.label("status-left")
    }

    pub fn items(&self) -> ElementHandle {
        self.ui
            .root_element()
            .query_descendants()
            .match_id("ItemArea::items")
            .find_first()
            .expect("the item area's scroll view")
    }

    /// The cells inside the item area's viewport, in reading order.
    pub fn cells(&self) -> Vec<ElementHandle> {
        let items = self.items();
        let (origin, size) = (items.absolute_position(), items.size());
        let (right, bottom) = (origin.x + size.width, origin.y + size.height);
        let mut cells: Vec<ElementHandle> = self
            .all("row")
            .into_iter()
            .filter(|r| {
                let (at, size) = (r.absolute_position(), r.size());
                at.y + size.height > origin.y
                    && at.y < bottom
                    && at.x + size.width > origin.x
                    && at.x < right
            })
            .collect();
        cells.sort_by(|a, b| {
            let (a, b) = (a.absolute_position(), b.absolute_position());
            a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x))
        });
        cells
    }

    /// Names of the rows inside the item area's viewport, top to bottom.
    pub fn rows(&self) -> Vec<String> {
        let names = self.cells().into_iter();
        names
            .map(|r| r.accessible_label().unwrap_or_default().to_string())
            .collect()
    }

    pub fn row(&self, name: &str) -> ElementHandle {
        let found = self.cells().into_iter().find(|r| {
            r.accessible_label()
                .is_some_and(|label| label.as_str() == name)
        });
        found.unwrap_or_else(|| panic!("no row {name} in view"))
    }

    /// Names of the rows in view that are drawn selected.
    pub fn selected(&self) -> Vec<String> {
        let chosen = self
            .cells()
            .into_iter()
            .filter(|r| r.accessible_item_selected() == Some(true));
        chosen
            .map(|r| r.accessible_label().unwrap_or_default().to_string())
            .collect()
    }

    pub fn wait(&self, ms: u64) {
        self.ms.set(self.ms.get() + ms);
    }

    fn key_down(&self, vk: u16, text: SharedString) {
        self.rt.bridge().virtual_key_down(vk);
        self.ui
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text });
    }

    fn key_up(&self, text: SharedString) {
        self.ui
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }

    /// A key press as the app gets it on Windows: the virtual key from the window procedure
    /// first, then Slint's own report of the same press with the text it made.
    pub fn press(&self, held: &[Held], vk: Vk, text: impl Into<SharedString>) {
        let text = text.into();
        self.hold(held);
        self.key_down(vk.0, text.clone());
        self.key_up(text);
        self.release(held);
        tick();
    }

    pub fn hold(&self, held: &[Held]) {
        for h in held {
            let (vk, key) = h.key();
            self.key_down(vk, key.into());
        }
    }

    pub fn release(&self, held: &[Held]) {
        for h in held.iter().rev() {
            self.key_up(h.key().1.into());
        }
    }

    /// Characters typed on the main keys: the virtual key of a letter or digit is its
    /// upper-case code.
    pub fn type_text(&self, text: &str) {
        for c in text.chars() {
            let upper = c.to_ascii_uppercase();
            let vk = if upper.is_ascii_alphanumeric() {
                upper as u16
            } else {
                0
            };
            self.press(&[], Vk(vk), c.to_string());
        }
    }

    pub fn click(&self, id: &str) {
        self.by_id(id).mock_single_click(PointerEventButton::Left);
        tick();
    }

    fn middle(of: &ElementHandle) -> LogicalPosition {
        let (at, size) = (of.absolute_position(), of.size());
        LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
    }

    pub fn mouse_down(&self, position: LogicalPosition, button: PointerEventButton) {
        let window = self.ui.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        tick();
    }

    pub fn mouse_move(&self, position: LogicalPosition) {
        self.ui
            .window()
            .dispatch_event(WindowEvent::PointerMoved { position });
        tick();
    }

    pub fn mouse_up(&self, position: LogicalPosition, button: PointerEventButton) {
        self.ui
            .window()
            .dispatch_event(WindowEvent::PointerReleased { position, button });
        tick();
    }

    /// A press and release on the middle of the row `name`, with keys held.
    pub fn click_row(&self, name: &str, held: &[Held], button: PointerEventButton) {
        let at = Self::middle(&self.row(name));
        self.hold(held);
        self.mouse_down(at, button);
        self.mouse_up(at, button);
        self.release(held);
    }

    /// A point of the item area's viewport as a window position.
    pub fn in_items(&self, x: f32, y: f32) -> LogicalPosition {
        let origin = self.items().absolute_position();
        LogicalPosition::new(origin.x + x, origin.y + y)
    }

    /// Clicks the empty part of the address row, types `path` and presses Enter.
    pub fn submit_address(&self, path: &str) {
        self.click("address-blank");
        self.type_text(path);
        self.press(&[], Vk::RETURN, Key::Return);
    }

    pub fn wheel(&self, notches: u32) {
        let items = self.items();
        for _ in 0..notches {
            items.scroll(0.0, -120.0);
            tick();
        }
    }

    /// The latest request the core made in `slot`; everything asked so far is consumed.
    pub fn take(&self, slot: Slot) -> (CancelKey, Job) {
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

    pub fn count(&self, slot: Slot) -> usize {
        let asked = self.asked.borrow();
        let io = asked.iter().filter(|e| match e {
            Effect::Io(r) => r.key.slot == slot,
            _ => false,
        });
        io.count()
    }

    pub fn reply(&self, key: CancelKey, body: Reply) {
        self.rt.dispatch(Msg::Io(IoReply { key, body }));
        tick();
    }

    /// Answers the open in progress the way the executor does: no remembered view, batches
    /// of 1 then 256, the end, then the sort the core asks a worker for.
    pub fn serve(&self, entries: Vec<Arc<Entry>>) -> Opened {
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

    /// Opens `path` from the address box and lists `entries` in it.
    pub fn open(&self, path: &str, entries: Vec<Arc<Entry>>) -> Opened {
        self.submit_address(path);
        self.serve(entries)
    }

    /// Key of the latest request in `slot`, left in place.
    pub fn peek(&self, slot: Slot) -> CancelKey {
        let asked = self.asked.borrow();
        let key = asked.iter().rev().find_map(|e| match e {
            Effect::Io(r) if r.key.slot == slot => Some(r.key),
            _ => None,
        });
        key.unwrap_or_else(|| panic!("the core asked for no {slot:?}"))
    }

    /// Runs the pure job the core handed to a worker, if it asked for one.
    pub fn settle(&self) {
        // A sort or view command stays busy until its view-state save ends.
        let saves: Vec<CancelKey> = self
            .asked
            .borrow()
            .iter()
            .filter_map(|e| match e {
                Effect::Io(r) if matches!(r.job, Job::SaveFolderView(..)) => Some(r.key),
                _ => None,
            })
            .collect();
        if self.count(Slot::Compute) > 0 {
            let (key, job) = self.take(Slot::Compute);
            let Job::Compute(job) = job else {
                panic!("the compute slot carries a compute job");
            };
            self.reply(key, job.run());
        }
        for key in saves {
            self.reply(key, Reply::End(Ok(())));
        }
    }
}

pub struct Opened {
    pub watch: CancelKey,
}

pub fn files(prefix: &str, n: usize) -> Vec<Arc<Entry>> {
    (0..n)
        .map(|i| file(&format!("{prefix}{i:04}.txt"), 10))
        .collect()
}
