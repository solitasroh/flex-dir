//! Command dispatch: one exhaustive match from `Command` to the area that owns it, so a new
//! variant without a handler does not compile.
use crate::command::{self, Command};
use crate::effect::{Owner, Slot};
use crate::msg::Target;
use crate::state::{App, FollowUp, OpenReason, Opener, Tab};
use crate::update::{
    files, input, io, lifecycle, listing, nav, search, settings, tabs, tools, tree, workspace,
};
use crate::update::{Env, Out};

/// The grey-out rule is asked again here, not only when the button was drawn: a watch update
/// can land between the two (spec 03 §25). A disabled command does nothing.
pub fn run(app: &mut App, cmd: Command, target: Target, env: &Env, out: &mut Out) {
    if !command::enabled(app, cmd, target) {
        return;
    }
    let opening = app.tab(target).map(|tab| (tab.id, tab.nav.gen));
    match cmd {
        Command::GoBack => on_tab(app, target, |tab| nav::go_back(tab, env, out)),
        Command::GoForward => on_tab(app, target, |tab| nav::go_forward(tab, env, out)),
        Command::GoUp => on_tab(app, target, |tab| nav::go_up(tab, out)),
        Command::Refresh if app.tab(target).is_some_and(|t| t.results.is_some()) => {
            search::again(app, target, env, out)
        }
        Command::Refresh => on_tab(app, target, |tab| {
            nav::refresh(tab, OpenReason::Refresh, out)
        }),
        Command::EditAddress => on_tab(app, target, |tab| input::edit_address(tab, out)),
        Command::EndAddressEdit => on_tab(app, target, input::end_address_edit),
        Command::FocusSearch => on_tab(app, target, |tab| search::focus_box(tab, out)),
        Command::StopSearch => on_tab(app, target, |tab| search::stop(tab, env, out)),
        Command::LeaveSearch => on_tab(app, target, |tab| search::escape(tab, env, out)),
        Command::SortByLocation => on_tab(app, target, |tab| listing::sort_by_location(tab, out)),
        Command::OpenCrumb(index) => on_tab(app, target, |tab| nav::open_crumb(tab, index, out)),
        Command::OpenKnownFolder(row) => {
            on_tab(app, target, |tab| nav::open_known_folder(tab, row, out))
        }
        Command::SortBy(key) => {
            on_tab(app, target, |tab| listing::sort_by(tab, key, out));
            save_view(app, cmd, target, out);
        }
        Command::ViewAs(mode) => {
            on_tab(app, target, |tab| listing::view_as(tab, mode, env));
            save_view(app, cmd, target, out);
        }
        Command::GroupBy(key) => {
            on_tab(app, target, |tab| listing::group_by(tab, key, env, out));
            save_view(app, cmd, target, out);
        }
        Command::MoveFocus(mv, extend) => {
            on_tab(app, target, |tab| input::move_focus(tab, mv, extend, env))
        }
        Command::ToggleFocused => on_tab(app, target, |tab| input::toggle_focused(tab, env)),
        Command::OpenFocused => input::open_focused(app, target, out),
        Command::SelectAll => on_tab(app, target, |tab| input::select_all(tab, env)),
        Command::Copy => files::to_clipboard(app, target, false, out),
        Command::Cut => files::to_clipboard(app, target, true, out),
        Command::Paste => files::paste(app, target, out),
        Command::Delete => files::delete(app, target, false, out),
        Command::DeleteForGood => files::delete(app, target, true, out),
        Command::BeginRename => on_tab(app, target, |tab| files::begin_rename(tab, out)),
        Command::CancelRename => on_tab(app, target, |tab| files::cancel_rename(tab, out)),
        Command::NewFolder => files::new_folder(app, target, out),
        Command::CopyToOther => files::to_other_pane(app, cmd, out),
        Command::MoveToOther => files::to_other_pane(app, cmd, out),
        Command::Swallow => {}
        Command::OpenInEditor | Command::OpenInTerminal => tools::command(app, cmd, target, out),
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
        | Command::SendTab => tabs::command(app, cmd, target, out),
        Command::NextPane
        | Command::OpenOther
        | Command::SetSplit(_)
        | Command::SplitOnce
        | Command::ClosePane => workspace::command(app, cmd, target, out),
        Command::ToggleTree
        | Command::ShowPanel(_)
        | Command::PinCurrentFolder
        | Command::CollapseTree
        | Command::FavPin
        | Command::FavRename
        | Command::FavCancelRename
        | Command::FavUp
        | Command::FavDown
        | Command::FavUnpin => tree::command(app, cmd, target, out),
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
        | Command::Quit => lifecycle::command(app, cmd, env, out),
    }
    // An open the command started in its tab is its run: until that open ends, or a later
    // one replaces it, the command is not taken again (spec 03 §2.8).
    if let Some((id, before)) = opening {
        if let Some((tab, _)) = io::tab_mut(app, id) {
            if tab.nav.gen != before {
                tab.nav.opened_by = Some(Opener::Command(cmd));
            }
        }
    }
}

/// The tab a navigation or view command acts on; a target that names none does nothing.
fn on_tab(app: &mut App, target: Target, f: impl FnOnce(&mut Tab)) {
    if let Some(tab) = app.tab_mut(target) {
        f(tab);
    }
}

/// Sort, group and view changes save the folder's view (spec 03 §2.9); that save is the job
/// the command waits on. A failed save only means the defaults next time, so it is silent.
fn save_view(app: &mut App, cmd: Command, target: Target, out: &mut Out) {
    let Some(tab) = app.tab(target) else {
        return;
    };
    let Some(job) = listing::view_save(tab) else {
        return;
    };
    let id = tab.id;
    let busy = Some((command::scope(app, cmd, target), cmd));
    io::ask(
        app,
        Owner::Tab(id),
        Slot::Store,
        busy,
        FollowUp::Silent,
        job,
        out,
    );
}
