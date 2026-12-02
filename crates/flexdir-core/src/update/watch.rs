//! External changes: holding them during an open, change group -> single-entry reads ->
//! merge, overflow and its backoff, a dead watch, pause. Spec 01 §11-§12, 03 §4.
use std::sync::Arc;

use crate::backoff;
use crate::effect::{CancelKey, Effect, Job, Slot};
use crate::item::{visible, ChangeBatch, Entry, FolderChange, Reconciled};
use crate::location::Location;
use crate::msg::TimerId;
use crate::policy;
use crate::state::{Applying, OpenPhase, OpenReason, Status, Tab, TabId, Watch};
use crate::text::WStr;
use crate::update::listing::{self, Labels};
use crate::update::{nav, tab_key, Env, Out};

/// A new open's watch replaces the previous one: what that one collected is dropped, and its
/// answers are stale by generation (spec 03 §4.1).
pub(crate) fn restart(watch: &mut Watch, tab: TabId, gen: u32, target: &Location, out: &mut Out) {
    watch.held.clear();
    watch.applying = None;
    watch.reread_due = false;
    watch.active = target.caps().can_watch;
    if watch.active {
        out.io(tab, Slot::Watch, gen, Job::Watch(target.clone()));
    }
}

pub(crate) fn stop(tab: &mut Tab, out: &mut Out) {
    tab.watch.held.clear();
    tab.watch.applying = None;
    if std::mem::take(&mut tab.watch.active) {
        out.cancel(tab.id, Slot::Watch, tab.nav.gen.0);
    }
}

/// The tab leaves the screen: only the watch goes; list, selection, history and folder stay.
/// Returns the watch let go of, whose `Reply::Released` the tab coming on screen waits for.
/// `None` when there was none to let go (never opened, already paused).
pub fn pause(tab: &mut Tab, out: &mut Out) -> Option<CancelKey> {
    nav::stop_git(tab, out);
    if !tab.watch.active {
        return None;
    }
    tab.watch.reread_due = false;
    stop(tab, out);
    Some(tab_key(tab.id, Slot::Watch, tab.nav.gen.0))
}

/// A group of notifications from the current watch. It waits while the folder is being
/// listed (the first batch would overwrite it) and while an earlier group is being applied.
pub fn on_changes(
    tab: &mut Tab,
    show_hidden: bool,
    changes: Vec<FolderChange>,
    env: &Env,
    out: &mut Out,
) {
    if !tab.watch.active || tab.watch.reread_due {
        return;
    }
    if tab.nav.phase != OpenPhase::Idle || tab.watch.applying.is_some() {
        tab.watch.held.extend(changes);
        return;
    }
    apply(tab, show_hidden, &changes, env, out);
}

/// The stream ended: the folder vanished or the watch died. The list is still valid, so
/// neither it nor the status changes; a refresh re-arms (spec 03 §4.5).
pub fn on_ended(watch: &mut Watch) {
    watch.active = false;
}

pub(crate) fn flush_held(tab: &mut Tab, show_hidden: bool, env: &Env, out: &mut Out) {
    let held = std::mem::take(&mut tab.watch.held);
    apply(tab, show_hidden, &held, env, out);
}

fn apply(tab: &mut Tab, show_hidden: bool, changes: &[FolderChange], env: &Env, out: &mut Out) {
    // The answers are merged into the rows, so the rows' folder is the one read.
    let Some(folder) = tab
        .content
        .folder()
        .cloned()
        .filter(|_| !changes.is_empty())
    else {
        return;
    };
    let batch = ChangeBatch::from(changes);
    if batch.full_refresh {
        return overflow(tab, env, out);
    }
    if batch.reread.is_empty() {
        return merge(tab, batch, Vec::new(), out);
    }
    out.io(
        tab.id,
        Slot::Stat,
        tab.nav.gen.0,
        Job::Stat {
            folder,
            names: batch.reread.clone(),
            prep: listing::row_prep(&tab.content, show_hidden, env),
        },
    );
    tab.watch.applying = Some(Applying::Stat(batch));
}

