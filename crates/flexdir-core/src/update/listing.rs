//! The list as shown: sort, grouping and view mode commands, the per-folder view they save,
//! the off-thread sort and merge jobs, group header slots, the viewport. Spec 03 §2.9, §6.
use std::collections::HashSet;
use std::sync::Arc;

use crate::effect::{ComputeJob, Effect, IoRequest, Job, RowPrep, Slot, NO_LABEL};
use crate::item::{group_label, local_day, with_group_key, Entry, ListOp, Reconciled};
use crate::sort::{Criterion, ItemOrder, SortKey, SortSpec};
use crate::state::{Applying, Content, GroupedSlots, Groups, OpenPhase, Tab};
use crate::text::WStr;
use crate::update::{input, nav, tab_key, watch, Env, Out};
use crate::viewmode::{self, Grid, ViewMode, Viewport};

/// The group key leads the sort whatever the view mode; that is what keeps a group's rows
/// adjacent (spec 03 §6.2).
pub(crate) fn item_order(content: &Content) -> ItemOrder {
    let view = &content.view;
    ItemOrder {
        sort: with_group_key(&view.sort, view.group),
        folders_first: true,
        by_location: content.by_location,
    }
}

pub(crate) fn row_prep(content: &Content, show_hidden: bool, env: &Env) -> RowPrep {
    RowPrep {
        show_hidden,
        order: item_order(content),
        culture: Arc::new(env.culture.clone()),
    }
}

