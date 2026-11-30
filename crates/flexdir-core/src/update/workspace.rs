//! Panes: split, MRU, other-pane commands, column widths, splitters. Spec 03 §24, 04 §1-§2.
use crate::command::Command;
use crate::layout;
use crate::msg::{Axis, Target};
use crate::persist::{DEFAULT_COLUMNS, MAX_PANES};
use crate::policy;
use crate::state::{App, Pane, PaneId, Tab, TabId, Workspace, LOCATION_WIDTH};
use crate::update::{nav, tools, tree, watch, Out};

/// Spec 03 §24: a Details column is never narrower or wider than this; NaN is the minimum.
const COLUMN_MIN: f64 = 48.0;
const COLUMN_MAX: f64 = 800.0;

pub fn command(app: &mut App, cmd: Command, target: Target, out: &mut Out) {
    match cmd {
        Command::NextPane => next_pane(&mut app.ws),
        Command::OpenOther => open_other(&mut app.ws, out),
        Command::SetSplit(n) => set_split(app, i32::from(n), out),
        Command::SplitOnce => {
            if app.ws.visible < MAX_PANES {
                set_split(app, i32::from(app.ws.visible) + 1, out);
            }
        }
        Command::ClosePane => close_pane(app, target, out),
        _ => {}
    }
}

/// Spec 04 §2.1, §2.3: a visible pane becomes active and moves to the end of the MRU list. A
/// folded or unknown pane, or the active one, changes nothing. No selection is touched.
pub(crate) fn activate(ws: &mut Workspace, pane: PaneId) {
    if ws.active == pane || !ws.visible_panes().iter().any(|p| p.id == pane) {
        return;
    }
    ws.active = pane;
    ws.mru.retain(|&id| id != pane);
    ws.mru.push(pane);
}

/// Spec 04 §2.2: the next pane in screen order, wrapping; nothing in a single split.
fn next_pane(ws: &mut Workspace) {
    let visible = ws.visible_panes();
    if visible.len() < 2 {
        return;
    }
    let at = visible.iter().position(|p| p.id == ws.active).unwrap_or(0);
    let next = visible[(at + 1) % visible.len()].id;
    activate(ws, next);
}

/// Spec 04 §2.4: the active tab goes to the folder the other pane's active tab shows, with
/// history. A tab that only holds a folder to open later counts as showing none.
fn open_other(ws: &mut Workspace, out: &mut Out) {
    let Some(to) = ws.other_pane().and_then(|p| p.active_tab().here().cloned()) else {
        return;
    };
    let active = ws.active;
    if let Some(pane) = ws.panes.iter_mut().find(|p| p.id == active) {
        nav::navigate(pane.active_tab_mut(), to, out);
    }
}

/// A pane that never existed (spec 04 §1.3): one tab, the active pane's hidden policy and
/// terminal, default column widths, and the active tab's folder to open once the pane is on
/// screen. It goes to the front of the MRU list, the oldest place.
pub(crate) fn new_pane(app: &mut App, out: &mut Out) {
    let (pane_id, tab_id) = (PaneId(app.next_id), TabId(app.next_id + 1));
    app.next_id += 2;
    let from = app.ws.active_pane();
    let shown = from.active_tab();
    let mut tab = Tab::new(tab_id);
    tab.nav.pending = shown.here().cloned().or(shown.nav.pending.clone());
    tools::detect(&mut tab, &from.terminal, out);
    let pane = Pane {
        id: pane_id,
        tabs: vec![tab],
        active: tab_id,
        columns: DEFAULT_COLUMNS,
        location_width: LOCATION_WIDTH,
        show_hidden: from.show_hidden,
        terminal: from.terminal.clone(),
        strip_offset: 0.0,
        strip_revealed: None,
        strip_width: f32::INFINITY,
        toolbar_width: f32::INFINITY,
    };
    app.ws.panes.push(pane);
    app.ws.mru.insert(0, pane_id);
}

/// Spec 04 §1.4 접기: the pane leaves the screen alive. An activation of its tab that was
/// still waiting is dropped and the tab's watch is let go.
fn fold(pane: &mut Pane, out: &mut Out) {
    let tab = pane.active_tab_mut();
    tab.nav.awaiting_release = None;
    watch::pause(tab, out);
}

