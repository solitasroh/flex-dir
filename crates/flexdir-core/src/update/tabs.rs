//! Tabs: new/close/reopen/duplicate/pin/rename/send, switching, the strip. Spec 03 §23,
//! 04 §6, 05 탭 줄 배치와 스크롤.
//!
//! Only a pane's active tab holds a watch. A tab that leaves the screen lets its watch go
//! and the tab that comes opens once that watch has really ended (`Reply::Released`).
use crate::command::{self, Command};
use crate::effect::{CancelKey, Effect, UiAction};
use crate::location::Location;
use crate::msg::Target;
use crate::policy;
use crate::settings::start_folder;
use crate::state::{App, ClosedTab, FollowUp, Pane, PaneId, Pending, Scope, Tab, TabId, Workspace};
use crate::tabstrip::{self, Strip};
use crate::update::{nav, tools, watch, workspace, Out};

/// Spec 04 §6.10: how many closed tabs can be brought back.
const CLOSED_DEPTH: usize = 10;

pub fn command(app: &mut App, cmd: Command, target: Target, out: &mut Out) {
    match cmd {
        Command::NewTab => new_tab(app, target, out),
        Command::NextTab => step_tab(app, 1, out),
        Command::PrevTab => step_tab(app, -1, out),
        Command::ReopenTab => reopen(app, out),
        _ => {
            let Some(tab) = app.tab(target).map(|t| t.id) else {
                return;
            };
            tab_command(app, cmd, tab, target, out);
        }
    }
}

fn tab_command(app: &mut App, cmd: Command, tab: TabId, target: Target, out: &mut Out) {
    let Some(pane) = app.pane_of(Target::Tab(tab)) else {
        return;
    };
    // Named before the tab can leave its pane: the scope is the pane's.
    let held = (command::scope(app, cmd, target), cmd);
    match cmd {
        // A click on a tab: the pane first, then the tab (spec 04 §2.1).
        Command::ActivateTab => {
            workspace::activate(&mut app.ws, pane);
            switch_to(app, pane, tab, out);
        }
        Command::CloseTab => {
            let released = close(app, pane, tab, out);
            hold_until_released(app, held, released);
        }
        Command::CloseOtherTabs => {
            switch_to(app, pane, tab, out);
            let others = tabs_of(&app.ws, pane).into_iter().rev();
            for other in others.filter(|&t| t != tab) {
                close(app, pane, other, out);
            }
        }
        Command::CloseTabsToRight => {
            let drawn = drawing_order(&app.ws, pane);
            let at = drawn.iter().position(|&t| t == tab).unwrap_or(drawn.len());
            let mut released = None;
            for &other in drawn[(at + 1).min(drawn.len())..].iter().rev() {
                released = close(app, pane, other, out).or(released);
            }
            hold_until_released(app, held, released);
        }
        Command::DuplicateTab => duplicate(app, pane, tab, out),
        Command::TogglePin => with_tab(app, tab, |t| t.chrome.pinned = !t.chrome.pinned),
        Command::RenameTab => with_tab(app, tab, |t| t.chrome.title_editing = true),
        Command::CancelTitleEdit => with_tab(app, tab, |t| t.chrome.title_editing = false),
        Command::SendTab => {
            let to = if pane == app.ws.active {
                app.ws.other_pane().map(|p| p.id)
            } else {
                Some(app.ws.active)
            };
            if let Some(to) = to {
                let released = send(app, tab, to, out);
                hold_until_released(app, held, released);
            }
        }
        _ => {}
    }
}

/// Spec 04 §13: closing and sending wait for the watch they let go to really end, and are
/// not taken again until then.
fn hold_until_released(app: &mut App, busy: (Scope, Command), released: Option<CancelKey>) {
    if let Some(watch) = released {
        app.busy.insert(busy);
        let pending = Pending {
            busy: Some(busy),
            then: FollowUp::Silent,
        };
        // Two commands can come to wait on one watch (a tab closed, then the tab that took
        // its place sent away before the watch ended); the earlier one is let go here.
        if let Some(earlier) = app.inflight.insert(watch, pending).and_then(|p| p.busy) {
            if earlier != busy {
                app.busy.remove(&earlier);
            }
        }
    }
}

fn with_tab(app: &mut App, tab: TabId, f: impl FnOnce(&mut Tab)) {
    if let Some(tab) = app.tab_mut(Target::Tab(tab)) {
        f(tab);
    }
}

