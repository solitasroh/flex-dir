//! Tabs: new/close/reopen/duplicate/pin/rename/send, switching. Spec 03 §23, 04 §6.
use crate::command::Command;
use crate::msg::Target;
use crate::state::App;
use crate::update::{Env, Out};

pub fn command(_app: &mut App, _cmd: Command, _target: Target, _env: &Env, _out: &mut Out) {
    todo!("spec 04 §6")
}
