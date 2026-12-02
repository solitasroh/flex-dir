//! The search box and results tabs: Enter starts a walk from the tab's folder into a tab of
//! its own, rows stream in sorted, Esc stops, F5 searches again. Spec 07.
use std::sync::Arc;

use crate::effect::{Effect, Failure, Job, Slot, UiAction, NO_LABEL};
use crate::error::{self, ErrorKind};
use crate::history::Visit;
use crate::item::{format, Culture, Entry};
use crate::location::Location;
use crate::msg::Target;
use crate::search::{Counts, Query, QueryError};
use crate::sort::ItemOrder;
use crate::state::{App, Kept, OpenPhase, Recheck, Results, SearchPhase, Status, Tab, TabId};
use crate::update::listing::{self, Labels};
use crate::update::{io, nav, tabs, watch, Env, Out};

const DOT: &str = " \u{00B7} ";
pub(crate) const NOTHING_FOUND: &str = "찾은 항목이 없습니다.";

/// Spec 07 §2.2: a folder that holds folders to start from, or results to search again.
pub(crate) fn box_enabled(tab: &Tab) -> bool {
    tab.results.is_some() || tab.nav.folder.as_ref().is_some_and(|f| !f.is_server())
}

pub(crate) fn is_searching(tab: &Tab) -> bool {
    tab.results
        .as_ref()
        .is_some_and(|r| r.phase == SearchPhase::Searching)
}

/// Typing clears a regex error; it is checked again on the next Enter (spec 07 §3.3).
pub fn edit(tab: &mut Tab, text: String) {
    tab.search.text = text;
    tab.search.error = None;
}

/// `Ctrl+F` or a click on the box: it becomes a text box with its text selected.
pub fn focus_box(tab: &mut Tab, out: &mut Out) {
    tab.search.editing = true;
    out.push(Effect::Ui(UiAction::FocusSearch(tab.id)));
}

/// The box lost focus: back to showing its text, which stays.
pub fn blur(tab: &mut Tab) {
    tab.search.editing = false;
}

pub fn escape(tab: &mut Tab, env: &Env, out: &mut Out) {
    if is_searching(tab) {
        stop(tab, env, out);
    } else {
        tab.search.editing = false;
        out.push(Effect::Ui(UiAction::FocusList(tab.id)));
    }
}

/// Spec 07 §2.4: from a folder tab, a results tab right of it; from a results tab, the same
/// tab again from the same start folder.
pub fn submit(app: &mut App, id: TabId, env: &Env, out: &mut Out) {
    let regex = app.search_regex;
    let Some((pane, show_hidden)) = pane_of(app, id) else {
        return;
    };
    let Some((tab, _)) = io::tab_mut(app, id) else {
        return;
    };
    if !box_enabled(tab) {
        return;
    }
    let text = tab.search.text.clone();
    let query = match Query::parse(&text, regex) {
        Ok(q) => q,
        Err(QueryError::Empty) => return,
        Err(QueryError::Regex(cause)) => {
            tab.search.error = Some(format!("정규식 오류: {cause}"));
            return;
        }
    };
    if let Some(start) = tab.results.as_ref().map(|r| r.start.clone()) {
        if narrows(tab, &query, regex, show_hidden) {
            return narrow(tab, &start, text, &query, env, out);
        }
        let asked = Asked {
            start,
            text,
            regex,
            query,
            show_hidden,
        };
        return run(tab, asked, env, out);
    }
    let Some(start) = tab.nav.folder.clone() else {
        return;
    };
    // The box this tab comes back to is not being edited, or it would take the keyboard then.
    tab.search.text.clear();
    tab.search.editing = false;
    let at = app
        .ws
        .panes
        .iter()
        .find(|p| p.id == pane)
        .map(|p| tabs::right_of(p, id));
    let mut results = tabs::make_tab(app, pane, None, out);
    results.search.text = text.clone();
    let new = results.id;
    tabs::insert_and_show(app, pane, at.unwrap_or(usize::MAX), results, out);
    if let Some((tab, _)) = io::tab_mut(app, new) {
        let asked = Asked {
            start,
            text,
            regex,
            query,
            show_hidden,
        };
        run(tab, asked, env, out);
    }
}