fn pane_mut(ws: &mut Workspace, pane: PaneId) -> Option<&mut Pane> {
    ws.panes.iter_mut().find(|p| p.id == pane)
}

fn is_visible(ws: &Workspace, pane: PaneId) -> bool {
    ws.visible_panes().iter().any(|p| p.id == pane)
}

fn tabs_of(ws: &Workspace, pane: PaneId) -> Vec<TabId> {
    let pane = ws.panes.iter().find(|p| p.id == pane);
    pane.map_or_else(Vec::new, |p| p.tabs.iter().map(|t| t.id).collect())
}

/// Spec 04 §6.8: pinning never moves a tab in the list; it is only drawn with the pinned
/// ones, which come first, each group in list order.
pub fn drawing_indices(pinned: &[bool]) -> Vec<usize> {
    let of = |want: bool| (0..pinned.len()).filter(move |&i| pinned[i] == want);
    of(true).chain(of(false)).collect()
}

fn drawing_order(ws: &Workspace, pane: PaneId) -> Vec<TabId> {
    let Some(pane) = ws.panes.iter().find(|p| p.id == pane) else {
        return Vec::new();
    };
    let pinned: Vec<bool> = pane.tabs.iter().map(|t| t.chrome.pinned).collect();
    let drawn = drawing_indices(&pinned).into_iter();
    drawn.map(|i| pane.tabs[i].id).collect()
}

