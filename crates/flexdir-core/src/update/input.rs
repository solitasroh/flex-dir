//! Keys, the item-area mouse, type-ahead, focus moves and what they do to the selection, the
//! address box going in and out of editing. Spec 03 §8-§11, 05 키보드 맵·마우스 동작·포커스
//! 규칙, the drag-start test of 05 드래그앤드롭.
use std::time::Duration;

use crate::command::{self, Command, Extend, Mods, Zone};
use crate::effect::{Effect, UiAction};
use crate::msg::{Button, Input, PointerEv, Target, TimerId};
use crate::policy;
use crate::state::{App, Content, Deferred, LastDown, Press, Tab, TabId};
use crate::text::{self, Name, WStr};
use crate::update::{
    commands, files, io, lifecycle, listing, nav, search, settings, tabs, tree, workspace, Env, Out,
};
use crate::view;
use crate::viewmode::{self, Move, Point, Slot};

pub fn handle(app: &mut App, input: Input, env: &Env, out: &mut Out) {
    match input {
        Input::Key {
            zone,
            in_pane,
            chord,
            text,
        } => {
            let target = in_pane.map_or(Target::Active, Target::Pane);
            match command::route_from(zone, in_pane.is_some(), chord) {
                Some((Zone::Window, cmd)) => commands::run(app, cmd, Target::Active, env, out),
                Some((_, cmd)) => commands::run(app, cmd, target, env, out),
                None if zone == Zone::List => {
                    if let (Some(c), Some(tab)) =
                        (text.filter(|c| !c.is_control()), app.tab_mut(target))
                    {
                        type_ahead(tab, c, env);
                    }
                }
                None => {}
            }
        }
        Input::Pointer { tab, ev } => pointer(app, tab, ev, env, out),
        Input::NavButton { pane, forward } => {
            if let Some(pane) = pane {
                workspace::activate(&mut app.ws, pane);
            }
            let cmd = if forward {
                Command::GoForward
            } else {
                Command::GoBack
            };
            commands::run(app, cmd, Target::Active, env, out);
        }
        Input::Viewport { tab, viewport } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                listing::set_viewport(tab, viewport);
            }
        }
        Input::AddressEdit { tab, text } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                tab.nav.address_edit = text;
            }
        }
        Input::AddressSubmit { tab, text } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                nav::submit_address(tab, &text, out);
            }
        }
        Input::SearchEdit { tab, text } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                search::edit(tab, text);
            }
        }
        Input::SearchSubmit { tab } => search::submit(app, tab, env, out),
        Input::SearchEscape { tab } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                search::escape(tab, env, out);
            }
        }
        Input::SearchRegex { on, .. } => app.search_regex = on,
        Input::AddressBlur { tab } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                tab.nav.address_editing = false;
            }
        }
        Input::RenameCommit { tab, text } => files::commit_rename(app, tab, &text, out),
        Input::RenameFocusLost { tab } => {
            if let Some((tab, _)) = io::tab_mut(app, tab) {
                files::abandon_rename(tab);
            }
        }
        Input::FilesDropped { paths, at, effect } => files::drop(app, paths, at, effect, env, out),
        Input::OpenMenu { menu, target, at } => out.push(Effect::Ui(UiAction::ShowMenu {
            menu: view::menu(app, menu, target),
            at,
        })),
        Input::ToolbarWidth { pane, width } => {
            if let Some(pane) = app.ws.panes.iter_mut().find(|p| p.id == pane) {
                pane.toolbar_width = width;
            }
        }
        Input::TabStripWidth { pane, width } => {
            if let Some(pane) = app.ws.panes.iter_mut().find(|p| p.id == pane) {
                pane.strip_width = width;
            }
        }
        Input::TitleCommit { tab, text } => tabs::commit_title(app, tab, &text),
        Input::FavLabelCommit { node, text } => tree::commit_label(app, node, &text, out),
        Input::ColumnDrag {
            pane,
            column,
            width,
        } => workspace::set_column(&mut app.ws, pane, column, f64::from(width)),
        Input::ColumnAutofit {
            pane,
            column,
            measured,
        } => workspace::autofit_column(&mut app.ws, pane, column, &measured),
        Input::SplitterDragEnd {
            axis,
            before,
            after,
        } => workspace::splitter_drag_end(app, axis, before, after),
        Input::TreeWidth(width) => tree::set_width(&mut app.tree, width),
        Input::TreeExpand { node, expanded } => tree::set_expanded(app, node, expanded, out),
        Input::TreeSelect(node) => tree::select(app, node, out),
        Input::TabStripWheel { pane, delta } => tabs::wheel(&mut app.ws, pane, delta),
        Input::TabDrop { tab, onto, gap } => tabs::drop_tab(app, tab, onto, gap, out),
        Input::SettingText { key, text } => settings::text(app, key, text, out),
        Input::SettingPick { key, value } => settings::pick(app, key, value, out),
        Input::SettingCheck { key, checked } => settings::check(app, key, checked, out),
        Input::WindowPlacement {
            x,
            y,
            w,
            h,
            maximized,
            minimized,
        } => lifecycle::placement_changed(app, (x, y, w, h), maximized, minimized),
        Input::DisplayScale { scale } => {
            if scale.is_finite() && scale > 0.0 {
                app.window.scale = scale;
            }
        }
    }
}

