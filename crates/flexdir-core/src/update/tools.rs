//! External tool buttons (VS Code, terminal): detection and launch. Spec 03 §22.
use crate::command::Command;
use crate::effect::Reply;
use crate::msg::Target;
use crate::state::{App, Tab};
use crate::update::{Env, Out};

pub fn command(_app: &mut App, _cmd: Command, _target: Target, _env: &Env, _out: &mut Out) {
    todo!("spec 03 §22.3")
}

pub fn on_reply(_tab: &mut Tab, _body: Reply, _env: &Env, _out: &mut Out) {
    todo!("spec 03 §22.1")
}
