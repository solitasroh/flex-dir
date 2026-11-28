//! Folder tree and favorites. Spec 04 §8.
use crate::command::Command;
use crate::effect::{CancelKey, Reply};
use crate::msg::Target;
use crate::state::App;
use crate::update::{Env, Out};

pub fn command(_app: &mut App, _cmd: Command, _target: Target, _env: &Env, _out: &mut Out) {
    todo!("spec 04 §8")
}

/// Paths dropped on the tree or pinned from a shell menu's own row, as display paths; which
/// of them are folders is asked off the UI thread (spec 04 §8, 05 즐겨찾기로 끌어 놓기).
pub fn add_favorites(_app: &mut App, _paths: Vec<Vec<u16>>, _env: &Env, _out: &mut Out) {
    todo!("spec 04 §8")
}

/// Replies owned by a tree node: its children.
pub fn on_reply(_app: &mut App, _key: CancelKey, _body: Reply, _env: &Env, _out: &mut Out) {
    todo!("spec 04 §8")
}