// ---- address box (spec 05 3-3, 포커스 규칙) ----

/// `Ctrl+L`, `Alt+D`, a click on the breadcrumb's empty space. The box gets focus with all of
/// its text selected; the text is what was last typed or the path the last open wrote.
pub fn edit_address(tab: &mut Tab, out: &mut Out) {
    tab.nav.address_editing = true;
    out.push(Effect::Ui(UiAction::FocusAddress {
        tab: tab.id,
        select_all: true,
    }));
}

/// Esc in the address box.
pub fn end_address_edit(tab: &mut Tab) {
    tab.nav.address_editing = false;
    if policy::address_escape_restores_path() {
        if let Some(folder) = &tab.nav.folder {
            tab.nav.address_edit = folder.display().to_display();
        }
    }
}

// ---- focus and selection (spec 03 §8-§9) ----

/// Indices of the entries the arrow keys can land on, in screen order: grouped Details leaves
/// out the collapsed groups (spec 03 §9.1-1).
fn navigable(content: &Content) -> Vec<usize> {
    match &content.slots_cache {
        Some(grouped) => grouped
            .slots
            .iter()
            .filter_map(|s| match *s {
                Slot::Entry(i) => Some(i),
                Slot::Header(_) => None,
            })
            .collect(),
        None => (0..content.entries.len()).collect(),
    }
}

/// The entries every other list operation sees, in screen order.
fn reachable(content: &Content) -> Vec<usize> {
    if policy::only_arrow_moves_skip_collapsed_groups() {
        (0..content.entries.len()).collect()
    } else {
        navigable(content)
    }
}

fn index_of(content: &Content, name: &Name) -> Option<usize> {
    content.entries.iter().position(|e| e.name == *name)
}

/// Spec 03 §9.1 steps 3-5.
pub fn move_focus(tab: &mut Tab, mv: Move, extend: Extend, env: &Env) {
    let order = navigable(&tab.content);
    let entries = &tab.content.entries;
    let from = tab
        .inter
        .focus
        .as_ref()
        .and_then(|f| order.iter().position(|&i| entries[i].name == *f));
    let grid = listing::grid(&tab.content, &tab.inter.viewport);
    let Some(to) = viewmode::step(&grid, &tab.inter.viewport, order.len(), from, mv) else {
        return;
    };
    let name = entries[order[to]].name.clone();
    match extend {
        Extend::FocusOnly => {}
        Extend::Move => {
            tab.inter.selection.select_single(&name);
        }
        Extend::Range => {
            let names: Vec<&Name> = order.iter().map(|&i| &entries[i].name).collect();
            tab.inter.selection.select_range(&name, names);
        }
    }
    set_focus(tab, name);
    nav::refresh_status(tab, env.culture);
}