/// Spec 04 §1.2. Shrinking folds panes, it does not close them; growing brings folded ones
/// back before making new ones.
pub(crate) fn set_split(app: &mut App, requested: i32, out: &mut Out) {
    let count = layout::split_count(requested);
    let before = app.ws.visible;
    if count == before {
        return;
    }
    while app.ws.panes.len() < usize::from(count) {
        new_pane(app, out);
    }
    let ws = &mut app.ws;
    for pane in &mut ws.panes[usize::from(count.min(before))..usize::from(before)] {
        fold(pane, out);
    }
    ws.visible = count;
    for pane in &mut ws.panes[usize::from(before.min(count))..usize::from(count)] {
        nav::activate(pane.active_tab_mut(), out);
    }
    if !ws.visible_panes().iter().any(|p| p.id == ws.active) {
        let visible = ws.visible_panes();
        let recent = ws
            .mru
            .iter()
            .rev()
            .find(|&&id| visible.iter().any(|p| p.id == id));
        ws.active = recent.copied().unwrap_or(visible[0].id);
        let active = ws.active;
        ws.mru.retain(|&id| id != active);
        ws.mru.push(active);
    }
}

/// Spec 04 §1.5: the preset always folds the last slot, so the target trades places with
/// the last visible pane first. Nothing in a single split or for a pane not on screen.
fn close_pane(app: &mut App, target: Target, out: &mut Out) {
    let ws = &mut app.ws;
    if ws.visible <= 1 {
        return;
    }
    let last = usize::from(ws.visible) - 1;
    let Some(pane) = app.pane_of(target) else {
        return;
    };
    let ws = &mut app.ws;
    let Some(at) = ws.visible_panes().iter().position(|p| p.id == pane) else {
        return;
    };
    ws.panes.swap(at, last);
    set_split(app, last as i32, out);
}

fn clamp_column(width: f64) -> f64 {
    if (COLUMN_MIN..=COLUMN_MAX).contains(&width) {
        width
    } else if width > COLUMN_MAX {
        COLUMN_MAX
    } else {
        COLUMN_MIN
    }
}

/// Spec 03 §24, 04 §6.3: the width belongs to the pane, so every tab of it draws the same.
/// Columns 0-3 are the saved four; 4 is the results tab's location column.
pub fn set_column(ws: &mut Workspace, pane: PaneId, column: u8, width: f64) {
    let Some(pane) = ws.panes.iter_mut().find(|p| p.id == pane) else {
        return;
    };
    let slot = match column {
        LOCATION_COLUMN => Some(&mut pane.location_width),
        _ => pane.columns.get_mut(usize::from(column)),
    };
    if let Some(slot) = slot {
        *slot = clamp_column(width);
    }
}

pub const LOCATION_COLUMN: u8 = 4;

/// A restored pane's widths, each clamped like a dragged one.
pub(crate) fn clamp_columns(columns: [f64; 4]) -> [f64; 4] {
    columns.map(clamp_column)
}

/// Double click on a column edge: fit to what was measured, or leave the width alone when
/// nothing measurable was.
pub fn autofit_column(ws: &mut Workspace, pane: PaneId, column: u8, measured: &[f32]) {
    if let Some(width) = layout::autofit_width(measured) {
        set_column(ws, pane, column, f64::from(width));
    }
}

/// Spec 04 §1.7: a drag of a splitter between panes ended, with the sizes measured on its
/// two sides. Only that splitter's axis moves.
pub fn splitter_drag_end(app: &mut App, axis: Axis, before: f32, after: f32) {
    let ratio = layout::clamp_ratio(layout::splitter_ratio(before, after));
    match axis {
        Axis::Columns => app.ws.col_ratio = ratio,
        Axis::Rows => app.ws.row_ratio = ratio,
    }
    if !app.tree.visible && policy::pane_splitter_drag_measures_hidden_tree() {
        tree::set_width(&mut app.tree, 0.0);
    }
}
