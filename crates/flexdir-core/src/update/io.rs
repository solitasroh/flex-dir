//! Routes a reply to its owner. This is the one place where stale results are dropped:
//! a reply whose tab is gone finds nothing, and one from an older generation goes no further
//! (spec 03 §2.8). Cancellation only saves work; correctness rests on this check.
use crate::command::Command;
use crate::effect::{CancelKey, Effect, IoReply, IoRequest, Job, Owner, Reply, Slot};
use crate::item::FolderChange;
use crate::location::Location;
use crate::state::{App, FollowUp, Pending, Scope, Tab, TabId};
use crate::update::{
    files, lifecycle, listing, nav, search, settings, tools, tree, visuals, watch, Env, Out,
};

/// A request whose reply owes something: a command it keeps disabled until then, a next
/// step. It gets a key of its own, so its reply finds what it owes.
pub(crate) fn ask(
    app: &mut App,
    owner: Owner,
    slot: Slot,
    busy: Option<(Scope, Command)>,
    then: FollowUp,
    job: Job,
    out: &mut Out,
) -> CancelKey {
    let key = CancelKey {
        owner,
        slot,
        gen: app.next_op,
    };
    app.next_op += 1;
    if let Some(running) = busy {
        app.busy.insert(running);
    }
    app.inflight.insert(key, Pending { busy, then });
    out.push(Effect::Io(IoRequest { key, job }));
    key
}

/// A job nobody waits for (a log line, a save whose failure only costs the next start).
pub(crate) fn tell(job: Job, out: &mut Out) {
    let key = CancelKey {
        owner: Owner::Workspace,
        slot: Slot::Store,
        gen: 0,
    };
    out.push(Effect::Io(IoRequest { key, job }));
}

pub fn route(app: &mut App, reply: IoReply, env: &Env, out: &mut Out) {
    let IoReply { key, body } = reply;
    // Not for its owner: whichever tab waits for this watch to end opens now.
    if matches!(body, Reply::Released) {
        return released(app, key, out);
    }
    // A watch that ended on its own is over just the same, and no `Released` follows it:
    // a tab that was told to wait for it would wait for good.
    if key.slot == Slot::Watch && matches!(body, Reply::End(_)) {
        released(app, key, out);
    }
    if let Some(pending) = app.inflight.remove(&key) {
        if let Some(running) = pending.busy {
            app.busy.remove(&running);
        }
        return answered(app, key, body, pending, env, out);
    }
    match key.owner {
        Owner::Tab(id) => {
            let mut renamed_in = None;
            if let Some((tab, show_hidden)) = tab_mut(app, id) {
                if !stale(tab, key) {
                    renamed_in = names_changed(tab, &body);
                    tab_reply(tab, show_hidden, key, body, env, out);
                }
            }
            if let Some(folder) = renamed_in {
                tree::folder_changed(app, &folder, out);
            }
        }
        Owner::Node(_) => tree::on_reply(app, key, body, out),
        Owner::Workspace => lifecycle::on_reply(app, key, body, env, out),
    }
}

/// The folder a watch says gained, lost or renamed a name: the tree reads it again. A change
/// of contents alone keeps the folders as they are.
fn names_changed(tab: &Tab, body: &Reply) -> Option<Location> {
    let Reply::Changes(changes) = body else {
        return None;
    };
    let named = changes
        .iter()
        .any(|c| !matches!(c, FolderChange::Changed(_)));
    tab.content.folder().cloned().filter(|_| named)
}

/// The reply of a request made with `ask`. The command it kept disabled is already released,
/// so a next step that asks again holds it again.
fn answered(
    app: &mut App,
    key: CancelKey,
    body: Reply,
    pending: Pending,
    env: &Env,
    out: &mut Out,
) {
    let busy = pending.busy;
    match pending.then {
        then @ (FollowUp::None
        | FollowUp::PasteInto(_)
        | FollowUp::Menu { .. }
        | FollowUp::Recheck(_)
        | FollowUp::Rechecked(_)) => files::on_reply(app, key, body, then, busy, env, out),
        FollowUp::Silent => {}
        FollowUp::Saved(state) => lifecycle::on_saved(app, state, body),
        FollowUp::Favorites(asked) => tree::on_folders(app, asked, body, busy, out),
        FollowUp::Icon(icon) => visuals::on_icon(app, icon, body, out),
        FollowUp::Launched { tab, tool } => tools::on_launched(app, tab, &tool, body),
        FollowUp::TerminalFound { label, args } => {
            settings::on_terminal_found(app, label, args, body, busy, env, out)
        }
        FollowUp::TerminalTried { label } => settings::on_terminal_tried(app, &label, body),
        FollowUp::UpdateChecked { manual } => {
            settings::on_update_checked(app, manual, body, busy, out)
        }
        FollowUp::UpdateDownloaded { version, manual } => {
            settings::on_update_downloaded(app, version, manual, body)
        }
    }
}

