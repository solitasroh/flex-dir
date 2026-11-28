//! Thumbnail and icon request scheduling over the visible window. Spec 03 §17.
use crate::effect::{CancelKey, Reply};
use crate::state::Tab;
use crate::update::{Env, Out};

pub fn on_reply(_tab: &mut Tab, _key: CancelKey, _body: Reply, _env: &Env, _out: &mut Out) {
    todo!("spec 03 §17")
}