/// F5 on a results tab (spec 07 §5.5): the same search, under the hidden policy of now.
pub fn again(app: &mut App, target: Target, env: &Env, out: &mut Out) {
    let Some(id) = app.tab(target).map(|t| t.id) else {
        return;
    };
    let Some((_, show_hidden)) = pane_of(app, id) else {
        return;
    };
    let Some((tab, _)) = io::tab_mut(app, id) else {
        return;
    };
    let Some(r) = tab.results.clone() else {
        return;
    };
    if let Ok(query) = Query::parse(&r.text, r.regex) {
        let asked = Asked {
            start: r.start,
            text: r.text,
            regex: r.regex,
            query,
            show_hidden,
        };
        run(tab, asked, env, out);
    }
}

pub fn stop(tab: &mut Tab, env: &Env, out: &mut Out) {
    let Some(r) = tab
        .results
        .as_mut()
        .filter(|r| r.phase == SearchPhase::Searching)
    else {
        return;
    };
    out.cancel(tab.id, Slot::Search, r.gen);
    r.phase = SearchPhase::Stopped;
    settle(tab, env.culture);
}

/// One search to start: what was typed, how it parsed, from where, under which policy.
struct Asked {
    start: Location,
    text: String,
    regex: bool,
    query: Query,
    show_hidden: bool,
}

fn run(tab: &mut Tab, asked: Asked, env: &Env, out: &mut Out) {
    let Asked {
        start,
        text,
        regex,
        query,
        show_hidden,
    } = asked;
    let gen = match &tab.results {
        Some(r) => {
            out.cancel(tab.id, Slot::Search, r.gen);
            r.gen + 1
        }
        None => {
            tab.nav.history.navigate(Visit::Results);
            1
        }
    };
    tab.results = Some(Results {
        start: start.clone(),
        text,
        regex,
        gen,
        phase: SearchPhase::Searching,
        counts: Counts::default(),
        show_hidden,
        narrowed: false,
    });
    show_below(tab, &start, Vec::new(), env, out);
    tab.chrome.status = Status::Enumerating;
    tab.chrome.message = Some(line(tab, env.culture));
    out.io(
        tab.id,
        Slot::Search,
        gen,
        Job::Search {
            start,
            query: Arc::new(query),
            show_hidden,
            prep: listing::row_prep(&tab.content, show_hidden, env),
        },
    );
}

/// Spec 07 §5.5: the finished search before, under the same policy, holds every row `query`
/// can match.
fn narrows(tab: &Tab, query: &Query, regex: bool, show_hidden: bool) -> bool {
    let Some(r) = &tab.results else {
        return false;
    };
    r.phase == SearchPhase::Done
        && !regex
        && !r.regex
        && r.show_hidden == show_hidden
        && Query::parse(&r.text, false).is_ok_and(|was| query.narrows(&was))
}

fn narrow(tab: &mut Tab, start: &Location, text: String, query: &Query, env: &Env, out: &mut Out) {
    let rows: Vec<Arc<Entry>> = tab
        .content
        .entries
        .iter()
        .filter(|e| query.matches(e.leaf.raw().units()))
        .cloned()
        .collect();
    if let Some(r) = &mut tab.results {
        r.text = text;
        r.narrowed = true;
    }
    show_below(tab, start, rows, env, out);
    settle(tab, env.culture);
}

/// The list becomes results below `start`: a fresh screen, nothing selected, no pictures of
/// the previous list.
fn show_below(tab: &mut Tab, start: &Location, rows: Vec<Arc<Entry>>, env: &Env, out: &mut Out) {
    out.cancel(tab.id, Slot::Visuals, tab.visuals.gen);
    tab.visuals.gen += 1;
    tab.visuals.visible.clear();
    tab.visuals.thumbs.clear();
    tab.visuals.held = None;
    tab.inter.selection.clear();
    tab.inter.focus = None;
    tab.inter.renaming = None;
    tab.inter.viewport.offset = (0.0, 0.0);
    tab.nav.address_edit = start.display().to_display();
    tab.nav.address_editing = false;
    tab.content.replace_below(start, rows);
    listing::list_changed(tab, Labels::Carried(Vec::new()), &[], env);
    out.io(
        tab.id,
        Slot::FreeSpace,
        tab.nav.gen.0,
        Job::FreeSpace(start.clone()),
    );
    nav::ask_git(tab, start.clone(), out);
}

