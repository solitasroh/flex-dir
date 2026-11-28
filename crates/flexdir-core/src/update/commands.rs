//! Command dispatch: one exhaustive match from `Command` to the area that owns it, so a new
//! variant without a handler does not compile.
use crate::command::Command;
use crate::msg::Target;
use crate::state::{App, OpenReason, Tab};
use crate::update::{files, input, io, listing, nav, settings, tabs, tools, tree, workspace};
use crate::update::{Env, Out};

pub fn run(app: &mut App, cmd: Command, target: Target, env: &Env, out: &mut Out) {
    match cmd {
        Command::GoBack => on_tab(app, target, |tab| nav::go_back(tab, out)),
        Command::GoForward => on_tab(app, target, |tab| nav::go_forward(tab, out)),
        Command::GoUp => on_tab(app, target, |tab| nav::go_up(tab, out)),
        Command::Refresh => on_tab(app, target, |tab| {
            nav::refresh(tab, OpenReason::Refresh, out)
        }),
        Command::SortBy(key) => on_tab(app, target, |tab| listing::sort_by(tab, key, out)),
        Command::ViewAs(mode) => on_tab(app, target, |tab| listing::view_as(tab, mode, env, out)),
        Command::GroupBy(key) => on_tab(app, target, |tab| listing::group_by(tab, key, env, out)),
        Command::EditAddress
        | Command::MoveFocus(..)
        | Command::ToggleFocused
        | Command::OpenFocused
        | Command::SelectAll
        | Command::Swallow => input::command(app, cmd, target, env, out),
        Command::Copy
        | Command::Cut
        | Command::Paste
        | Command::Delete
        | Command::BeginRename
        | Command::CancelRename
        | Command::NewFolder => files::command(app, cmd, target, env, out),
        Command::OpenInEditor | Command::OpenInTerminal => {
            tools::command(app, cmd, target, env, out)
        }
        Command::NewTab
        | Command::CloseTab
        | Command::NextTab
        | Command::PrevTab
        | Command::ReopenTab
        | Command::DuplicateTab
        | Command::TogglePin
        | Command::RenameTab
        | Command::SendTab => tabs::command(app, cmd, target, env, out),
        Command::NextPane
        | Command::CopyToOther
        | Command::MoveToOther
        | Command::OpenOther
        | Command::SetSplit(_)
        | Command::SplitOnce
        | Command::ClosePane => workspace::command(app, cmd, target, env, out),
        Command::ToggleTree
        | Command::PinCurrentFolder
        | Command::CollapseTree
        | Command::FavPin
        | Command::FavRename
        | Command::FavUp
        | Command::FavDown
        | Command::FavUnpin => tree::command(app, cmd, target, env, out),
        Command::OpenSettings => settings::command(app, cmd, target, env, out),
    }
}

/// The tab a navigation or view command acts on; a target that names none does nothing.
fn on_tab(app: &mut App, target: Target, f: impl FnOnce(&mut Tab)) {
    let id = match target {
        Target::Active => Some(app.ws.active_pane().active),
        Target::Pane(pane) => app.ws.panes.iter().find(|p| p.id == pane).map(|p| p.active),
        Target::Tab(tab) => Some(tab),
        Target::Node(_) => None,
    };
    if let Some((tab, _)) = id.and_then(|id| io::tab_mut(app, id)) {
        f(tab);
    }
}
