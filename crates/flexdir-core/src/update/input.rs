//! Selection, focus, keys in the list, type-ahead, pointer state machine, marquee, drag-out.
//! Spec 03 §8-§11, 05 마우스 동작. Address box text and the viewport report are routed here
//! to the areas that own them.
use crate::command::Command;
use crate::msg::{Input, Target};
use crate::state::{App, TabId};
use crate::update::{io, listing, nav, Env, Out};

pub fn handle(app: &mut App, input: Input, _env: &Env, out: &mut Out) {
    match input {
        Input::Viewport { tab, viewport } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                listing::set_viewport(tab, viewport);
            }
        }
        Input::AddressEdit { tab, text } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                tab.nav.address_edit = text;
            }
        }
        Input::AddressSubmit { tab, text } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                nav::submit_address(tab, &text, out);
            }
        }
        _ => todo!("spec 03 §8-§16, 04, 05: input owned by the units after this one"),
    }
}

pub fn command(_app: &mut App, _cmd: Command, _target: Target, _env: &Env, _out: &mut Out) {
    todo!("spec 03 §9: focus moves, toggle, open, select all, address focus")
}

pub fn on_rename_click_timer(_app: &mut App, _tab: TabId, _env: &Env, _out: &mut Out) {
    todo!("spec 03 §12.1: re-click rename")
}
