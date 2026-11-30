//! The only writer of `App`. `step` routes; area modules own the rules.
//!
//! Anti-god-object rule: an area function receives the narrowest borrow it needs
//! (`&mut Tab`, `&mut Workspace` …) plus an `Out` to push effects. It never receives
//! `&mut App` unless it coordinates several areas (workspace commands).
use crate::effect::{CancelKey, Effect, IoRequest, Job, Owner, Slot};
use crate::item::{Culture, TimeZone, UtcTicks};
use crate::location::Location;
use crate::msg::Msg;
use crate::state::{App, TabId};

pub mod commands;
pub mod files;
pub mod input;
pub mod io;
pub mod lifecycle;
pub mod listing;
pub mod nav;
pub mod search;
pub mod settings;
pub mod tabs;
pub mod timers;
pub mod tools;
pub mod tree;
pub mod visuals;
pub mod watch;
pub mod workspace;

/// Everything the core may know about "now" and the machine, passed in, never read.
pub struct Env<'a> {
    pub now: UtcTicks,
    /// Monotonic milliseconds (type-ahead 1s, overflow 3s window, crash 1min, clicks).
    pub mono_ms: u64,
    pub tz: &'a dyn TimeZone,
    pub culture: &'a Culture,
    pub double_click_ms: u32,
    /// How far a press moves before it is a drag, in the logical units pointer positions
    /// arrive in, not device pixels: `input::logical_drag_threshold` makes it from the
    /// system's distances.
    pub drag_threshold: (f32, f32),
    pub profile_folder: Option<Location>,
    pub state_folder: Option<Location>,
    pub version: &'a str,
}

/// Effects accumulated by one step.
#[derive(Default)]
pub struct Out(pub Vec<Effect>);

impl Out {
    pub fn push(&mut self, e: Effect) {
        self.0.push(e)
    }
    pub(crate) fn io(&mut self, tab: TabId, slot: Slot, gen: u32, job: Job) {
        self.push(Effect::Io(IoRequest {
            key: tab_key(tab, slot, gen),
            job,
        }))
    }
    pub(crate) fn cancel(&mut self, tab: TabId, slot: Slot, gen: u32) {
        self.push(Effect::Cancel(tab_key(tab, slot, gen)))
    }
}

pub(crate) fn tab_key(tab: TabId, slot: Slot, gen: u32) -> CancelKey {
    CancelKey {
        owner: Owner::Tab(tab),
        slot,
        gen,
    }
}

pub fn step(app: &mut App, msg: Msg, env: &Env) -> Vec<Effect> {
    let mut out = Out::default();
    match msg {
        Msg::Command { cmd, target } => commands::run(app, cmd, target, env, &mut out),
        Msg::Input(input) => input::handle(app, input, env, &mut out),
        Msg::Io(reply) => io::route(app, reply, env, &mut out),
        Msg::Life(life) => lifecycle::handle(app, life, env, &mut out),
        Msg::Timer(id) => timers::fire(app, id, env, &mut out),
    }
    tabs::arrange_strips(&mut app.ws);
    visuals::refresh(app, &mut out);
    out.0
}
