//! The message pump. Owns `App`; `dispatch` is the only way in, `view::project` the only way
//! out. Everything here runs on the UI thread.
//!
//! Re-entry: a UI action may block in a modal loop (menu, drag-out) and a message may arrive
//! inside it. So `App` is never borrowed while effects or UI actions run, and a `dispatch`
//! that finds one in progress only queues. `dispatch_now` is the one way past that queue.
//!
//! Panics (spec 06 §11): one in a reducer step, the projection, the synchronization or a UI
//! action is caught where it happens and comes back as `Life::Panicked`, so the core's crash
//! rule decides and `error.log` gets its entry. `guard` does the same for the UI thread's
//! code that runs outside a turn.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::time::Duration;

use flexdir_core::effect::{Effect, UiAction};
use flexdir_core::item::{Culture, TimeZone, UtcTicks};
use flexdir_core::location::Location;
use flexdir_core::msg::{Life, Msg};
use flexdir_core::state::App;
use flexdir_core::update::{self, Env};
use flexdir_core::view::{self, AppView};

use crate::bridge::Bridge;
use crate::panics::{self, located};

/// Takes a UI action before the screen does, with the projection the screen was just given;
/// what it hands back goes on to the screen.
type Host = Rc<dyn Fn(UiAction, &AppView) -> Option<UiAction>>;

/// Ends the process once the crash rule gave up; it is given the `error.log` entry to write.
type FatalExit = Rc<dyn Fn(&str)>;

/// A turn in progress, for as long as this lives: a turn that ends by unwinding must not
/// leave every later message queued for good.
struct Turn<'a>(&'a Cell<bool>);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

const UNKNOWN_VERSION: &str = "알 수 없음";

/// What the settings panel shows (spec 06 §15): the informational version without its `+`
/// build metadata (a `-` prerelease stays), else the assembly version, else `알 수 없음`.
pub fn shown_version(informational: Option<&str>, assembly: Option<&str>) -> String {
    let present = |v: Option<&str>| v.filter(|v| !v.trim().is_empty()).map(str::to_string);
    if let Some(v) = present(informational) {
        return v.split('+').next().unwrap_or_default().to_string();
    }
    present(assembly).unwrap_or_else(|| UNKNOWN_VERSION.to_string())
}

/// One wake handles this much; the rest waits for the next turn of the event loop so input
/// is not starved by a long run of replies.
const BUDGET_MS: u64 = 8;

#[derive(Clone, Copy)]
pub struct Now {
    pub utc: UtcTicks,
    /// Monotonic.
    pub mono_ms: u64,
}

/// What the core's `Env` needs from the machine. The core reads none of it itself.
pub struct Machine {
    pub culture: Culture,
    pub tz: Box<dyn TimeZone>,
    pub clock: Box<dyn Fn() -> Now>,
    pub double_click_ms: u32,
    pub drag_threshold: (f32, f32),
    pub profile_folder: Option<Location>,
    pub state_folder: Option<Location>,
}

pub struct Runtime {
    app: RefCell<App>,
    inbox: RefCell<VecDeque<Msg>>,
    draining: Cell<bool>,
    /// UI actions of steps taken by `dispatch_now`, for the next synchronization.
    late: RefCell<Vec<UiAction>>,
    /// `App` changed since the screen was last given it.
    stale: Cell<bool>,
    machine: Machine,
    /// In the screen's unit at the window's present scale; `machine` holds the first one.
    drag_threshold: Cell<(f32, f32)>,
    /// The workspace's version, the one the executable's version resource and the package
    /// carry, as the settings panel shows it.
    version: String,
    bridge: Rc<Bridge>,
    submit: Box<dyn Fn(Effect)>,
    host: RefCell<Option<Host>>,
    fatal_exit: RefCell<Option<FatalExit>>,
    next_wake: slint::Timer,
    me: Weak<Runtime>,
}

