//! flexdir-core. The whole application state and every rule, with no UI and no OS.
//!
//! Data flow, end to end:
//!   Slint callback / executor reply  ->  `Msg`
//!   `update::step(&mut App, Msg, &Env) -> Vec<Effect>`   (the only writer of `App`)
//!   `Effect::Io`  -> executor (other crate) -> later `Msg::Io(reply)`
//!   `Effect::Ui`  -> bridge on the UI thread (menus, drag-out, focus, window)
//!   `view::project(&App) -> AppView`  -> Slint properties / small VecModels
#![forbid(unsafe_code)]

pub mod backoff;
pub mod command;
pub mod effect;
pub mod error;
pub mod git;
pub mod history;
pub mod item;
pub mod layout;
pub mod location;
pub mod msg;
pub mod persist;
pub mod policy;
pub mod search;
pub mod selection;
pub mod settings;
pub mod sort;
pub mod state;
pub mod tabstrip;
#[cfg(feature = "testing")]
pub mod testing;
pub mod text;
pub mod update;
pub mod view;
pub mod viewmode;
