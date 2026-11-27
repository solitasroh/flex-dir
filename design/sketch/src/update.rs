//! The only writer of `App`. `step` routes; area modules own the rules.
//!
//! Anti-god-object rule: an area function receives the narrowest borrow it needs
//! (`&mut Tab`, `&mut Nav` + `&Content`, `&mut Workspace` …) plus an `Out` to push effects.
//! It never receives `&mut App` unless it coordinates several areas (workspace commands).
use crate::command::Command;
use crate::effect::{Effect, IoReply};
use crate::item::{Culture, TimeZone, UtcTicks};
use crate::location::Location;
use crate::msg::{Input, Life, Msg, Target, TimerId};
use crate::state::{App, Content, Nav, OpenReason, Tab, TabId};

/// Everything the core may know about "now" and the machine, passed in, never read.
pub struct Env<'a> {
    pub now: UtcTicks,
    /// Monotonic milliseconds (type-ahead 1s, overflow 3s window, crash 1min, clicks).
    pub mono_ms: u64,
    pub tz: &'a dyn TimeZone,
    pub culture: &'a Culture,
    pub double_click_ms: u32,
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
    out.0
}

/// Command dispatch: re-checks enablement (spec 03 §25 "실행 순간 다시 본다"), marks busy
/// for non-reentrant commands, then calls the area handler.
pub mod commands {
    use super::*;
    pub fn run(app: &mut App, cmd: Command, target: Target, env: &Env, out: &mut Out) {
        todo!("match cmd => nav::*, files::*, tabs::*, workspace::*, tree::*, settings::*")
    }
}

/// Open, enumerate, watch, reconcile, overflow backoff. Spec 01 §10-§12, 03 §2, §4, §5, §18.
pub mod nav {
    use super::*;

    /// Steps 1-2 of spec 03 §2.3: bump gen, `Cancel` the previous enumerate/watch/view-state
    /// immediately (not when the next Enumerate is issued), start Watch, LoadFolderView.
    /// Also the single place that decides what an open resets (spec 03 §2.3-4, 불확실 1/2/9).
    pub fn begin_open(tab: &mut Tab, target: Location, reason: OpenReason, env: &Env, out: &mut Out) {
        todo!()
    }

    /// View state arrived: apply mode/sort/group/collapsed, status "항목 0개 읽는 중…",
    /// reset selection only when moving, keep the old list on screen, start Enumerate.
    pub fn on_view_state(tab: &mut Tab, gen: u32, view: Option<crate::persist::FolderViewState>, env: &Env, out: &mut Out) {
        todo!()
    }

    /// Moving: first batch replaces, later append. Same folder: buffer for merge.
    pub fn on_batch(tab: &mut Tab, gen: u32, batch: Vec<std::sync::Arc<crate::item::Entry>>, out: &mut Out) {
        todo!()
    }

    /// Success: full re-sort job if ≥2 batches (moving) or merge job (same folder);
    /// prune selection; Idle/Empty; free space + known folders. Failure: spec 03 §2.6.
    pub fn on_end(tab: &mut Tab, gen: u32, result: Result<(), crate::effect::Failure>, env: &Env, out: &mut Out) {
        todo!()
    }

    /// Watch group arrived: hold while enumerating, drop after failed open, else
    /// `ChangeBatch` -> overflow backoff or Stat.
    pub fn on_changes(tab: &mut Tab, gen: u32, changes: Vec<crate::item::FolderChange>, env: &Env, out: &mut Out) {
        todo!()
    }

    /// Reconcile result: apply if `rev` still matches, else recompute from fresh snapshot.
    /// The one place for 불확실 8 (selection changed by the user during the job).
    pub fn apply_reconciled(tab: &mut Tab, rev: u64, result: crate::item::Reconciled, out: &mut Out) {
        todo!()
    }

    pub fn status_line(content: &Content, nav: &Nav, env: &Env) -> String {
        todo!("spec 03 §18.1")
    }
}

/// Selection, focus, keys in the list, type-ahead, pointer state machine, marquee, drag-out.
/// Spec 03 §8-§11, 05 마우스 동작.
pub mod input {
    use super::*;
    pub fn handle(app: &mut App, input: Input, env: &Env, out: &mut Out) {
        todo!()
    }
}

/// Copy/cut/paste/delete/rename/new folder/drop/activate/context menu. Spec 03 §12-§16.
/// Every failure becomes a status message; nothing escapes (spec 03 §14 함정).
pub mod files {}

/// Tabs and panes: new/close/reopen/duplicate/pin/send/move, split, MRU, other-pane
/// commands, restore and persist shapes. Spec 04 §1-§6.
pub mod tabs {}
pub mod workspace {}

/// Folder tree and favorites. Spec 04 §8.
pub mod tree {}

/// Settings panel, theme, terminal test, update notice, crash notice. Spec 04 §9-§12.
pub mod settings {}

/// Activation, window shown/hidden, persist-if-changed, quit order. Spec 04 §3-§5, 06.
pub mod lifecycle {
    use super::*;
    pub fn handle(app: &mut App, life: Life, env: &Env, out: &mut Out) {
        todo!()
    }
}

/// Routes a reply by `key.owner`/`key.slot`; drops it when the owner is gone or `gen` moved.
pub mod io {
    use super::*;
    pub fn route(app: &mut App, reply: IoReply, env: &Env, out: &mut Out) {
        todo!()
    }
    pub fn tab_mut(app: &mut App, id: TabId) -> Option<&mut Tab> {
        todo!()
    }
}

pub mod timers {
    use super::*;
    pub fn fire(app: &mut App, id: TimerId, env: &Env, out: &mut Out) {
        todo!()
    }
}