/// The tab and its pane's hidden-items policy.
pub fn tab_mut(app: &mut App, id: TabId) -> Option<(&mut Tab, bool)> {
    app.ws.panes.iter_mut().find_map(|pane| {
        let show_hidden = pane.show_hidden;
        let tab = pane.tabs.iter_mut().find(|t| t.id == id)?;
        Some((tab, show_hidden))
    })
}

fn stale(tab: &Tab, key: CancelKey) -> bool {
    let current = match key.slot {
        Slot::ViewState
        | Slot::Enumerate
        | Slot::Watch
        | Slot::Stat
        | Slot::Compute
        | Slot::FreeSpace
        | Slot::Git
        | Slot::GitWatch => tab.nav.gen.0,
        Slot::Visuals => tab.visuals.gen,
        Slot::Tools => tab.chrome.tools.detect_gen,
        Slot::Search => match &tab.results {
            Some(r) => r.gen,
            None => return true,
        },
        Slot::KnownFolders
        | Slot::FileOp
        | Slot::ShellMenu
        | Slot::TreeChildren
        | Slot::Store
        | Slot::Update => return false,
    };
    key.gen != current
}

fn tab_reply(
    tab: &mut Tab,
    show_hidden: bool,
    key: CancelKey,
    body: Reply,
    env: &Env,
    out: &mut Out,
) {
    match (key.slot, body) {
        (Slot::ViewState, Reply::FolderView(view)) => {
            nav::on_view_state(tab, show_hidden, view, env, out)
        }
        // A failed read is not an error of the folder: the default view.
        (Slot::ViewState, _) => nav::on_view_state(tab, show_hidden, None, env, out),
        (Slot::Enumerate, Reply::Batch(batch)) => nav::on_batch(tab, batch, env, out),
        (Slot::Enumerate, Reply::End(result)) => nav::on_end(tab, show_hidden, result, env, out),
        (Slot::Watch, Reply::Changes(changes)) => {
            watch::on_changes(tab, show_hidden, changes, env, out)
        }
        (Slot::Watch, Reply::End(_)) => watch::on_ended(&mut tab.watch),
        (Slot::Stat, Reply::Stat(found)) => watch::on_stat(tab, show_hidden, found, out),
        (Slot::Stat, Reply::End(Err(_))) => watch::on_stat_failed(tab, show_hidden, env, out),
        (
            Slot::Compute,
            Reply::Sorted {
                rev,
                entries,
                labels,
            },
        ) => listing::on_sorted(tab, show_hidden, rev, entries, labels, env, out),
        (
            Slot::Compute,
            Reply::Reconciled {
                rev,
                result,
                labels,
            },
        ) => listing::on_reconciled(tab, show_hidden, rev, result, labels, env, out),
        (Slot::FreeSpace, Reply::FreeSpace(space)) => {
            nav::on_free_space(&mut tab.nav, space, env.culture)
        }
        (Slot::Git, Reply::GitHead(head)) => nav::on_git_head(tab, head, env.culture, out),
        (Slot::Git, Reply::GitChanges(changes)) => {
            nav::on_git_changes(tab, changes, env.culture, out)
        }
        (Slot::GitWatch, Reply::GitTouched) => nav::reread_git(tab, out),
        (Slot::KnownFolders, body) => nav::on_known_folders(tab, key, body, out),
        (Slot::Search, Reply::Found { rows, counts }) => search::on_found(tab, rows, counts, env),
        (Slot::Search, Reply::End(result)) => search::on_end(tab, result, env),
        (Slot::Visuals, body) => visuals::on_reply(tab, body),
        (Slot::Tools, body) => tools::on_reply(tab, body),
        // A view-state save answers `End`; a failed save only means defaults next time.
        // Anything else is a reply its slot's contract does not have.
        _ => {}
    }
}

/// A watch really ended. The tab waiting for it opens, and a command that let it go (a tab
/// closed or sent away) is taken again.
fn released(app: &mut App, watch: CancelKey, out: &mut Out) {
    if let Some(running) = app.inflight.remove(&watch).and_then(|p| p.busy) {
        app.busy.remove(&running);
    }
    let waiting = app
        .ws
        .panes
        .iter_mut()
        .flat_map(|pane| pane.tabs.iter_mut())
        .filter(|tab| tab.nav.awaiting_release == Some(watch));
    for tab in waiting {
        tab.nav.awaiting_release = None;
        nav::activate(tab, out);
    }
}
