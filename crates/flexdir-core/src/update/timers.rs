//! Timers the core asked for come back here. Stale ones are dropped like stale replies.
use crate::msg::TimerId;
use crate::state::App;
use crate::update::{input, io, watch, Env, Out};

pub fn fire(app: &mut App, id: TimerId, env: &Env, out: &mut Out) {
    match id {
        TimerId::Backoff(tab, gen) => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                watch::on_backoff_elapsed(tab, gen, out);
            }
        }
        TimerId::RenameClick(tab, seq) => input::on_rename_click_timer(app, tab, seq, env, out),
    }
}
