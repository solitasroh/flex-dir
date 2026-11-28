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
                let app = self.app.borrow();
                let projected = view::project(&app);
                let pixels = |key| view::pixels(&app, key);
                self.bridge.load_images(&projected, &actions, pixels);
                projected
            };
            self.bridge.sync(&projected);
            let host = self.host.borrow().clone();
            for action in actions {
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
