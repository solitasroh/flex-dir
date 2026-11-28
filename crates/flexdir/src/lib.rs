//! flexdir. The window: Slint screen, the message pump that owns `App`, and the executor that
//! runs the core's `Effect::Io` on real threads.
//!
//!   Slint callback -> `bridge::input` -> `Runtime::dispatch(Msg)` -> `core::update::step`
//!   `Effect::Io`   -> `exec` (Windows) -> mailbox -> `Runtime::dispatch_all`
//!   `core::view::project` -> `bridge::sync` -> Slint properties and small models
//!
//! `ui`, `bridge` and `runtime` build without `windows`, so the windowless tests drive the
//! real screen and reducer with the test in the executor's seat.
use std::rc::Rc;

use flexdir_core::effect::Effect;
use flexdir_core::settings::Settings;
use flexdir_core::state::App;

pub mod bridge;
#[cfg(windows)]
pub mod exec;
#[cfg(windows)]
pub mod menu;
mod panics;
pub mod runtime;
pub mod ui;
pub mod window;

use bridge::Bridge;
use runtime::{Machine, Runtime};

/// Puts a runtime behind `ui`: one pane, one tab that has opened nothing. `submit` receives
/// everything the core asks of the outside world except the UI actions.
pub fn start(ui: &ui::Main, machine: Machine, submit: impl Fn(Effect) + 'static) -> Rc<Runtime> {
    let bridge = Rc::new(Bridge::new(ui));
    bridge.set_drag_threshold(machine.drag_threshold);
    let rt = Runtime::new(
        App::new(Settings::default()),
        machine,
        bridge.clone(),
        submit,
    );
    let weak = Rc::downgrade(&rt);
    bridge::input::connect(&bridge, move |msg| {
        if let Some(rt) = weak.upgrade() {
            rt.dispatch(msg);
        }
    });
    rt.dispatch_all(None);
    rt
}