impl Runtime {
    pub fn new(
        app: App,
        machine: Machine,
        bridge: Rc<Bridge>,
        submit: impl Fn(Effect) + 'static,
    ) -> Rc<Runtime> {
        panics::remember_where();
        Rc::new_cyclic(|me| Runtime {
            app: RefCell::new(app),
            inbox: RefCell::new(VecDeque::new()),
            draining: Cell::new(false),
            late: RefCell::new(Vec::new()),
            stale: Cell::new(false),
            drag_threshold: Cell::new(machine.drag_threshold),
            machine,
            version: shown_version(option_env!("CARGO_PKG_VERSION"), None),
            bridge,
            submit: Box::new(submit),
            host: RefCell::new(None),
            fatal_exit: RefCell::new(None),
            next_wake: slint::Timer::default(),
            me: me.clone(),
        })
    }

    pub fn bridge(&self) -> &Rc<Bridge> {
        &self.bridge
    }

    /// The OS window's side of the UI actions: showing, hiding and placing the window, and
    /// the tray menu. The screen itself knows none of them.
    pub fn set_host(&self, host: impl Fn(UiAction, &AppView) -> Option<UiAction> + 'static) {
        *self.host.borrow_mut() = Some(Rc::new(host));
    }

    /// The drag distance changed with the window's scale; the core and the screen both
    /// measure with it.
    pub fn set_drag_threshold(&self, threshold: (f32, f32)) {
        self.drag_threshold.set(threshold);
        self.bridge.set_drag_threshold(threshold);
    }

    /// What the crash rule's giving up runs. It gets no projection and waits for none: the
    /// projection may be what keeps panicking.
    pub fn set_fatal_exit(&self, exit: impl Fn(&str) + 'static) {
        *self.fatal_exit.borrow_mut() = Some(Rc::new(exit));
    }

