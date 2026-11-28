//! Copy/cut/paste/delete/rename/new folder/drop/activate/context menu. Spec 03 §12-§16.
//! Every failure becomes a status message; nothing escapes (spec 03 §14 함정).
use crate::command::Command;
use crate::effect::{CancelKey, Reply};
use crate::msg::Target;
use crate::state::{App, Tab};
use crate::update::{Env, Out};

pub fn command(_app: &mut App, _cmd: Command, _target: Target, _env: &Env, _out: &mut Out) {
    todo!("spec 03 §12-§14")
}

pub fn on_reply(_tab: &mut Tab, _key: CancelKey, _body: Reply, _env: &Env, _out: &mut Out) {
    todo!("spec 03 §12-§16")
}