/// Ctrl+Space (spec 03 §9.3).
pub fn toggle_focused(tab: &mut Tab, env: &Env) {
    let Some(focus) = tab.inter.focus.clone() else {
        return;
    };
    if reachable(&tab.content)
        .iter()
        .any(|&i| tab.content.entries[i].name == focus)
    {
        tab.inter.selection.toggle(&focus);
        nav::refresh_status(tab, env.culture);
    }
}

/// Enter (spec 03 §9.3): the focused item is opened if it is in the list.
pub fn open_focused(app: &mut App, target: Target, out: &mut Out) {
    let Some(tab) = app.tab(target) else {
        return;
    };
    let found = tab
        .inter
        .focus
        .as_ref()
        .and_then(|f| index_of(&tab.content, f))
        .filter(|i| reachable(&tab.content).contains(i));
    if let Some(i) = found {
        let id = tab.id;
        files::activate(app, id, i, out);
    }
}

/// Ctrl+A (spec 03 §9.3): the focus stays.
pub fn select_all(tab: &mut Tab, env: &Env) {
    if tab.content.entries.is_empty() {
        return;
    }
    let entries = &tab.content.entries;
    let names = reachable(&tab.content)
        .into_iter()
        .map(|i| entries[i].name.clone());
    tab.inter.selection.replace(names);
    nav::refresh_status(tab, env.culture);
}

fn set_focus(tab: &mut Tab, name: Name) {
    tab.inter.focus = Some(name);
    reveal(tab);
}

/// The slot that draws entry `name`; `None` when it is not listed or its group is collapsed.
fn slot_of(content: &Content, name: &Name) -> Option<usize> {
    let i = index_of(content, name)?;
    match &content.slots_cache {
        Some(grouped) => grouped.slots.iter().position(|s| *s == Slot::Entry(i)),
        None => Some(i),
    }
}

/// Spec 05 포커스 따라 스크롤: the rename target, else the focus, is scrolled into view. One
/// not drawn yet is remembered and tried again when the list changes, and only then: a
/// scroll on every update would undo the user's own scrolling.
pub(crate) fn reveal(tab: &mut Tab) {
    let Some(name) = tab
        .inter
        .renaming
        .clone()
        .or_else(|| tab.inter.focus.clone())
    else {
        tab.inter.reveal_pending = None;
        return;
    };
    match slot_of(&tab.content, &name) {
        Some(slot) => {
            let grid = listing::grid(&tab.content, &tab.inter.viewport);
            tab.inter.viewport.offset = viewmode::reveal(&grid, &tab.inter.viewport, slot);
            tab.inter.reveal_pending = None;
        }
        None => tab.inter.reveal_pending = Some(name),
    }
}

/// The list changed under a name that could not be shown before.
pub(crate) fn retry_reveal(tab: &mut Tab) {
    if tab.inter.reveal_pending.is_some() {
        reveal(tab);
    }
}

// ---- type-ahead (spec 03 §10) ----

/// More than this since the last character starts a new search.
const TYPE_AHEAD_RESET_MS: u64 = 1_000;

fn starts_with_ignore_case(name: &Name, prefix: &[u16]) -> bool {
    let prefix = Name::new(WStr::from_units(prefix));
    name.folded().units().starts_with(prefix.folded().units())
}

/// First entry from `start`, wrapping once, whose name starts with `prefix`.
fn find_by_prefix(
    content: &Content,
    order: &[usize],
    prefix: &[u16],
    start: usize,
) -> Option<usize> {
    (0..order.len())
        .map(|k| order[(start + k) % order.len()])
        .find(|&i| starts_with_ignore_case(&content.entries[i].leaf, prefix))
}

