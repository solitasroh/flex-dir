//! The list as shown: sort, grouping and view mode commands, the per-folder view they save,
//! the off-thread sort and merge jobs, group header slots, the viewport. Spec 03 §2.9, §6.
use std::collections::HashSet;
use std::sync::Arc;

use crate::effect::{ComputeJob, Effect, IoRequest, Job, RowPrep, Slot};
use crate::item::{group_label, with_group_key, Entry, ListOp, Reconciled};
use crate::persist::FolderView;
use crate::sort::{Criterion, ItemOrder, SortKey, SortSpec};
use crate::state::{Applying, Content, GroupedSlots, OpenPhase, Tab};
use crate::text::WStr;
use crate::update::{input, nav, tab_key, watch, Env, Out};
use crate::viewmode::{self, Grid, ViewMode, Viewport};

/// The group key leads the sort whatever the view mode; that is what keeps a group's rows
/// adjacent (spec 03 §6.2).
fn item_order(view: &FolderView) -> ItemOrder {
    ItemOrder {
        sort: with_group_key(&view.sort, view.group),
        folders_first: true,
    }
}

pub(crate) fn row_prep(view: &FolderView, show_hidden: bool, env: &Env) -> RowPrep {
    RowPrep {
        show_hidden,
        order: item_order(view),
        culture: Arc::new(env.culture.clone()),
    }
}

/// Sorting or merging 100k rows is not done here: the job goes to a worker with the revision
/// it was cut from. A tab has one such job at a time (the slot replaces), so the job is
/// always the one that covers everything pending: the open's merge, the watch's merge, or a
/// plain sort, each of which sorts in the current order.
pub(crate) fn recompute(tab: &mut Tab, out: &mut Out) {
    let order = item_order(&tab.content.view);
    let (rev, entries) = (tab.content.rev, tab.content.entries.clone());
    let job = match (&tab.nav.phase, &tab.watch.applying) {
        (OpenPhase::Settling { moving: false }, _) => ComputeJob::Merge {
            rev,
            current: entries,
            reread: tab.content.reread_buffer.clone(),
            order,
        },
        (
            _,
            Some(Applying::Reconcile {
                reread,
                removals,
                renames,
            }),
        ) => ComputeJob::Reconcile {
            rev,
            entries,
            selection: tab.inter.selection.names().cloned().collect(),
            reread: reread.clone(),
            removals: removals.clone(),
            renames: renames.clone(),
            order,
        },
        _ => ComputeJob::Sort {
            rev,
            entries,
            order,
        },
    };
    out.io(tab.id, Slot::Compute, tab.nav.gen.0, Job::Compute(job));
}

/// A result cut from a list that has moved since is dropped. While batches are still
/// arriving the end of the listing sorts anyway; otherwise the job is asked again.
fn moved(tab: &mut Tab, rev: u64, out: &mut Out) -> bool {
    if rev == tab.content.rev {
        return false;
    }
    let filling = matches!(
        tab.nav.phase,
        OpenPhase::LoadingView { .. } | OpenPhase::Enumerating { .. }
    );
    if !filling {
        recompute(tab, out);
    }
    true
}

pub fn on_sorted(
    tab: &mut Tab,
    show_hidden: bool,
    rev: u64,
    entries: Vec<Arc<Entry>>,
    env: &Env,
    out: &mut Out,
) {
    if moved(tab, rev, out) {
        return;
    }
    tab.content.entries = entries;
    list_changed(tab, &[], env);
    if tab.nav.phase == (OpenPhase::Settling { moving: true }) {
        nav::finish_open(tab, show_hidden, env, out);
    }
}

pub fn on_reconciled(
    tab: &mut Tab,
    show_hidden: bool,
    rev: u64,
    result: Reconciled,
    env: &Env,
    out: &mut Out,
) {
    if moved(tab, rev, out) {
        return;
    }
    if tab.nav.phase == (OpenPhase::Settling { moving: false }) {
        tab.content.entries = result.entries;
        tab.content.reread_buffer.clear();
        list_changed(tab, &result.ops, env);
        nav::finish_open(tab, show_hidden, env, out);
    } else if matches!(tab.watch.applying, Some(Applying::Reconcile { .. })) {
        watch::apply_reconciled(tab, show_hidden, result, env, out);
    }
}

/// The list's content or order changed: results cut from the old one are void, the header
/// slots are rebuilt, and the scroll offset stays where it was unless the content shrank
/// under it.
pub(crate) fn list_changed(tab: &mut Tab, ops: &[ListOp], env: &Env) {
    tab.content.rev += 1;
    rebuild_slots(&mut tab.content, env);
    let grid = grid(&tab.content, &tab.inter.viewport);
    tab.inter.viewport.offset = viewmode::anchor_after(ops, &grid, &tab.inter.viewport);
    input::retry_reveal(tab);
}