/// Sorting or merging 100k rows is not done here: the job goes to a worker with the revision
/// it was cut from. A tab has one such job at a time (the slot replaces), so the job is
/// always the one that covers everything pending: the open's merge, the watch's merge, or a
/// plain sort, each of which sorts in the current order.
pub(crate) fn recompute(tab: &mut Tab, out: &mut Out) {
    let order = item_order(&tab.content);
    let (rev, entries) = (tab.content.rev, tab.content.entries.clone());
    let labels = tab.content.groups.ids.clone();
    let job = match (&tab.nav.phase, &tab.watch.applying) {
        (OpenPhase::Settling { moving: false }, _) => ComputeJob::Merge {
            rev,
            current: entries,
            reread: tab.content.reread_buffer.clone(),
            order,
            labels,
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
            labels,
        },
        _ => ComputeJob::Sort {
            rev,
            entries,
            order,
            labels,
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
    labels: Vec<u32>,
    env: &Env,
    out: &mut Out,
) {
    if moved(tab, rev, out) {
        return;
    }
    tab.content.entries = entries;
    list_changed(tab, Labels::Carried(labels), &[], env);
    if tab.nav.phase == (OpenPhase::Settling { moving: true }) {
        nav::finish_open(tab, show_hidden, env, out);
    }
}

pub fn on_reconciled(
    tab: &mut Tab,
    show_hidden: bool,
    rev: u64,
    result: Reconciled,
    labels: Vec<u32>,
    env: &Env,
    out: &mut Out,
) {
    if moved(tab, rev, out) {
        return;
    }
    if tab.nav.phase == (OpenPhase::Settling { moving: false }) {
        // A reread started before the folder's first batch merges into the previous
        // folder's rows; what comes out is this folder's list all the same.
        let folder = tab.nav.folder.as_ref().expect("a listing has a folder");
        tab.content.replace(folder, result.entries);
        tab.content.reread_buffer.clear();
        list_changed(tab, Labels::Carried(labels), &result.ops, env);
        nav::finish_open(tab, show_hidden, env, out);
    } else if matches!(tab.watch.applying, Some(Applying::Reconcile { .. })) {
        watch::apply_reconciled(tab, show_hidden, result, labels, env, out);
    }
}

/// Where the group labels of a changed list come from.
pub(crate) enum Labels {
    /// The rows that were there keep theirs; rows after them are new.
    Kept,
    /// The list is another one: the labels the job that built it carried, `NO_LABEL` for a
    /// row it brought in, or none at all.
    Carried(Vec<u32>),
}

impl Groups {
    fn intern(&mut self, label: WStr) -> u32 {
        if let Some(&id) = self.index.get(&label) {
            return id;
        }
        let id = self.names.len() as u32;
        self.names.push(label.clone());
        self.index.insert(label, id);
        id
    }
}

/// Gives every entry its group label, computing only the ones not known yet. A label is a
/// function of the entry, the key and (for the modified date) the day, so all of them are
/// computed again only when the key or the day moved. Returns how many entries from the
/// front kept the label they had: the headers and slots built for those still hold.
fn relabel(content: &mut Content, change: Labels, env: &Env) -> usize {
    let groups = &mut content.groups;
    let Some(key) = content.view.group else {
        *groups = Groups::default();
        return 0;
    };
    let day = match key {
        SortKey::Modified => local_day(env.now, env.tz),
        _ => 0,
    };
    let fresh = groups.key == Some(key) && groups.day == day;
    if !fresh {
        *groups = Groups {
            key: Some(key),
            day,
            ..Groups::default()
        };
    }
    let kept = match change {
        Labels::Carried(ids) if fresh && ids.len() == content.entries.len() => {
            groups.ids = ids;
            0
        }
        Labels::Carried(_) => {
            groups.ids.clear();
            0
        }
        // A list that shrank is another list.
        Labels::Kept if groups.ids.len() <= content.entries.len() => groups.ids.len(),
        Labels::Kept => 0,
    };
    groups.ids.resize(content.entries.len(), NO_LABEL);
    for i in kept..content.entries.len() {
        if groups.ids[i] == NO_LABEL {
            let label = group_label(&content.entries[i], key, env.now, env.tz);
            groups.ids[i] = groups.intern(label);
        }
    }
    kept
}

/// The list's content or order changed: results cut from the old one are void, the header
/// slots are rebuilt, and the scroll offset stays where it was unless the content shrank
/// under it.
pub(crate) fn list_changed(tab: &mut Tab, labels: Labels, ops: &[ListOp], env: &Env) {
    tab.content.rev += 1;
    let kept = relabel(&mut tab.content, labels, env);
    rebuild_slots(&mut tab.content, kept);
    let grid = grid(&tab.content, &tab.inter.viewport);
    tab.inter.viewport.offset = viewmode::anchor_after(ops, &grid, &tab.inter.viewport);
    input::retry_reveal(tab);
}

/// View mode, group key or collapsed set changed; the list did not.
pub(crate) fn layout_changed(tab: &mut Tab, env: &Env) {
    relabel(&mut tab.content, Labels::Kept, env);
    rebuild_slots(&mut tab.content, 0);
    let grid = grid(&tab.content, &tab.inter.viewport);
    tab.inter.viewport.offset = viewmode::anchor_after(&[], &grid, &tab.inter.viewport);
    input::retry_reveal(tab);
}

/// Header rows exist only with a group key, in a mode that shows them, over a non-empty
/// list; a header falls wherever the label changes along the sorted list (spec 03 §6.2).
/// The first `kept` entries are as they were when the slots were last built, under the same
/// view: only what follows them is added.
fn rebuild_slots(content: &mut Content, kept: usize) {
    let shown = viewmode::spec(content.view.mode).shows_group_headers;
    if content.view.group.is_none() || !shown || content.entries.is_empty() {
        content.slots_cache = None;
        return;
    }
    let grouped = content.slots_cache.get_or_insert_with(|| GroupedSlots {
        headers: Vec::new(),
        slots: Vec::new(),
    });
    let from = if grouped.headers.is_empty() { 0 } else { kept };
    if from == 0 {
        grouped.headers.clear();
        grouped.slots.clear();
    }
    let names = &content.groups.names;
    let collapsed: HashSet<&WStr> = content.view.collapsed().iter().collect();
    viewmode::extend_group_slots(
        &mut grouped.headers,
        &mut grouped.slots,
        &content.groups.ids,
        from,
        |&id| names[id as usize].clone(),
        |&id| collapsed.contains(&names[id as usize]),
    );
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
/// Results by location (spec 07 §5.3): ascending first, then each click reverses.
pub fn sort_by_location(tab: &mut Tab, out: &mut Out) {
    tab.content.by_location = Some(tab.content.by_location == Some(false));
    order_changed(tab, out);
}

pub fn sort_by(tab: &mut Tab, key: SortKey, out: &mut Out) {
    let current = tab.content.view.sort.primary();
    let descending = tab.content.by_location.is_none() && current.key == key && !current.descending;
    tab.content.by_location = None;
    tab.content.view.sort =
        SortSpec::new(vec![Criterion { key, descending }]).expect("one criterion");
    order_changed(tab, out);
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
pub fn view_as(tab: &mut Tab, mode: ViewMode, env: &Env) {
    tab.content.view.mode = mode;
    layout_changed(tab, env);
}

/// Not tied to the open's generation: a save must finish even if the tab moves on, and its
/// result is not waited for (a failed save only means defaults next time).
fn save_view(tab: &Tab, out: &mut Out) {
    if let Some(job) = view_save(tab) {
        out.push(Effect::Io(IoRequest {
            key: tab_key(tab.id, Slot::Store, 0),
            job,
        }));
    }
}

/// The save of the folder's view as it is now; nothing for a tab with no folder. The sort,
/// group and view commands ask for it themselves: it is the job they wait on.
pub(crate) fn view_save(tab: &Tab) -> Option<Job> {
    let folder = tab.nav.folder.clone()?;
    Some(Job::SaveFolderView(folder, tab.content.view.clone()))
}