pub fn type_ahead(tab: &mut Tab, c: char, env: &Env) {
    let order = reachable(&tab.content);
    if order.is_empty() {
        return;
    }
    let mut buf = [0u16; 2];
    let typed: &[u16] = c.encode_utf16(&mut buf);
    let ta = &mut tab.inter.typeahead;
    let starts_over = ta
        .last_ms
        .is_none_or(|last| env.mono_ms.saturating_sub(last) > TYPE_AHEAD_RESET_MS);
    // A repeated character, compared as C# does: `ToUpperInvariant` on both.
    let tail = &ta.prefix[ta.prefix.len().saturating_sub(typed.len())..];
    let repeats = !starts_over && !ta.prefix.is_empty() && text::upper(tail) == text::upper(typed);
    ta.last_ms = Some(env.mono_ms);
    if starts_over {
        ta.prefix.clear();
    }
    ta.prefix.extend_from_slice(typed);

    let entries = &tab.content.entries;
    let current = tab
        .inter
        .focus
        .as_ref()
        .and_then(|f| order.iter().position(|&i| entries[i].name == *f));
    let after = current.map_or(0, |p| p + 1);
    let start = if starts_over {
        after
    } else {
        current.unwrap_or(0)
    };
    let mut found = find_by_prefix(&tab.content, &order, &tab.inter.typeahead.prefix, start);
    if found.is_none() && repeats {
        tab.inter.typeahead.prefix = typed.to_vec();
        found = find_by_prefix(&tab.content, &order, typed, after);
    }
    if let Some(i) = found {
        let name = tab.content.entries[i].name.clone();
        tab.inter.selection.select_single(&name);
        set_focus(tab, name);
        nav::refresh_status(tab, env.culture);
    }
}

// ---- the item-area mouse (spec 05 마우스 동작, 03 §11) ----

/// What a viewport point of the item area is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    /// Not the item area: the point lies beyond the viewport.
    Outside,
    Empty,
    Entry(usize),
    Header {
        slot: usize,
        index: usize,
    },
}

pub(crate) fn hit(tab: &Tab, at: Point) -> Hit {
    let vp = &tab.inter.viewport;
    if !(at.x >= 0.0 && at.y >= 0.0 && at.x < vp.size.0 && at.y < vp.size.1) {
        return Hit::Outside;
    }
    let grid = listing::grid(&tab.content, vp);
    let content = Point {
        x: at.x + vp.offset.0,
        y: at.y + vp.offset.1,
    };
    match (viewmode::hit_test(&grid, content), &tab.content.slots_cache) {
        (None, _) => Hit::Empty,
        (Some(slot), None) => Hit::Entry(slot),
        (Some(slot), Some(grouped)) => match grouped.slots[slot] {
            Slot::Entry(i) => Hit::Entry(i),
            Slot::Header(index) => Hit::Header { slot, index },
        },
    }
}

/// The entry a slot draws; `None` for a group header.
fn entry_of(content: &Content, slot: usize) -> Option<usize> {
    match &content.slots_cache {
        None => Some(slot),
        Some(grouped) => match grouped.slots[slot] {
            Slot::Entry(i) => Some(i),
            Slot::Header(_) => None,
        },
    }
}

/// The system's drag distances (`SM_CXDRAG`, `SM_CYDRAG`) are device pixels; pointer
/// positions are logical. This is the distance in the positions' unit, as `Env` and the
/// bridge take it: divided by the display scale (spec 05 선택 사각형).
pub fn logical_drag_threshold(pixels: (i32, i32), scale: f32) -> (f32, f32) {
    (pixels.0 as f32 / scale, pixels.1 as f32 / scale)
}

/// Spec 05 드래그앤드롭: the press point is left once the move exceeds the system drag
/// distance on either axis; exactly the distance is not yet a drag. The marquee uses it too.
/// `threshold` is in the unit of the two points.
pub fn past_drag_threshold(from: Point, to: Point, threshold: (f32, f32)) -> bool {
    (to.x - from.x).abs() > threshold.0 || (to.y - from.y).abs() > threshold.1
}

/// Click kind by modifiers (spec 05 수정키 판정표): Shift wins over Ctrl; an unknown
/// modifier is a plain click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickKind {
    Select,
    Toggle,
    Range,
}