    /// Runs UI-thread code that is not part of a turn (a window procedure's callback, a
    /// timer). A panic in it goes to the crash rule like one inside a turn; `None` then.
    pub fn guard<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        match located(f) {
            Ok(value) => Some(value),
            Err(what) => {
                self.dispatch(Msg::Life(Life::Panicked { what }));
                None
            }
        }
    }

    pub fn dispatch(&self, msg: Msg) {
        self.dispatch_all(Some(msg));
    }

    /// Everything queued is handled before the screen is synchronized, once.
    pub fn dispatch_all(&self, msgs: impl IntoIterator<Item = Msg>) {
        self.inbox.borrow_mut().extend(msgs);
        self.drain();
    }

    /// Handles `msg` before this returns: ahead of the mailbox, past a turn's budget, and
    /// inside a turn already in progress. What it asks of the executor is submitted at once.
    /// For the session's end, whose save must be under way when this returns (spec 06
    /// §10.3); everything else keeps its place in the queue.
    pub fn dispatch_now(&self, msg: Msg) {
        // Neither the reducer nor the projection runs a message loop, so this never arrives
        // while `App` is borrowed.
        let now = (self.machine.clock)();
        let mut actions = Vec::new();
        for effect in self.step(msg, now) {
            self.route(effect, &mut actions);
        }
        self.late.borrow_mut().extend(actions);
        self.stale.set(true);
        self.drain();
    }

    /// The executor's share of a step goes out at once and the screen's waits for the
    /// synchronization. The fatal exit waits for nothing.
    fn route(&self, effect: Effect, actions: &mut Vec<UiAction>) {
        match effect {
            Effect::Ui(UiAction::Fatal { entry }) => {
                let exit = self.fatal_exit.borrow().clone();
                match exit {
                    Some(exit) => exit(&entry),
                    None => eprintln!("flex-dir: fatal: {entry}"),
                }
            }
            Effect::Ui(action) => actions.push(action),
            other => (self.submit)(other),
        }
    }

    fn panicked(&self, what: String) {
        self.inbox
            .borrow_mut()
            .push_back(Msg::Life(Life::Panicked { what }));
    }

    fn drain(&self) {
        if self.draining.replace(true) {
            return;
        }
        let _turn = Turn(&self.draining);
        let started = (self.machine.clock)().mono_ms;
        loop {
            self.stale.set(false);
            let mut actions = std::mem::take(&mut *self.late.borrow_mut());
            let mut handled_any = false;
            let mut over_budget = false;
            loop {
                let now = (self.machine.clock)();
                if handled_any && now.mono_ms.saturating_sub(started) >= BUDGET_MS {
                    over_budget = !self.inbox.borrow().is_empty();
                    break;
                }
                let Some(msg) = self.inbox.borrow_mut().pop_front() else {
                    break;
                };
                handled_any = true;
                for effect in self.step(msg, now) {
                    self.route(effect, &mut actions);
                }
            }
            self.show(actions);
            if self.inbox.borrow().is_empty() && !self.stale.get() {
                break;
            }
            if over_budget {
                self.wake_later();
                break;
            }
        }
    }

    /// Gives the screen the state as it is now, then runs the UI actions. Each part that
    /// panics is reported and the rest still runs; without a projection the actions wait
    /// for the next one.
    fn show(&self, actions: Vec<UiAction>) {
        let projecting = located(|| {
            #[cfg(all(test, windows))]
            tests::trip(tests::Stage::Project);
            let app = self.app.borrow();
            let projected = view::project(&app);
            let pixels = |key| view::pixels(&app, key);
            self.bridge.load_images(&projected, &actions, pixels);
            projected
        });
        let projected = match projecting {
            Ok(projected) => projected,
            Err(what) => {
                self.late.borrow_mut().splice(0..0, actions);
                return self.panicked(what);
            }
        };
        let synchronizing = located(|| {
            #[cfg(all(test, windows))]
            tests::trip(tests::Stage::Sync);
            self.bridge.sync(&projected);
        });
        if let Err(what) = synchronizing {
            self.panicked(what);
        }
        let host = self.host.borrow().clone();
        for action in actions {
            let acting = located(|| {
                #[cfg(all(test, windows))]
                tests::trip(tests::Stage::Action);
                let left = match &host {
                    Some(host) => host(action, &projected),
                    None => Some(action),
                };
                if let Some(action) = left {
                    self.bridge.run(action);
                }
            });
            if let Err(what) = acting {
                self.panicked(what);
            }
        }
    }

    fn wake_later(&self) {
        let me = self.me.clone();
        self.next_wake
            .start(slint::TimerMode::SingleShot, Duration::ZERO, move || {
                if let Some(rt) = me.upgrade() {
                    rt.drain();
                }
            });
    }

    /// One reducer step. A panic inside it comes back as `Life::Panicked` for the core's
    /// crash rule; the state the step half-changed is not rolled back.
    fn step(&self, msg: Msg, now: Now) -> Vec<Effect> {
        let reporting_panic = matches!(msg, Msg::Life(Life::Panicked { .. }));
        let m = &self.machine;
        let env = Env {
            now: now.utc,
            mono_ms: now.mono_ms,
            tz: m.tz.as_ref(),
            culture: &m.culture,
            double_click_ms: m.double_click_ms,
            drag_threshold: self.drag_threshold.get(),
            profile_folder: m.profile_folder.clone(),
            state_folder: m.state_folder.clone(),
            version: &self.version,
        };
        match located(|| update::step(&mut self.app.borrow_mut(), msg, &env)) {
            Ok(effects) => effects,
            // A crash rule that itself panics must not feed itself.
            Err(what) if reporting_panic => {
                eprintln!("flex-dir: panic while handling a panic: {what}");
                Vec::new()
            }
            Err(what) => {
                self.panicked(what);
                Vec::new()
            }
        }
    }
}