/// View mode, group key or collapsed set changed; the list did not.
pub(crate) fn layout_changed(tab: &mut Tab, env: &Env) {
    rebuild_slots(&mut tab.content, env);
    let grid = grid(&tab.content, &tab.inter.viewport);
    tab.inter.viewport.offset = viewmode::anchor_after(&[], &grid, &tab.inter.viewport);
    input::retry_reveal(tab);
}

/// Header rows exist only with a group key, in a mode that shows them, over a non-empty
/// list; a header falls wherever the label changes along the sorted list (spec 03 §6.2).
fn rebuild_slots(content: &mut Content, env: &Env) {
    let headers = viewmode::spec(content.view.mode).shows_group_headers;
    content.slots_cache = match content.view.group {
        Some(key) if headers && !content.entries.is_empty() => {
            let labels: Vec<WStr> = content
                .entries
                .iter()
                .map(|e| group_label(e, key, env.now, env.tz))
                .collect();
            let collapsed: HashSet<WStr> = content.view.collapsed().iter().cloned().collect();
            let (headers, slots) = viewmode::group_slots(&labels, &collapsed);
            Some(GroupedSlots { headers, slots })
        }
        _ => None,
    };
}

pub(crate) fn grid(content: &Content, viewport: &Viewport) -> Grid {
    match &content.slots_cache {
        Some(grouped) => {
            let headers: Vec<usize> = grouped.headers.iter().map(|h| h.slot).collect();
            viewmode::grid(content.view.mode, viewport, grouped.slots.len(), &headers)
        }
        None => viewmode::grid(content.view.mode, viewport, content.entries.len(), &[]),
    }
}

/// A hidden pane reports 0×0; taking that would collapse the per-line count.
pub fn set_viewport(tab: &mut Tab, viewport: Viewport) {
    if viewmode::viewport_usable(viewport.size) {
        tab.inter.viewport = viewport;
    }
}

/// The sort order changed: the shown rows are re-sorted, never reread.
pub(crate) fn order_changed(tab: &mut Tab, out: &mut Out) {
    tab.content.rev += 1;
    recompute(tab, out);
}

/// Column header click, `Ctrl+1~4`: the same key flips the direction, another key starts
/// ascending; always exactly one key (spec 03 §6.1).
pub fn sort_by(tab: &mut Tab, key: SortKey, out: &mut Out) {
    let current = tab.content.view.sort.primary();
    let descending = current.key == key && !current.descending;
    tab.content.view.sort =
        SortSpec::new(vec![Criterion { key, descending }]).expect("one criterion");
    order_changed(tab, out);
    save_view(tab, out);
}

/// A changed key expands every group: "PNG" under the type key and "P" under the name key
/// must not share one collapsed set.
pub fn group_by(tab: &mut Tab, key: Option<SortKey>, env: &Env, out: &mut Out) {
    if tab.content.view.group != key {
        tab.content.view.group = key;
        tab.content.view.set_collapsed(Vec::new());
        layout_changed(tab, env);
        order_changed(tab, out);
    }
    save_view(tab, out);
}

/// Group header click. By label, so a refresh that adds or drops a group never moves the
/// collapse to a neighbour.
pub fn toggle_group(tab: &mut Tab, label: &WStr, env: &Env, out: &mut Out) {
    if tab.content.view.group.is_none() {
        return;
    }
    let mut collapsed = tab.content.view.collapsed().to_vec();
    match collapsed.iter().position(|l| l == label) {
        Some(at) => {
            collapsed.remove(at);
        }
        None => collapsed.push(label.clone()),
    }
    tab.content.view.set_collapsed(collapsed);
    layout_changed(tab, env);
    save_view(tab, out);
}

/// The same rows drawn another way: nothing is reread, selection and status stay.
pub fn view_as(tab: &mut Tab, mode: ViewMode, env: &Env, out: &mut Out) {
    tab.content.view.mode = mode;
    layout_changed(tab, env);
    save_view(tab, out);
}

/// Not tied to the open's generation: a save must finish even if the tab moves on, and its
/// result is not waited for (a failed save only means defaults next time).
fn save_view(tab: &Tab, out: &mut Out) {
    if let Some(folder) = tab.nav.folder.clone() {
        out.push(Effect::Io(IoRequest {
            key: tab_key(tab.id, Slot::Store, 0),
            job: Job::SaveFolderView(folder, tab.content.view.clone()),
        }));
    }
}