pub fn click_kind(mods: Mods) -> ClickKind {
    if mods.shift {
        ClickKind::Range
    } else if mods.ctrl {
        ClickKind::Toggle
    } else {
        ClickKind::Select
    }
}

/// Spec 05 미루기 판정표: a plain first click on a selected item waits for the release, so a
/// multi-selection can be dragged.
pub fn defers_selection(mods: Mods, clicks: u32, was_selected: bool) -> bool {
    click_kind(mods) == ClickKind::Select && clicks == 1 && was_selected
}

/// Spec 05 재클릭 이름 변경 판정표.
pub fn is_rename_gesture(mods: Mods, clicks: u32, was_sole: bool, had_focus: bool) -> bool {
    mods == Mods::default() && clicks == 1 && was_sole && had_focus
}

/// The new marquee selection (spec 03 §11.2): Shift adds the hit items to the original,
/// Ctrl toggles them in it, nothing else takes the hit items alone.
pub fn marquee_selection(original: &[Name], hits: &[Name], mods: Mods) -> Vec<Name> {
    if mods.shift {
        let mut out = original.to_vec();
        out.extend(hits.iter().filter(|h| !original.contains(h)).cloned());
        out
    } else if mods.ctrl {
        let mut out: Vec<Name> = original
            .iter()
            .filter(|o| !hits.contains(o))
            .cloned()
            .collect();
        out.extend(hits.iter().filter(|h| !original.contains(h)).cloned());
        out
    } else {
        hits.to_vec()
    }
}

/// The deferred click and the re-click rename wait, app-wide: one mouse.
fn cancel_pending_click(app: &mut App) {
    app.pointer.deferred = None;
    app.pointer.rename = None;
}

/// Spec 05: WPF counts a press as the next click of a run within the system double-click
/// time; the double-click rectangle is taken as the drag distance, which `Env` carries.
fn click_count(app: &mut App, tab: TabId, at: Point, env: &Env) -> u32 {
    let count = match &app.pointer.last_down {
        Some(last)
            if last.tab == tab
                && env.mono_ms.saturating_sub(last.t_ms) < u64::from(env.double_click_ms)
                && !past_drag_threshold(last.at, at, env.drag_threshold) =>
        {
            last.count + 1
        }
        _ => 1,
    };
    app.pointer.last_down = Some(LastDown {
        tab,
        at,
        t_ms: env.mono_ms,
        count,
    });
    count
}

fn pointer(app: &mut App, id: TabId, ev: PointerEv, env: &Env, out: &mut Out) {
    if app.tab(Target::Tab(id)).is_none() {
        return;
    }
    match ev {
        PointerEv::Down {
            at,
            button: Button::Left,
            mods,
            list_had_focus,
        } => left_down(app, id, at, mods, list_had_focus, env, out),
        PointerEv::Up {
            at,
            button: Button::Left,
            mods,
            ..
        } => left_up(app, id, at, mods, env, out),
        PointerEv::Up {
            at,
            button: Button::Right,
            screen,
            ..
        } => right_up(app, id, at, screen, env, out),
        PointerEv::Move {
            at,
            left_down,
            mods,
        } => moved(app, id, at, left_down, mods, env, out),
        PointerEv::CaptureLost => {
            if matches!(app.pointer.press, Press::Marquee { tab, .. } if tab == id) {
                app.pointer.press = Press::Idle;
            }
        }
        PointerEv::Down { .. } | PointerEv::Up { .. } => {}
    }
}