/// A panic outside the reducer goes the reducer's way (spec 06 §11): the crash rule, an
/// `error.log` entry, and a runtime that still takes what comes next. The real executor
/// writes into a state folder under the temp directory.
#[cfg(all(test, windows))]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::Duration;

    use flexdir_core::effect::{Effect, IoRequest, Job};
    use flexdir_core::item::{Culture, TimeZone, UtcTicks};
    use flexdir_core::location::Location;
    use flexdir_core::msg::{Life, Msg};

    use super::{Machine, Now, Runtime};
    use crate::exec::Exec;
    use crate::ui::Main;

    /// Where a turn leaves the reducer.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum Stage {
        Project,
        Sync,
        Action,
    }

    thread_local! {
        static TRIP: Cell<Option<Stage>> = const { Cell::new(None) };
    }

    /// Panics once at the stage a test armed.
    pub(super) fn trip(at: Stage) {
        if TRIP.get() == Some(at) {
            TRIP.set(None);
            panic!("tripped at {at:?}");
        }
    }

    struct Utc;
    impl TimeZone for Utc {
        fn offset_minutes_at(&self, _utc: UtcTicks) -> i32 {
            0
        }
    }

    fn machine(state: &Location) -> Machine {
        Machine {
            culture: Culture {
                group_separator: ",".into(),
                decimal_separator: ".".into(),
                date_separator: "-".into(),
                time_separator: ":".into(),
                short_date: "yyyy-MM-dd".into(),
                short_time: "tt h:mm".into(),
                am: "\u{C624}\u{C804}".into(),
                pm: "\u{C624}\u{D6C4}".into(),
            },
            tz: Box::new(Utc),
            clock: Box::new(|| Now {
                utc: UtcTicks(639_028_224_000_000_000),
                mono_ms: 0,
            }),
            double_click_ms: 500,
            drag_threshold: (4.0, 4.0),
            profile_folder: None,
            state_folder: Some(state.clone()),
        }
    }

    /// What a panic that `provoke` causes leaves behind: whether it left the runtime, what
    /// `error.log` holds, and how many saves the message after it asked for.
    fn after(tag: &str, provoke: impl FnOnce(&Runtime)) -> (bool, String, usize) {
        let dir: PathBuf =
            std::env::temp_dir().join(format!("flexdir-panic-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the state folder");
        let text = dir.display().to_string();
        let state = Location::parse(&text.encode_utf16().collect::<Vec<_>>()).expect("parses");

        i_slint_backend_testing::init_no_event_loop();
        let ui = Main::new().expect("the window builds");
        let exec = Arc::new(Exec::new(Some(state.clone()), || {}));
        let saves = Rc::new(RefCell::new(0usize));
        let (submit, counted) = (exec.clone(), saves.clone());
        let rt = crate::start(&ui, machine(&state), move |effect| {
            if let Effect::Io(IoRequest {
                job: Job::SaveGlobal(_),
                ..
            }) = &effect
            {
                *counted.borrow_mut() += 1;
            }
            submit.submit(effect);
        });

        let escaped = catch_unwind(AssertUnwindSafe(|| provoke(&rt))).is_err();
        let before = *saves.borrow();
        rt.dispatch(Msg::Life(Life::SessionEnding));
        let later_saves = *saves.borrow() - before;

        assert!(exec.shutdown(Duration::from_secs(10)));
        let log = std::fs::read_to_string(dir.join("error.log")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        (escaped, log, later_saves)
    }

    #[test]
    fn a_panic_while_projecting_synchronizing_or_acting_is_logged_and_survived() {
        let stages = [Stage::Project, Stage::Sync, Stage::Action];
        let seen = stages.map(|stage| {
            // Each on a thread of its own: the screen belongs to the thread that made it.
            let turn = move |rt: &Runtime| {
                TRIP.set(Some(stage));
                // Closing asks for a save and for the window to hide, which is a UI action.
                rt.dispatch(Msg::Life(Life::CloseRequested));
                assert_eq!(TRIP.get(), None, "the turn reached {stage:?}");
            };
            let seen = std::thread::spawn(move || after(&format!("{stage:?}"), turn)).join();
            let (escaped, log, later_saves) = seen.expect("the runtime was driven");
            let entry = format!("\trecovered\ttripped at {stage:?}\r\n   at ");
            let entries = log.matches("\r\n\r\n").count();
            (stage, escaped, log.contains(&entry), entries, later_saves)
        });
        // Stayed inside the runtime, one `recovered` entry, and the next message handled.
        assert_eq!(seen, stages.map(|stage| (stage, false, true, 1, 1)));
    }
    #[test]
    fn a_panic_in_guarded_code_outside_a_turn_is_logged_and_survived() {
        let outside = |rt: &Runtime| {
            let answer: Option<u8> = rt.guard(|| panic!("in a window procedure"));
            assert_eq!(answer, None);
            assert_eq!(rt.guard(|| 7), Some(7));
        };
        let (escaped, log, later_saves) = after("guard", outside);
        assert!(!escaped);
        assert!(
            log.contains("\trecovered\tin a window procedure\r\n   at "),
            "{log:?}"
        );
        assert_eq!(log.matches("\r\n\r\n").count(), 1, "{log:?}");
        assert_eq!(later_saves, 1);
    }
}
