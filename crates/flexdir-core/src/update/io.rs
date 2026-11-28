//! Routes a reply to its owner. This is the one place where stale results are dropped:
//! a reply whose tab is gone finds nothing, and one from an older generation goes no further
//! (spec 03 §2.8). Cancellation only saves work; correctness rests on this check.
use crate::effect::{CancelKey, IoReply, Owner, Reply, Slot};
use crate::state::{App, Tab, TabId};
use crate::update::{files, lifecycle, listing, nav, tools, tree, visuals, watch, Env, Out};

pub fn route(app: &mut App, reply: IoReply, env: &Env, out: &mut Out) {
    let IoReply { key, body } = reply;
    match (key.owner, body) {
        // Not for its owner: whichever tab waits for this watch to end opens now.
        (_, Reply::Released) => released(app, key, out),
        // Owed to the app as well as the tab: the command they keep disabled.
        (Owner::Tab(_), body) if matches!(key.slot, Slot::FileOp | Slot::ShellMenu) => {
            files::on_reply(app, key, body, env, out)
        }
        (Owner::Tab(id), body) => {
            if let Some((tab, show_hidden)) = tab_mut(app, id) {
                if !stale(tab, key) {
                    tab_reply(tab, show_hidden, key, body, env, out);
                }
            }
        }
        (Owner::Node(_), body) => tree::on_reply(app, key, body, env, out),
        (Owner::Workspace, body) => lifecycle::on_reply(app, key, body, env, out),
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
        | Slot::FreeSpace => tab.nav.gen.0,
        Slot::Visuals => tab.visuals.gen,
        Slot::Tools => tab.chrome.tools.detect_gen,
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
        (Slot::Enumerate, Reply::Batch(batch)) => nav::on_batch(tab, batch, env),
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
        (Slot::KnownFolders, body) => nav::on_known_folders(tab, body),
        (Slot::Visuals, body) => visuals::on_reply(tab, key, body, env, out),
        (Slot::Tools, body) => tools::on_reply(tab, body, env, out),
        // A view-state save answers `End`; a failed save only means defaults next time.
        // Anything else is a reply its slot's contract does not have.
        _ => {}
    }
}

fn released(app: &mut App, watch: CancelKey, out: &mut Out) {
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