fn left_down(
    app: &mut App,
    id: TabId,
    at: Point,
    mods: Mods,
    had_focus: bool,
    env: &Env,
    out: &mut Out,
) {
    let Some(tab) = app.tab(Target::Tab(id)) else {
        return;
    };
    let hit = hit(tab, at);
    if hit == Hit::Outside {
        return;
    }
    let clicks = click_count(app, id, at, env);
    if let Hit::Header { slot, .. } = hit {
        // The header's own button folds the group; the list leaves selection and focus alone.
        if clicks == 2 {
            cancel_pending_click(app);
        }
        app.pointer.press = Press::Header { tab: id, slot };
        return;
    }
    let Some(tab) = app.tab(Target::Tab(id)) else {
        return;
    };
    let item = match hit {
        Hit::Entry(i) => Some((i, tab.content.entries[i].name.clone())),
        _ => None,
    };
    let selection = &tab.inter.selection;
    let was_selected = item.as_ref().is_some_and(|(_, n)| selection.contains(n));
    let was_sole = was_selected && selection.len() == 1;
    let original: Vec<Name> = selection.names().cloned().collect();

    cancel_pending_click(app);
    if !had_focus {
        out.push(Effect::Ui(UiAction::FocusList(id)));
    }
    let Some((i, name)) = item else {
        app.pointer.press = Press::Marquee {
            tab: id,
            origin: at,
            original,
            drawn: None,
        };
        background_click(app, id, env);
        if clicks == 2 {
            cancel_pending_click(app);
        }
        return;
    };
    app.pointer.press = Press::Item { tab: id, at };
    if defers_selection(mods, clicks, was_selected) {
        app.pointer.deferred = Some(Deferred {
            tab: id,
            name,
            was_sole,
            had_focus,
        });
    } else {
        click_item(app, id, i, click_kind(mods), env);
    }
    // The second press of a double click is a press first, then the open (spec 05 더블클릭).
    if clicks == 2 {
        cancel_pending_click(app);
        if mods == Mods::default() {
            files::activate(app, id, i, out);
        }
    }
}

/// Spec 03 §11.1 빈 곳 클릭: the pane is asked to become active and the selection empties;
/// the focus stays.
fn background_click(app: &mut App, id: TabId, env: &Env) {
    request_active(app, id);
    if let Some(tab) = app.tab_mut(Target::Tab(id)) {
        if tab.inter.selection.clear() {
            nav::refresh_status(tab, env.culture);
        }
    }
}

/// Spec 03 §11.1: a click on an item of an inactive pane selects and activates in one go.
fn click_item(app: &mut App, id: TabId, i: usize, kind: ClickKind, env: &Env) {
    request_active(app, id);
    let Some(tab) = app.tab_mut(Target::Tab(id)) else {
        return;
    };
    let name = tab.content.entries[i].name.clone();
    set_focus(tab, name.clone());
    match kind {
        ClickKind::Select => {
            tab.inter.selection.select_single(&name);
        }
        ClickKind::Toggle => {
            tab.inter.selection.toggle(&name);
        }
        ClickKind::Range => {
            let entries = &tab.content.entries;
            let order: Vec<&Name> = reachable(&tab.content)
                .into_iter()
                .map(|i| &entries[i].name)
                .collect();
            tab.inter.selection.select_range(&name, order);
        }
    }
    nav::refresh_status(tab, env.culture);
}

fn request_active(app: &mut App, id: TabId) {
    if let Some(pane) = app.pane_of(Target::Tab(id)) {
        workspace::activate(&mut app.ws, pane);
    }
}

fn left_up(app: &mut App, id: TabId, at: Point, mods: Mods, env: &Env, out: &mut Out) {
    match std::mem::replace(&mut app.pointer.press, Press::Idle) {
        // A marquee that showed takes the release.
        Press::Marquee {
            tab,
            drawn: Some(_),
            ..
        } if tab == id => return,
        Press::Header { tab, slot } if tab == id => {
            if let Some(tab) = app.tab_mut(Target::Tab(id)) {
                if let Hit::Header { slot: s, index } = hit(tab, at) {
                    if s == slot {
                        toggle_header(tab, index, env, out);
                    }
                }
            }
        }
        _ => {}
    }
    let deferred = app.pointer.deferred.take_if(|d| d.tab == id);
    let Some(d) = deferred else {
        return;
    };
    let index = app
        .tab(Target::Tab(id))
        .and_then(|tab| index_of(&tab.content, &d.name));
    if let Some(i) = index {
        click_item(app, id, i, ClickKind::Select, env);
    }
    if is_rename_gesture(mods, 1, d.was_sole, d.had_focus) {
        app.pointer.seq += 1;
        let seq = app.pointer.seq;
        app.pointer.rename = Some((id, seq));
        out.push(Effect::Timer {
            id: TimerId::RenameClick(id, seq),
            after: Duration::from_millis(u64::from(env.double_click_ms)),
        });
    }
}

