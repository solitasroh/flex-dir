//! The message pump. Owns `App`; `dispatch` is the only way in, `view::project` the only way
//! out. Everything here runs on the UI thread.
//!
//! Re-entry: a UI action may block in a modal loop (menu, drag-out) and a message may arrive
//! inside it. So `App` is never borrowed while effects or UI actions run, and a `dispatch`
//! that finds one in progress only queues. `dispatch_now` is the one way past that queue.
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
    bridge: Rc<Bridge>,
    submit: Box<dyn Fn(Effect)>,
    host: RefCell<Option<Host>>,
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
            machine,
            bridge,
            submit: Box::new(submit),
            host: RefCell::new(None),
            next_wake: slint::Timer::default(),
            me: me.clone(),
        })
    }

    pub fn bridge(&self) -> &Rc<Bridge> {
        &self.bridge
    }

    /// The OS window's side of the UI actions: showing, hiding and placing the window, the
    /// tray menu, the fatal exit. The screen itself knows none of them.
    pub fn set_host(&self, host: impl Fn(UiAction, &AppView) -> Option<UiAction> + 'static) {
        *self.host.borrow_mut() = Some(Rc::new(host));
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
        for effect in self.step(msg, now) {
            match effect {
                Effect::Ui(action) => self.late.borrow_mut().push(action),
                other => (self.submit)(other),
            }
        }
        self.stale.set(true);
        self.drain();
    }

    fn drain(&self) {
        if self.draining.replace(true) {
            return;
        }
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
                    match effect {
                        Effect::Ui(action) => actions.push(action),
                        other => (self.submit)(other),
                    }
                }
            }
            let projected = {
                #[cfg(all(test, windows))]
                tests::trip(tests::Stage::Project);
                let app = self.app.borrow();
                let projected = view::project(&app);
                let pixels = |key| view::pixels(&app, key);
                self.bridge.load_images(&projected, &actions, pixels);
                projected
            };
            #[cfg(all(test, windows))]
            tests::trip(tests::Stage::Sync);
            self.bridge.sync(&projected);
            let host = self.host.borrow().clone();
            for action in actions {
                #[cfg(all(test, windows))]
                tests::trip(tests::Stage::Action);
                let left = match &host {
                    Some(host) => host(action, &projected),
                    None => Some(action),
                };
                if let Some(action) = left {
                    self.bridge.run(action);
                }
            }
            if self.inbox.borrow().is_empty() && !self.stale.get() {
                break;
            }
            if over_budget {
                self.wake_later();
                break;
            }
        }
        self.draining.set(false);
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
            drag_threshold: m.drag_threshold,
            profile_folder: m.profile_folder.clone(),
            state_folder: m.state_folder.clone(),
            version: env!("CARGO_PKG_VERSION"),
        };
        match located(|| update::step(&mut self.app.borrow_mut(), msg, &env)) {
            Ok(effects) => effects,
            // A crash rule that itself panics must not feed itself.
            Err(what) if reporting_panic => {
                eprintln!("flex-dir: panic while handling a panic: {what}");
                Vec::new()
            }
            Err(what) => {
                self.inbox
                    .borrow_mut()
                    .push_back(Msg::Life(Life::Panicked { what }));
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

    use super::{Machine, Now};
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

    /// What a panic at `stage` leaves behind: whether it left the runtime, what `error.log`
    /// holds, and how many saves the message after it asked for.
    fn after_a_panic_at(stage: Stage) -> (bool, String, usize) {
        let dir: PathBuf =
            std::env::temp_dir().join(format!("flexdir-panic-{}-{stage:?}", std::process::id()));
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

        TRIP.set(Some(stage));
        // Closing asks for a save and for the window to hide, which is a UI action.
        let closing = || rt.dispatch(Msg::Life(Life::CloseRequested));
        let escaped = catch_unwind(AssertUnwindSafe(closing)).is_err();
        assert_eq!(TRIP.get(), None, "the turn reached {stage:?}");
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
            let seen = std::thread::spawn(move || after_a_panic_at(stage)).join();
            let (escaped, log, later_saves) = seen.expect("the runtime was driven");
            let entry = format!("\trecovered\ttripped at {stage:?}\r\n   at ");
            let entries = log.matches("\r\n\r\n").count();
            (stage, escaped, log.contains(&entry), entries, later_saves)
        });
        // Stayed inside the runtime, one `recovered` entry, and the next message handled.
        assert_eq!(seen, stages.map(|stage| (stage, false, true, 1, 1)));
    }
}
