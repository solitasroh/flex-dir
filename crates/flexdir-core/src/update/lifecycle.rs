//! Activation, window shown/hidden, persist-if-changed, quit order, crash limit.
//! Spec 04 §3-§5, §12, 06.
use crate::effect::{CancelKey, Reply};
use crate::msg::Life;
use crate::state::App;
use crate::update::{Env, Out};

pub fn handle(_app: &mut App, _life: Life, _env: &Env, _out: &mut Out) {
    todo!("spec 04 §3-§5, 06 §4-§11")
}

/// Replies owned by the workspace: stores, drives, theme, update.
pub fn on_reply(_app: &mut App, _key: CancelKey, _body: Reply, _env: &Env, _out: &mut Out) {
    todo!("spec 04 §3-§4, §9-§11")
}