fn toggle_header(tab: &mut Tab, index: usize, env: &Env, out: &mut Out) {
    let label = tab
        .content
        .slots_cache
        .as_ref()
        .map(|g| g.headers[index].label.clone());
    if let Some(label) = label {
        listing::toggle_group(tab, &label, env, out);
    }
}

/// The wait after a re-click is over: the rename starts, unless a later press superseded it
/// or the selection is no longer that one item.
pub fn on_rename_click_timer(app: &mut App, tab: TabId, seq: u32, env: &Env, out: &mut Out) {
    if app.pointer.rename == Some((tab, seq)) {
        app.pointer.rename = None;
        commands::run(app, Command::BeginRename, Target::Tab(tab), env, out);
    }
}

/// Spec 05 목록 — 오른쪽 버튼 뗌: the menu opens on release. A right click outside the
/// selection selects that item first; inside it the whole selection is the target.
fn right_up(app: &mut App, id: TabId, at: Point, screen: (i32, i32), env: &Env, out: &mut Out) {
    let Some(tab) = app.tab(Target::Tab(id)) else {
        return;
    };
    let hit = hit(tab, at);
    let unselected = match hit {
        Hit::Outside | Hit::Header { .. } => return,
        Hit::Entry(i) => (!tab.inter.selection.contains(&tab.content.entries[i].name)).then_some(i),
        Hit::Empty => None,
    };
    out.push(Effect::Ui(UiAction::FocusList(id)));
    match (hit, unselected) {
        (Hit::Entry(_), Some(i)) => click_item(app, id, i, ClickKind::Select, env),
        (Hit::Empty, _) => background_click(app, id, env),
        _ => {}
    }
    files::context_menu(app, id, screen, out);
}

fn moved(
    app: &mut App,
    id: TabId,
    at: Point,
    left_down: bool,
    mods: Mods,
    env: &Env,
    out: &mut Out,
) {
    match &mut app.pointer.press {
        Press::Marquee { tab, .. } if *tab == id && !left_down => {
            app.pointer.press = Press::Idle;
        }
        Press::Marquee {
            tab,
            origin,
            original,
            drawn,
        } if *tab == id => {
            let starting = drawn.is_none();
            if starting && !past_drag_threshold(*origin, at, env.drag_threshold) {
                return;
            }
            let rect = viewmode::marquee_rect(*origin, at);
            *drawn = Some(rect);
            let original = original.clone();
            if starting {
                cancel_pending_click(app);
            }
            marquee_moved(app, id, &original, rect, mods, env);
        }
        Press::Item { tab, at: from } if *tab == id => {
            let from = *from;
            if left_down
                && past_drag_threshold(from, at, env.drag_threshold)
                && files::drag_out(app, id, out)
            {
                cancel_pending_click(app);
                app.pointer.press = Press::DraggingOut;
            }
        }
        _ => {}
    }
}

/// Spec 03 §11.2: the items on screen the marquee touches, combined with the selection the
/// marquee started from. The focus does not move.
fn marquee_moved(
    app: &mut App,
    id: TabId,
    original: &[Name],
    rect: viewmode::Rect,
    mods: Mods,
    env: &Env,
) {
    let Some(tab) = app.tab_mut(Target::Tab(id)) else {
        return;
    };
    let grid = listing::grid(&tab.content, &tab.inter.viewport);
    let hits: Vec<Name> = viewmode::slots_in(&grid, &tab.inter.viewport, rect)
        .into_iter()
        .filter_map(|slot| entry_of(&tab.content, slot))
        .map(|i| tab.content.entries[i].name.clone())
        .collect();
    let chosen = marquee_selection(original, &hits, mods);
    if tab.inter.selection.replace(chosen) {
        nav::refresh_status(tab, env.culture);
    }
}
