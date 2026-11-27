//! flexdir-core (sketch). The whole application state and every rule, with no UI and no OS.
//!
//! Data flow, end to end:
//!   Slint callback / executor reply  ->  `Msg`
//!   `update::step(&mut App, Msg, &Env) -> Vec<Effect>`   (the only writer of `App`)
//!   `Effect::Io`  -> executor (other crate) -> later `Msg::Io(reply)`
//!   `Effect::Ui`  -> bridge on the UI thread (menus, drag-out, focus, window)
//!   `view::project(&App) -> AppView`  -> Slint properties / small VecModels
#![allow(dead_code, unused_variables)]

pub mod text;
pub mod location;
pub mod item;
pub mod sort;
pub mod viewmode;
pub mod settings;
pub mod command;
pub mod state;
pub mod msg;
pub mod effect;
pub mod update;
pub mod view;
pub mod persist;