/// Spec 03 §23: the user's title trimmed; blank is "none", the folder's name again.
pub fn normalized_title(text: &str) -> Option<String> {
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Enter in the tab title editor.
pub fn commit_title(app: &mut App, tab: TabId, text: &str) {
    with_tab(app, tab, |t| {
        t.chrome.title = normalized_title(text);
        t.chrome.title_editing = false;
    });
}

/// A tab made for `pane`: not pinned, no title, the pane's own terminal looked for before
/// it opens anything (spec 04 §6.1, §6.4).
pub(crate) fn make_tab(
    app: &mut App,
    pane: PaneId,
    folder: Option<Location>,
    out: &mut Out,
) -> Tab {
    let mut tab = Tab::new(TabId(app.next_id));
    app.next_id += 1;
    tab.nav.pending = folder;
    if let Some(pane) = app.ws.panes.iter().find(|p| p.id == pane) {
        tools::detect(&mut tab, &pane.terminal, out);
    }
    tab
}

/// Puts `tab` in front. The item area is the pane's, and the screen reports its size only
/// when that changes: the tab that comes draws in the size the tab it replaces had.
fn bring_front(pane: &mut Pane, tab: TabId) {
    let size = pane.active_tab().inter.viewport.size;
    pane.active = tab;
    pane.active_tab_mut().inter.viewport.size = size;
}

/// Spec 04 §6.5. The screen changes at once; the tab that leaves lets its watch go, and the
/// tab that comes opens when that watch has ended: its folder to open, or one reread that
/// makes up for what it missed and arms its watch. A switch made while the previous one is
/// still waiting takes that wait over, so no background tab is left holding a watch.
pub(crate) fn switch_to(app: &mut App, pane: PaneId, tab: TabId, out: &mut Out) {
    let visible = is_visible(&app.ws, pane);
    let focus = pane == app.ws.active;
    let Some(pane) = pane_mut(&mut app.ws, pane) else {
        return;
    };
    if pane.active == tab || !pane.tabs.iter().any(|t| t.id == tab) {
        return;
    }
    let released = leave(pane.active_tab_mut(), out);
    bring_front(pane, tab);
    if visible {
        nav::open_after(pane.active_tab_mut(), released, out);
    }
    if focus {
        out.push(Effect::Ui(UiAction::FocusList(tab)));
    }
}

/// The tab goes off screen: the watch it let go of, or the one it was itself waiting for.
fn leave(tab: &mut Tab, out: &mut Out) -> Option<CancelKey> {
    let waited = tab.nav.awaiting_release.take();
    watch::pause(tab, out).or(waited)
}

/// Spec 04 §6.4: right of the active tab, active at once; the folder is the fixed start
/// folder when that is set, else the one being looked at.
fn new_tab(app: &mut App, target: Target, out: &mut Out) {
    let Some(pane) = app.pane_of(target) else {
        return;
    };
    if let Target::Pane(clicked) = target {
        workspace::activate(&mut app.ws, clicked);
    }
    let Some(shown) = app.ws.panes.iter().find(|p| p.id == pane) else {
        return;
    };
    let active = shown.active_tab();
    let current = active.here().or(active.nav.pending.as_ref());
    let folder = start_folder(&app.settings.value, current, current);
    let at = right_of(shown, shown.active);
    let tab = make_tab(app, pane, folder, out);
    insert_and_show(app, pane, at, tab, out);
}

/// List position right of `tab`; the end when it is not in the pane.
pub(crate) fn right_of(pane: &Pane, tab: TabId) -> usize {
    let at = pane.tabs.iter().position(|t| t.id == tab);
    at.map_or(pane.tabs.len(), |i| i + 1)
}

pub(crate) fn insert_and_show(app: &mut App, pane: PaneId, at: usize, tab: Tab, out: &mut Out) {
    let id = tab.id;
    if let Some(p) = pane_mut(&mut app.ws, pane) {
        let at = at.min(p.tabs.len());
        p.tabs.insert(at, tab);
        switch_to(app, pane, id, out);
    }
}

/// `Ctrl+Tab` and its kin: the neighbour in the active pane, wrapping; nothing with one tab.
fn step_tab(app: &mut App, by: isize, out: &mut Out) {
    let pane = app.ws.active_pane();
    let order = if policy::tab_keys_follow_list_order() {
        tabs_of(&app.ws, pane.id)
    } else {
        drawing_order(&app.ws, pane.id)
    };
    if order.len() < 2 {
        return;
    }
    let at = order.iter().position(|&t| t == pane.active).unwrap_or(0) as isize;
    let next = order[(at + by).rem_euclid(order.len() as isize) as usize];
    let pane = pane.id;
    switch_to(app, pane, next, out);
}

/// Spec 04 §6.6. Only with two tabs or more, and never a pinned one. Returns the watch the
/// closed tab let go, when it was the one on screen.
fn close(app: &mut App, pane_id: PaneId, tab: TabId, out: &mut Out) -> Option<CancelKey> {
    let visible = is_visible(&app.ws, pane_id);
    let pane = pane_mut(&mut app.ws, pane_id)?;
    let at = pane.tabs.iter().position(|t| t.id == tab)?;
    if pane.tabs.len() < 2 || pane.tabs[at].chrome.pinned {
        return None;
    }
    let released = leave(&mut pane.tabs[at], out);
    let was_active = pane.active == tab;
    if was_active {
        let neighbour = if at > 0 { at - 1 } else { 1 };
        bring_front(pane, pane.tabs[neighbour].id);
    }
    let mut closed = pane.tabs.remove(at);
    let folder = closed.here().cloned().or(closed.nav.pending.take());
    nav::dispose(&mut closed, out);
    if was_active && visible {
        nav::open_after(pane.active_tab_mut(), released, out);
    }
    let shown = pane.active;
    if let Some(folder) = folder {
        app.ws.closed.push_back(ClosedTab {
            pane: pane_id,
            index: at,
            folder,
            pinned: closed.chrome.pinned,
            title: closed.chrome.title,
        });
        if app.ws.closed.len() > CLOSED_DEPTH {
            app.ws.closed.pop_front();
        }
    }
    if was_active && pane_id == app.ws.active {
        out.push(Effect::Ui(UiAction::FocusList(shown)));
    }
    released
}

/// Spec 04 §6.10: the most recently closed tab comes back where it was, in its pane if that
/// is on screen and else in the active one, and that pane becomes active.
fn reopen(app: &mut App, out: &mut Out) {
    let Some(record) = app.ws.closed.pop_back() else {
        return;
    };
    let pane = if is_visible(&app.ws, record.pane) {
        record.pane
    } else {
        app.ws.active
    };
    let mut tab = make_tab(app, pane, Some(record.folder), out);
    tab.chrome.pinned = record.pinned;
    tab.chrome.title = record.title;
    insert_and_show(app, pane, record.index, tab, out);
    workspace::activate(&mut app.ws, pane);
}

/// Spec 04 §6.11: only the folder follows; the copy stands right of its original, active in
/// that pane. The workspace's active pane does not move.
fn duplicate(app: &mut App, pane: PaneId, tab: TabId, out: &mut Out) {
    let Some(shown) = app.ws.panes.iter().find(|p| p.id == pane) else {
        return;
    };
    let original = shown.tabs.iter().find(|t| t.id == tab);
    let folder = original.and_then(|t| t.here().cloned().or(t.nav.pending.clone()));
    let at = right_of(shown, tab);
    let copy = make_tab(app, pane, folder, out);
    insert_and_show(app, pane, at, copy, out);
}

/// Spec 04 §6.14: the same tab, with its folder, history and selection, moves right of the
/// receiving pane's active tab and becomes that pane's active tab. A pane never gives away
/// its last tab. Returns the watch the tab let go.
pub(crate) fn send(app: &mut App, tab: TabId, to: PaneId, out: &mut Out) -> Option<CancelKey> {
    let from_id = app.pane_of(Target::Tab(tab))?;
    if from_id == to || !app.ws.panes.iter().any(|p| p.id == to) {
        return None;
    }
    let from_visible = is_visible(&app.ws, from_id);
    let from = pane_mut(&mut app.ws, from_id)?;
    if from.tabs.len() < 2 {
        return None;
    }
    let at = from.tabs.iter().position(|t| t.id == tab)?;
    let released = leave(&mut from.tabs[at], out);
    if from.active == tab {
        let neighbour = if at > 0 { at - 1 } else { 1 };
        bring_front(from, from.tabs[neighbour].id);
        if from_visible {
            nav::open_after(from.active_tab_mut(), released, out);
        }
    }
    let moved = from.tabs.remove(at);
    let into = pane_mut(&mut app.ws, to)?;
    let place = right_of(into, into.active);
    insert_and_show(app, to, place, moved, out);
    released
}

/// Spec 04 §6.12: a drop inside the tab's own strip. `place` is a drawing position; the tab
/// cannot leave its group (pinned or not).
pub fn move_tab(ws: &mut Workspace, tab: TabId, place: usize) {
    let Some(pane) = ws
        .panes
        .iter_mut()
        .find(|p| p.tabs.iter().any(|t| t.id == tab))
    else {
        return;
    };
    let from = pane.tabs.iter().position(|t| t.id == tab).unwrap_or(0);
    let pinned = pane.tabs[from].chrome.pinned;
    let group: Vec<usize> = (0..pane.tabs.len())
        .filter(|&i| pane.tabs[i].chrome.pinned == pinned)
        .collect();
    let start = if pinned {
        0
    } else {
        pane.tabs.len() - group.len()
    };
    let to = group[place.saturating_sub(start).min(group.len() - 1)];
    if to != from {
        let moved = pane.tabs.remove(from);
        pane.tabs.insert(to, moved);
    }
}

/// Spec 04 §6.13: a dragged tab was dropped on a strip. On its own strip it moves to the
/// gap; on another pane's strip that pane takes it, whichever pane is "the other".
pub fn drop_tab(app: &mut App, tab: TabId, onto: PaneId, gap: Option<usize>, out: &mut Out) {
    let Some(from) = app.pane_of(Target::Tab(tab)) else {
        return;
    };
    if from != onto {
        send(app, tab, onto, out);
        return;
    }
    let drawn = drawing_order(&app.ws, from);
    if let (Some(gap), Some(at)) = (gap, drawn.iter().position(|&t| t == tab)) {
        move_tab(&mut app.ws, tab, tabstrip::drop_index(at, gap));
    }
}

/// The strip as drawn: widths in drawing order.
pub(crate) fn strip(pane: &Pane) -> (Vec<usize>, Strip) {
    let pinned: Vec<bool> = pane.tabs.iter().map(|t| t.chrome.pinned).collect();
    let drawn = drawing_indices(&pinned);
    let drawn_pinned: Vec<bool> = drawn.iter().map(|&i| pinned[i]).collect();
    let strip = Strip::new(tabstrip::widths(&drawn_pinned, pane.strip_width));
    (drawn, strip)
}

/// Wheel over the strip (spec 05 휠).
pub fn wheel(ws: &mut Workspace, pane: PaneId, delta: i32) {
    if let Some(pane) = pane_mut(ws, pane) {
        let (_, strip) = strip(pane);
        pane.strip_offset = tabstrip::wheel(&strip, pane.strip_offset, pane.strip_width, delta);
    }
}

/// Spec 04 §6.16: after every step the offset is clamped to what the strip holds, and a
/// tab that has just become active is brought into view, once.
pub(crate) fn arrange_strips(ws: &mut Workspace) {
    for pane in &mut ws.panes {
        if !pane.strip_width.is_finite() {
            continue;
        }
        let (drawn, strip) = strip(pane);
        let newly = (pane.strip_revealed != Some(pane.active))
            .then(|| drawn.iter().position(|&i| pane.tabs[i].id == pane.active))
            .flatten();
        pane.strip_offset = tabstrip::arrange(&strip, pane.strip_offset, pane.strip_width, newly);
        pane.strip_revealed = Some(pane.active);
    }
}
