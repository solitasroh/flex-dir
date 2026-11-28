//! The session's end (spec 06 §10.3): the state as it is at that moment is on the disk before
//! the answer, whatever the UI thread was in the middle of. The reducer, the window's host and
//! the real executor against a state folder under the temp directory; the windowless backend
//! stands in for the screen.
#![cfg(windows)]

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use flexdir::exec::Exec;
use flexdir::runtime::{Machine, Now, Runtime};
use flexdir::ui::Main;
use flexdir::window::Host;
use flexdir_core::command::MenuId;
use flexdir_core::item::{Culture, TimeZone, UtcTicks};
use flexdir_core::location::Location;
use flexdir_core::msg::{Input, Msg, Target, TimerId};
use flexdir_core::persist::ViewStateDoc;
use flexdir_core::state::TabId;

struct Utc;
impl TimeZone for Utc {
    fn offset_minutes_at(&self, _utc: UtcTicks) -> i32 {
        0
    }
}

struct StateDir(PathBuf);

impl StateDir {
    fn new(test: &str) -> StateDir {
        let name = format!("flexdir-session-{}-{test}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).expect("create the state folder");
        StateDir(path)
    }

    fn location(&self) -> Location {
        let text = self.0.display().to_string();
        Location::parse(&text.encode_utf16().collect::<Vec<_>>()).expect("temp paths parse")
    }

    /// Left and width of the window placement `view-state.json` holds now.
    fn saved_window(&self) -> Option<(f64, f64)> {
        saved_window(&self.0)
    }
}

impl Drop for StateDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn saved_window(dir: &Path) -> Option<(f64, f64)> {
    let bytes = std::fs::read(dir.join("view-state.json")).ok()?;
    let window = ViewStateDoc::parse(&bytes).global().window?;
    Some((window.x, window.w))
}

struct Wired {
    rt: Rc<Runtime>,
    host: Rc<Host>,
    exec: Arc<Exec>,
    /// How far the monotonic clock moves each time it is read.
    step_ms: Rc<Cell<u64>>,
    _ui: Main,
}

fn wired(dir: &StateDir) -> Wired {
    i_slint_backend_testing::init_no_event_loop();
    let ui = Main::new().expect("the window builds");
    let ms = Cell::new(0u64);
    let step_ms = Rc::new(Cell::new(0u64));
    let step = step_ms.clone();
    let machine = Machine {
        culture: Culture {
            group_separator: ",".into(),
            decimal_separator: ".".into(),
            date_separator: "-".into(),
            time_separator: ":".into(),
            short_date: "yyyy-MM-dd".into(),
            short_time: "tt h:mm".into(),
            am: "오전".into(),
            pm: "오후".into(),
        },
        tz: Box::new(Utc),
        clock: Box::new(move || {
            ms.set(ms.get() + step.get());
            Now {
                utc: UtcTicks(639_028_224_000_000_000),
                mono_ms: ms.get(),
            }
        }),
        double_click_ms: 500,
        drag_threshold: (4.0, 4.0),
        profile_folder: None,
        state_folder: Some(dir.location()),
    };
    let exec = Arc::new(Exec::new(Some(dir.location()), || {}));
    let submit = exec.clone();
    let rt = flexdir::start(&ui, machine, move |effect| submit.submit(effect));
    let host = Host::install(&ui, &rt, exec.clone(), Some(dir.location()));
    Wired {
        rt,
        host,
        exec,
        step_ms,
        _ui: ui,
    }
}

fn placed(x: f32, w: f32) -> Msg {
    Msg::Input(Input::WindowPlacement {
        x,
        y: 20.0,
        w,
        h: 600.0,
        maximized: false,
        minimized: false,
    })
}

/// A message that changes nothing: a timer of a tab that does not exist.
fn idle() -> Msg {
    Msg::Timer(TimerId::Backoff(TabId(9_999), 0))
}

#[test]
fn the_state_is_on_the_disk_when_the_session_ends_inside_a_menus_loop() {
    let dir = StateDir::new("menu");
    let wired = wired(&dir);
    wired.rt.dispatch(placed(10.0, 900.0));

    // The tray menu is up, a message loop of its own inside one turn of the runtime, when
    // the session's end arrives.
    let seen = Rc::new(RefCell::new(None));
    let (host, at, read) = (Rc::downgrade(&wired.host), dir.0.clone(), seen.clone());
    wired.host.set_tray_menu(move |_| {
        if let Some(host) = host.upgrade() {
            host.session_ending();
        }
        *read.borrow_mut() = Some(saved_window(&at));
        None
    });
    wired.rt.dispatch(Msg::Input(Input::OpenMenu {
        menu: MenuId::Tray,
        target: Target::Active,
        at: (0, 0),
    }));

    assert_eq!(
        *seen.borrow(),
        Some(Some((10.0, 900.0))),
        "the menu was shown, and the state was saved before the session's end was answered"
    );
    assert!(wired.exec.shutdown(std::time::Duration::from_secs(10)));
}

#[test]
fn the_state_is_on_the_disk_when_the_session_ends_with_messages_left_for_a_later_turn() {
    let dir = StateDir::new("budget");
    let wired = wired(&dir);
    wired.rt.dispatch(placed(30.0, 1_000.0));
    // From here every look at the clock uses up a turn's whole budget: one message is
    // handled and the rest wait for a turn that never comes.
    wired.step_ms.set(10);
    wired.rt.dispatch_all(std::iter::repeat_with(idle).take(8));

    wired.host.session_ending();

    assert_eq!(dir.saved_window(), Some((30.0, 1_000.0)));
    assert!(wired.exec.shutdown(std::time::Duration::from_secs(10)));
}