/// The tab leaves its results for a folder: a running search stops, and the screen is kept
/// for going back (spec 07 §6.1). The rows stay drawn until the folder's first batch.
pub(crate) fn leave(tab: &mut Tab, out: &mut Out) {
    let Some(mut results) = tab.results.take() else {
        return;
    };
    if results.phase == SearchPhase::Searching {
        out.cancel(tab.id, Slot::Search, results.gen);
        results.phase = SearchPhase::Stopped;
    }
    tab.kept = Some(Kept {
        results,
        entries: tab.content.entries.clone(),
        view: tab.content.view.clone(),
    });
}

/// Back to the kept results: the folder's open and watch end, the list comes back as it was
/// left, and nothing is searched again (spec 07 §6.2).
pub(crate) fn restore(tab: &mut Tab, env: &Env, out: &mut Out) {
    let Some(kept) = tab.kept.take() else {
        return;
    };
    watch::stop(tab, out);
    tab.nav.issue(tab.id, out);
    tab.nav.folder = None;
    tab.nav.pending = None;
    tab.nav.phase = OpenPhase::Idle;
    tab.nav.climbed_from = None;
    tab.content.reread_buffer.clear();
    tab.content.view = kept.view;
    let start = kept.results.start.clone();
    tab.results = Some(kept.results);
    show_below(tab, &start, kept.entries, env, out);
    settle(tab, env.culture);
}

/// The paths to look at after a file operation: each row's own, and a renamed row's new one
/// after it. A row no longer listed has none.
pub(crate) fn recheck_paths(tab: &Tab, rows: &[Recheck]) -> Vec<Location> {
    let mut paths = Vec::new();
    for r in rows {
        paths.extend(tab.content.path(&r.row));
        if let Some(new) = &r.renamed {
            paths.extend(tab.content.sibling(&r.row, new).and_then(Result::ok));
        }
    }
    paths
}

/// What the look found (spec 07 §5.8): a row gone from its place leaves the list, unless a
/// rename put it under its new name, which it then takes. Answers come in `recheck_paths`'
/// order; the rows are walked again the same way, so a row without a path takes none.
pub(crate) fn on_rechecked(tab: &mut Tab, rows: &[Recheck], found: &[bool], env: &Env) {
    let mut answers = found.iter().copied();
    let mut changed = false;
    for r in rows {
        let Some(at) = tab.content.entries.iter().position(|e| e.name == r.row) else {
            continue;
        };
        let here = tab
            .content
            .path(&r.row)
            .map(|_| answers.next().unwrap_or(true));
        let moved_to = match &r.renamed {
            Some(new) => {
                let path = tab.content.sibling(&r.row, new).and_then(Result::ok);
                path.map(|_| (new, answers.next().unwrap_or(false)))
            }
            None => None,
        };
        if here != Some(false) {
            continue;
        }
        let old = tab.content.entries.remove(at);
        if let Some((new, true)) = moved_to {
            let renamed = Arc::new(old.renamed(new));
            let order = listing::item_order(&tab.content);
            let current = std::mem::take(&mut tab.content.entries);
            tab.content.entries = merge(current, vec![renamed], &order, Vec::new()).0;
        }
        changed = true;
    }
    if changed {
        let listed = tab.content.entries.iter().map(|e| &e.name);
        tab.inter.selection.retain(listed);
        listing::list_changed(tab, Labels::Carried(Vec::new()), &[], env);
        if tab.content.entries.is_empty() && tab.chrome.status == Status::Idle {
            tab.chrome.status = Status::Empty;
        }
        nav::refresh_status(tab, env.culture);
    }
}

/// A batch comes sorted in itself; it is merged into the sorted list so the list is in
/// order at every step (spec 07 §4.2).
pub fn on_found(tab: &mut Tab, rows: Vec<Arc<Entry>>, counts: Counts, env: &Env) {
    let Some(r) = tab
        .results
        .as_mut()
        .filter(|r| r.phase == SearchPhase::Searching)
    else {
        return;
    };
    r.counts = counts;
    if !rows.is_empty() {
        let order = listing::item_order(&tab.content);
        let current = std::mem::take(&mut tab.content.entries);
        let ids = std::mem::take(&mut tab.content.groups.ids);
        let (entries, ids) = merge(current, rows, &order, ids);
        tab.content.entries = entries;
        listing::list_changed(tab, Labels::Carried(ids), &[], env);
    }
    tab.chrome.message = Some(line(tab, env.culture));
}

