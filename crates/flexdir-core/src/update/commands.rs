//! Command dispatch: one exhaustive match from `Command` to the area that owns it, so a new
//! variant without a handler does not compile.
use crate::command::{self, Command};
use crate::msg::Target;
use crate::state::{App, OpenReason, Tab};
use crate::update::{
    files, input, lifecycle, listing, nav, settings, tabs, tools, tree, workspace,
};
use crate::update::{Env, Out};

/// The grey-out rule is asked again here, not only when the button was drawn: a watch update
/// can land between the two (spec 03 §25). A disabled command does nothing.
pub fn run(app: &mut App, cmd: Command, target: Target, env: &Env, out: &mut Out) {
    if !command::enabled(app, cmd, target) {
        return;
    }
    match cmd {
        Command::GoBack => on_tab(app, target, |tab| nav::go_back(tab, out)),
        Command::GoForward => on_tab(app, target, |tab| nav::go_forward(tab, out)),
        Command::GoUp => on_tab(app, target, |tab| nav::go_up(tab, out)),
        Command::Refresh => on_tab(app, target, |tab| {
            nav::refresh(tab, OpenReason::Refresh, out)
        }),
        Command::EditAddress => on_tab(app, target, |tab| input::edit_address(tab, out)),
        Command::EndAddressEdit => on_tab(app, target, input::end_address_edit),
        Command::OpenKnownFolder(row) => {
            on_tab(app, target, |tab| nav::open_known_folder(tab, row, out))
        }
        Command::SortBy(key) => on_tab(app, target, |tab| listing::sort_by(tab, key, out)),
        Command::ViewAs(mode) => on_tab(app, target, |tab| listing::view_as(tab, mode, env, out)),
        Command::GroupBy(key) => on_tab(app, target, |tab| listing::group_by(tab, key, env, out)),
        Command::MoveFocus(mv, extend) => {
            on_tab(app, target, |tab| input::move_focus(tab, mv, extend, env))
        }
        Command::ToggleFocused => on_tab(app, target, |tab| input::toggle_focused(tab, env)),
        Command::OpenFocused => input::open_focused(app, target, out),
        Command::SelectAll => on_tab(app, target, |tab| input::select_all(tab, env)),
        Command::Copy => files::to_clipboard(app, target, false, out),
        Command::Cut => files::to_clipboard(app, target, true, out),
        Command::Paste => files::paste(app, target, out),
        Command::Delete => files::delete(app, target, out),
        Command::BeginRename => on_tab(app, target, |tab| files::begin_rename(tab, out)),
        Command::CancelRename => on_tab(app, target, |tab| files::cancel_rename(tab, out)),
        Command::NewFolder => files::new_folder(app, target, out),
        Command::CopyToOther => files::to_other_pane(app, cmd, out),
        Command::MoveToOther => files::to_other_pane(app, cmd, out),
        Command::Swallow => {}
        Command::OpenInEditor | Command::OpenInTerminal => {
            tools::command(app, cmd, target, env, out)
        }
        Command::ActivateTab
        | Command::NewTab
        | Command::CloseTab
        | Command::CloseOtherTabs
        | Command::CloseTabsToRight
        | Command::NextTab
        | Command::PrevTab
        | Command::ReopenTab
        | Command::DuplicateTab
        | Command::TogglePin
        | Command::RenameTab
        | Command::CancelTitleEdit
        | Command::SendTab => tabs::command(app, cmd, target, env, out),
        Command::NextPane
        | Command::OpenOther
        | Command::SetSplit(_)
        | Command::SplitOnce
        | Command::ClosePane => workspace::command(app, cmd, target, env, out),
        Command::ToggleTree
        | Command::PinCurrentFolder
        | Command::CollapseTree
        | Command::FavPin
        | Command::FavRename
        | Command::FavCancelRename
        | Command::FavUp
        | Command::FavDown
        | Command::FavUnpin => tree::command(app, cmd, target, env, out),
        Command::OpenSettings
        | Command::CloseSettings
        | Command::CheckUpdate
        | Command::OpenStateFolder
        | Command::UseCurrentFolderAsStart
        | Command::TestTerminal
        | Command::InstallUpdate
        | Command::DismissUpdate => settings::command(app, cmd, target, env, out),
        Command::Minimize
        | Command::ToggleMaximize
        | Command::CloseWindow
        | Command::DismissCrash
        | Command::OpenWindow
        | Command::Quit => lifecycle::command(app, cmd, target, env, out),
    }
}

/// The tab a navigation or view command acts on; a target that names none does nothing.
fn on_tab(app: &mut App, target: Target, f: impl FnOnce(&mut Tab)) {
    if let Some(tab) = app.tab_mut(target) {
        f(tab);
    }
}