/// The notification only says what changed; the values are what was read back. A name that
/// is not there, or that the hidden policy filters out, is gone (spec 03 §4.3-5, §19).
pub fn on_stat(
    tab: &mut Tab,
    show_hidden: bool,
    found: Vec<(WStr, Option<Arc<Entry>>)>,
    out: &mut Out,
) {
    let Some(Applying::Stat(batch)) = &mut tab.watch.applying else {
        return;
    };
    let mut batch = std::mem::take(batch);
    let mut reread = Vec::new();
    for (name, entry) in found {
        match entry {
            Some(e) if visible(e.flags, show_hidden) => reread.push(e),
            _ => batch.removals.push(name),
        }
    }
    merge(tab, batch, reread, out);
}

fn merge(tab: &mut Tab, batch: ChangeBatch, reread: Vec<Arc<Entry>>, out: &mut Out) {
    tab.watch.applying = Some(Applying::Reconcile {
        reread,
        removals: batch.removals,
        renames: batch.renames,
    });
    listing::recompute(tab, out);
}

pub fn on_stat_failed(tab: &mut Tab, show_hidden: bool, env: &Env, out: &mut Out) {
    if policy::failed_reread_ends_watch() {
        stop(tab, out);
    } else {
        tab.watch.applying = None;
        flush_held(tab, show_hidden, env, out);
    }
}

/// The merge of a change group came back for the list it was cut from.
pub(crate) fn apply_reconciled(
    tab: &mut Tab,
    show_hidden: bool,
    result: Reconciled,
    labels: Vec<u32>,
    env: &Env,
    out: &mut Out,
) {
    tab.watch.applying = None;
    tab.content.entries = result.entries;
    listing::list_changed(tab, Labels::Carried(labels), &result.ops, env);
    if policy::watch_update_overwrites_selection() {
        tab.inter.selection.replace(result.selection);
    } else {
        let listed = tab.content.entries.iter().map(|e| &e.name);
        tab.inter.selection.retain(listed);
    }
    if matches!(tab.chrome.status, Status::Idle | Status::Empty) {
        tab.chrome.status = if tab.content.entries.is_empty() {
            Status::Empty
        } else {
            Status::Idle
        };
    }
    nav::refresh_status(tab, env.culture);
    // Spec 08 §6.1: what changed in the folder may change its repository's status.
    nav::reread_git(tab, out);
    flush_held(tab, show_hidden, env, out);
}

/// The watch lost changes; the cure is a full reread. Repeated overflows wait longer each
/// time, because the reread re-arms the watch and some paths overflow again at once.
fn overflow(tab: &mut Tab, env: &Env, out: &mut Out) {
    let watch = &mut tab.watch;
    let consecutive = watch
        .last_overflow_ms
        .is_some_and(|last| backoff::is_consecutive(env.mono_ms as i64 - last as i64));
    watch.overflow_count = if consecutive {
        watch.overflow_count + 1
    } else {
        0
    };
    watch.last_overflow_ms = Some(env.mono_ms);
    let throttled = backoff::is_throttled(watch.overflow_count);
    let delay = backoff::delay(watch.overflow_count);
    if throttled != watch.throttled {
        watch.throttled = throttled;
        nav::refresh_status(tab, env.culture);
    }
    if delay.is_zero() {
        return nav::refresh(tab, OpenReason::OverflowRefresh, out);
    }
    tab.watch.reread_due = true;
    out.push(Effect::Timer {
        id: TimerId::Backoff(tab.id, tab.nav.gen.0),
        after: delay,
    });
}

/// The wait is over. A new open or a pause in the meantime cancelled the reread.
pub fn on_backoff_elapsed(tab: &mut Tab, gen: u32, out: &mut Out) {
    if gen == tab.nav.gen.0 && tab.watch.reread_due {
        nav::refresh(tab, OpenReason::OverflowRefresh, out);
    }
}