pub fn on_end(tab: &mut Tab, result: Result<(), Failure>, env: &Env) {
    let Some(r) = tab
        .results
        .as_mut()
        .filter(|r| r.phase == SearchPhase::Searching)
    else {
        return;
    };
    match result {
        Ok(()) => {
            r.phase = SearchPhase::Done;
            settle(tab, env.culture);
        }
        Err(failure) => {
            r.phase = SearchPhase::Failed;
            let (kind, at) = match failure {
                Failure::Location { kind, at, .. } => (kind, at),
                Failure::Other(_) => (ErrorKind::Unknown, r.start.clone()),
            };
            tab.chrome.status = Status::Error;
            tab.chrome.message = Some(error::describe(kind, &at));
        }
    }
}

/// The walk is over or stopped: the list's own status, then the summary line.
fn settle(tab: &mut Tab, culture: &Culture) {
    tab.chrome.status = if tab.content.entries.is_empty() {
        Status::Empty
    } else {
        Status::Idle
    };
    nav::refresh_status(tab, culture);
}

/// Spec 07 §5.4, for `nav::refresh_status` and the stream.
pub(crate) fn line(tab: &Tab, c: &Culture) -> String {
    let Some(r) = &tab.results else {
        return String::new();
    };
    let found = format::count(tab.content.entries.len() as u64, c);
    let folders = format::count(r.counts.folders, c);
    let selected = tab.inter.selection.len() as u64;
    let mut line = match r.phase {
        SearchPhase::Searching => format!("찾는 중\u{2026} {found}개{DOT}폴더 {folders}개"),
        _ if selected > 0 => nav::status_line(&tab.content, &tab.inter.selection, false, c),
        SearchPhase::Stopped => format!("멈춤{DOT}{found}개 찾음{DOT}폴더 {folders}개 훑음"),
        SearchPhase::Done if r.narrowed => format!("{found}개 찾음{DOT}이전 결과에서 걸러냄"),
        SearchPhase::Done | SearchPhase::Failed => {
            format!("{found}개 찾음{DOT}폴더 {folders}개 훑음")
        }
    };
    if r.counts.skipped > 0 {
        let skipped = format::count(r.counts.skipped, c);
        line.push_str(&format!("{DOT}열지 못한 폴더 {skipped}개"));
    }
    if r.narrowed && r.phase == SearchPhase::Done && selected == 0 {
        line.push_str(&format!("{DOT}F5로 다시 검색"));
    }
    line
}

/// `old` with `new` merged in, and `ids` (the group labels of `old`, if it has them) with a
/// `NO_LABEL` where each new row went, so only the new rows are labelled.
fn merge(
    old: Vec<Arc<Entry>>,
    mut new: Vec<Arc<Entry>>,
    order: &ItemOrder,
    ids: Vec<u32>,
) -> (Vec<Arc<Entry>>, Vec<u32>) {
    order.sort(&mut new);
    // A batch is a few hundred rows against up to millions: binary search each one's place
    // instead of comparing it with every old row on the way.
    let mut places = Vec::with_capacity(new.len());
    let mut lo = 0;
    for y in &new {
        lo += old[lo..].partition_point(|x| !order.cmp(y, x).is_lt());
        places.push(lo);
    }
    let labelled = ids.len() == old.len();
    let mut labels = Vec::with_capacity(if labelled { ids.len() + new.len() } else { 0 });
    let mut out = Vec::with_capacity(old.len() + new.len());
    let mut a = old.into_iter();
    let mut taken = 0;
    for (y, at) in new.into_iter().zip(places) {
        out.extend(a.by_ref().take(at - taken));
        if labelled {
            labels.extend_from_slice(&ids[taken..at]);
            labels.push(NO_LABEL);
        }
        taken = at;
        out.push(y);
    }
    out.extend(a);
    if labelled {
        labels.extend_from_slice(&ids[taken..]);
    }
    (out, labels)
}

/// The pane holding `id`, and its hidden-items policy.
fn pane_of(app: &App, id: TabId) -> Option<(crate::state::PaneId, bool)> {
    app.ws
        .panes
        .iter()
        .find(|p| p.tabs.iter().any(|t| t.id == id))
        .map(|p| (p.id, p.show_hidden))
}
