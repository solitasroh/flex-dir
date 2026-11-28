//! Activation, window shown/hidden, persist-if-changed, quit order, crash limit.
//! Spec 04 §3-§5, §12, 06.
use crate::command::Command;
use crate::effect::{CancelKey, Reply};
use crate::msg::{Life, Target};
use crate::state::App;
use crate::update::{Env, Out};

/// Caption buttons, the crash bar's dismiss, the tray menu rows.
pub fn command(_app: &mut App, _cmd: Command, _target: Target, _env: &Env, _out: &mut Out) {
    todo!("spec 05 창 동작, 04 §12, 06 §8")
}

pub fn handle(_app: &mut App, _life: Life, _env: &Env, _out: &mut Out) {
    todo!("spec 04 §3-§5, 06 §4-§11")
}

/// Replies owned by the workspace: stores, drives, theme, update.
pub fn on_reply(_app: &mut App, _key: CancelKey, _body: Reply, _env: &Env, _out: &mut Out) {
    todo!("spec 04 §3-§4, §9-§11")
}
