//! Copy/cut/paste/delete, rename, new folder, drop, item activation, the context menu: which
//! job each asks for, and what its reply leaves in the tab. Spec 03 §12-§16, 05 드래그앤드롭.
//!
//! Nothing here edits the list: the watch brings what a file operation did (spec 03 §14).
//! Every failure becomes the tab's status line, and the status itself is left alone.
use crate::command::{self, Command, Mods};
use crate::effect::{CancelKey, Effect, Failure, FileOp, Job, Owner, Reply, Slot, UiAction};
use crate::error;
use crate::location::Location;
use crate::msg::{DropEffect, DropPoint, Target};
use crate::policy;
use crate::state::{App, FollowUp, Recheck, Scope, Tab, TabId};
use crate::text::{Name, WStr};
use crate::update::{input, io, nav, search, tabs, tree, Env, Out};
use crate::viewmode::Point;

/// What a new folder is asked to be called; the executor makes it unique (`새 폴더 (2)`).
pub const NEW_FOLDER_NAME: &str = "새 폴더";

/// The shell menu's own rows, numbered from 0 (spec 03 §16).
const MENU_ITEMS: &[&str] = &["즐겨찾기에 추가"];
/// On top of those for one results row (spec 07 §6.3).
const REVEAL_ITEM: &str = "들어 있는 폴더 열기";

/// Every request here gets its own key, so its reply finds what it owes.
fn send(
    app: &mut App,
    tab: TabId,
    slot: Slot,
    busy: Option<Command>,
    then: FollowUp,
    job: Job,
    out: &mut Out,
) {
    let busy = busy.map(|cmd| (command::scope(app, cmd, Target::Tab(tab)), cmd));
    io::ask(app, Owner::Tab(tab), slot, busy, then, job, out);
}

/// Spec 03 §14 공통: the selection walked in screen order; a selected name no longer listed
/// is left out.
fn selected_in_screen_order(tab: &Tab) -> Vec<Location> {
    tab.content
        .entries
        .iter()
        .filter(|e| tab.inter.selection.contains(&e.name))
        .filter_map(|e| tab.content.path(&e.name))
        .collect()
}

/// What a results tab looks for once an operation on these rows ends; nothing for a folder
/// tab, whose watch reports it (spec 07 §5.8).
fn recheck(tab: &Tab, rows: Vec<Recheck>) -> FollowUp {
    if tab.results.is_some() {
        FollowUp::Recheck(rows)
    } else {
        FollowUp::None
    }
}

/// The selected rows in screen order, as `recheck` takes them.
fn selected_rows(tab: &Tab) -> Vec<Recheck> {
    let rows = tab.content.entries.iter();
    rows.filter(|e| tab.inter.selection.contains(&e.name))
        .map(|e| Recheck {
            row: e.name.clone(),
            renamed: None,
        })
        .collect()
}

/// Spec 03 §16: every selected name under the rows' folder, also one no longer listed, in
/// the selection's own order.
fn all_selected(tab: &Tab) -> Vec<Location> {
    let names = tab.inter.selection.names();
    names.filter_map(|n| tab.content.path(n)).collect()
}

/// Ctrl+C / Ctrl+X: the clipboard gets the items as copy or cut. Nothing selected by the time
/// it runs is nothing to do.
pub fn to_clipboard(app: &mut App, target: Target, cut: bool, out: &mut Out) {
    let Some(tab) = app.tab(target) else {
        return;
    };
    let paths = selected_in_screen_order(tab);
    if !paths.is_empty() {
        let id = tab.id;
        send(
            app,
            id,
            Slot::FileOp,
            None,
            FollowUp::None,
            Job::ClipboardSet { paths, cut },
            out,
        );
    }
}

/// Ctrl+V: the clipboard is asked, the items then go to the folder current now.
pub fn paste(app: &mut App, target: Target, out: &mut Out) {
    let Some(tab) = app.tab(target) else {
        return;
    };
    if let Some(folder) = tab.nav.folder.clone() {
        let id = tab.id;
        let then = FollowUp::PasteInto(folder);
        send(
            app,
            id,
            Slot::FileOp,
            Some(Command::Paste),
            then,
            Job::ClipboardGet,
            out,
        );
    }
}

/// Delete: to the recycle bin. Shift+Delete (`for_good`, E-10): past it, after the shell asks.
pub fn delete(app: &mut App, target: Target, for_good: bool, out: &mut Out) {
    let Some(tab) = app.tab(target) else {
        return;
    };
    let items = selected_in_screen_order(tab);
    if !items.is_empty() {
        let id = tab.id;
        let then = recheck(tab, selected_rows(tab));
        let (op, cmd) = if for_good {
            (FileOp::Delete(items), Command::DeleteForGood)
        } else {
            (FileOp::Recycle(items), Command::Delete)
        };
        send(app, id, Slot::FileOp, Some(cmd), then, Job::FileOp(op), out);
    }
}

/// Ctrl+Shift+N (spec 03 §13). The rename starts on the name the folder was created with.
pub fn new_folder(app: &mut App, target: Target, out: &mut Out) {
    let Some(tab) = app.tab(target) else {
        return;
    };
    if let Some(parent) = tab.nav.folder.clone() {
        let id = tab.id;
        let name = NEW_FOLDER_NAME.encode_utf16().collect();
        let job = Job::FileOp(FileOp::NewFolder { parent, name });
        send(
            app,
            id,
            Slot::FileOp,
            Some(Command::NewFolder),
            FollowUp::None,
            job,
            out,
        );
    }
}

/// Ctrl+Alt+C / Ctrl+Alt+M (spec 04 §2.4, 03 §14): the active tab's selection to the other
/// pane's current folder. A copy into the same folder is a shell copy; a move there is
/// nothing.
pub fn to_other_pane(app: &mut App, cmd: Command, out: &mut Out) {
    let Some(dest) = app
        .ws
        .other_pane()
        .and_then(|p| p.active_tab().nav.folder.clone())
    else {
        return;
    };
    let src = app.ws.active_pane().active_tab();
    let moving = cmd == Command::MoveToOther;
    if moving && src.content.folder() == Some(&dest) {
        return;
    }
    let sources = selected_in_screen_order(src);
    if sources.is_empty() {
        return;
    }
    let id = src.id;
    let then = if moving {
        recheck(src, selected_rows(src))
    } else {
        FollowUp::None
    };
    let op = if moving {
        FileOp::Move { sources, dest }
    } else {
        FileOp::Copy { sources, dest }
    };
    send(app, id, Slot::FileOp, Some(cmd), then, Job::FileOp(op), out);
}

/// Double click or Enter on an item (spec 03 §15): a folder opens in this tab, with history;
/// a file goes to its associated program.
pub fn activate(app: &mut App, id: TabId, index: usize, out: &mut Out) {
    let Some(tab) = app.tab_mut(Target::Tab(id)) else {
        return;
    };
    let entry = tab.content.entries[index].clone();
    let Some(at) = tab.content.path(&entry.name) else {
        return;
    };
    if entry.is_dir() {
        nav::navigate(tab, at, out);
    } else {
        let busy = Some(Command::OpenFocused);
        send(
            app,
            id,
            Slot::FileOp,
            busy,
            FollowUp::None,
            Job::Activate(at),
            out,
        );
    }
}

/// Spec 03 §16: the shell menu for the selection, or the folder's background menu when the
/// selection is empty, with the app's own row on top.
pub fn context_menu(app: &mut App, id: TabId, screen: (i32, i32), out: &mut Out) {
    let Some(tab) = app.tab(Target::Tab(id)) else {
        return;
    };
    let targets = all_selected(tab);
    // The selection is of the rows, named by their keys where those are relative to; with
    // none the menu is the folder's own.
    let of = if targets.is_empty() {
        tab.here()
    } else {
        tab.content.base()
    };
    let Some(folder) = of.cloned() else {
        return;
    };
    let keys = tab.inter.selection.names();
    let names = keys
        .filter(|n| tab.content.path(n).is_some())
        .map(|n| n.raw().clone())
        .collect();
    let reveal = match &targets[..] {
        [one] if tab.results.is_some() => Some(one.clone()),
        _ => None,
    };
    let pins = if targets.is_empty() {
        vec![folder.clone()]
    } else {
        targets
    };
    let rows = reveal
        .iter()
        .map(|_| REVEAL_ITEM)
        .chain(MENU_ITEMS.iter().copied());
    let job = Job::ShellMenu {
        folder,
        names,
        screen,
        app_items: rows.map(str::to_string).collect(),
    };
    send(
        app,
        id,
        Slot::ShellMenu,
        None,
        FollowUp::Menu { pins, reveal },
        job,
        out,
    );
}

/// Spec 05 파일 드래그: what a drag out of the list carries, the selection's display paths.
/// `false` when there is nothing to drag (no folder, nothing selected).
pub fn drag_out(app: &mut App, id: TabId, out: &mut Out) -> bool {
    let Some(tab) = app.tab(Target::Tab(id)) else {
        return false;
    };
    let paths = all_selected(tab);
    if paths.is_empty() {
        return false;
    }
    out.push(Effect::Ui(UiAction::DragOut { paths }));
    true
}

/// Spec 05 파일 드롭·즐겨찾기로 끌어 놓기 (E-9): the effect a file drop shows while `sources`
/// are dragged over `at` with these keys held (read from the drag's own key state). Shift
/// moves, Ctrl copies, Alt means nothing. With no key it is Explorer's rule: a move when every
/// source is on the volume of `dest`, the folder the pane under the point shows, else a copy.
pub fn drop_effect(
    at: &DropPoint,
    mods: Mods,
    sources: &[Vec<u16>],
    dest: Option<&Location>,
) -> DropEffect {
    match at {
        DropPoint::Item { .. } if mods.alt => DropEffect::None,
        DropPoint::Item { .. } if mods.shift => DropEffect::Move,
        DropPoint::Item { .. } if mods.ctrl => DropEffect::Copy,
        DropPoint::Item { .. } if dest.is_some_and(|d| on_volume_of(sources, d)) => {
            DropEffect::Move
        }
        DropPoint::Item { .. } => DropEffect::Copy,
        DropPoint::Tree => DropEffect::Link,
        DropPoint::TabStrip(_) | DropPoint::Nowhere => DropEffect::None,
    }
}

/// Whether every path parses and is on the drive or share `dest` is on.
fn on_volume_of(sources: &[Vec<u16>], dest: &Location) -> bool {
    let wanted = volume(dest);
    !sources.is_empty()
        && sources.iter().all(|p| {
            Location::parse(p)
                .ok()
                .is_some_and(|at| volume(&at) == wanted)
        })
}

/// The drive (`c:`) or the share (`\\server\share`) a location is on, in lower case.
fn volume(at: &Location) -> String {
    let shown = at.display().to_display().to_lowercase();
    match shown.strip_prefix(r"\\") {
        Some(unc) => unc.split('\\').take(2).collect::<Vec<_>>().join(r"\"),
        None => shown.split('\\').next().unwrap_or_default().to_string(),
    }
}

/// The folder a drop lands in (spec 05 파일 드롭): a folder item under the point, else the
/// folder the pane shows; nothing for a pane that has none.
fn drop_target(tab: &Tab, at: Point) -> Option<Location> {
    let folder = tab.nav.folder.as_ref()?;
    match input::hit(tab, at) {
        input::Hit::Entry(i) if tab.content.entries[i].is_dir() => {
            tab.content.path(&tab.content.entries[i].name)
        }
        _ => Some(folder.clone()),
    }
}

/// Spec 03 §14.1. Unreadable paths are skipped, and so is a drop in place (onto itself or its
/// own folder), copy or move: a nudge of the hand starts a drag that lands where it began.
fn drop_sources(paths: &[Vec<u16>], dest: &Location) -> Vec<Location> {
    paths
        .iter()
        .filter_map(|p| Location::parse(p).ok())
        .filter(|l| l != dest && l.parent().as_ref() != Some(dest))
        .collect()
}

/// The drop returns at once; the operation runs as a job (the dragging app waits for us).
pub fn drop(
    app: &mut App,
    paths: Vec<Vec<u16>>,
    at: DropPoint,
    effect: DropEffect,
    env: &Env,
    out: &mut Out,
) {
    match at {
        DropPoint::Item { tab, at } => {
            let moving = match effect {
                DropEffect::Copy => false,
                DropEffect::Move => true,
                DropEffect::Link | DropEffect::None => return,
            };
            let Some(dest) = app.tab(Target::Tab(tab)).and_then(|t| drop_target(t, at)) else {
                return;
            };
            let sources = drop_sources(&paths, &dest);
            if sources.is_empty() {
                return;
            }
            let op = if moving {
                FileOp::Move { sources, dest }
            } else {
                FileOp::Copy { sources, dest }
            };
            send(
                app,
                tab,
                Slot::FileOp,
                None,
                FollowUp::None,
                Job::FileOp(op),
                out,
            );
        }
        DropPoint::Tree => tree::add_favorites(app, paths, None, env, out),
        DropPoint::TabStrip(_) | DropPoint::Nowhere => {}
    }
}

// ---- rename (spec 03 §12) ----

/// F2 or the re-click wait: exactly one item selected, checked again now.
pub fn begin_rename(tab: &mut Tab, out: &mut Out) {
    if tab.inter.selection.len() != 1 {
        return;
    }
    tab.inter.renaming = tab.inter.selection.names().next().cloned();
    input::reveal(tab);
    out.push(Effect::Ui(UiAction::FocusRenameEditor(tab.id)));
}

/// Esc in the editor: the rename ends and focus goes back to the list.
pub fn cancel_rename(tab: &mut Tab, out: &mut Out) {
    abandon_rename(tab);
    out.push(Effect::Ui(UiAction::FocusList(tab.id)));
}

/// The editor lost focus: the rename ends; focus is already elsewhere.
pub fn abandon_rename(tab: &mut Tab) {
    if tab.inter.renaming.take().is_some() {
        input::reveal(tab);
    }
}

/// Spec 05 포커스 규칙 이름 편집기 초기 선택 범위, in UTF-16 units: a folder whole, a file up
/// to its last dot unless that dot is the first unit.
pub fn rename_selection(name: &[u16], is_dir: bool) -> (usize, usize) {
    (0, crate::item::name_without_extension(name, is_dir).len())
}

/// Spec 03 §12.4. The editor closes whatever the outcome; a rejected name says why on the
/// status line without making it an error status. The list is not edited: the watch reports
/// the rename and the selection follows it there.
pub fn commit_rename(app: &mut App, id: TabId, text: &str, out: &mut Out) {
    let Some(tab) = app.tab_mut(Target::Tab(id)) else {
        return;
    };
    out.push(Effect::Ui(UiAction::FocusList(id)));
    let Some(name) = tab.inter.renaming.take() else {
        return;
    };
    input::reveal(tab);
    let units: Vec<u16> = text.encode_utf16().collect();
    // A row not listed yet (a folder just made) is named by its key.
    let row = tab.content.entries.iter().find(|e| e.name == name);
    let unchanged = Name::new(WStr::from_units(&units)) == *row.map_or(&name, |e| &e.leaf);
    if text.trim().is_empty() || unchanged {
        return;
    }
    if let Some(Err(e)) = tab.content.sibling(&name, &units) {
        tab.chrome.message = Some(error::name_error(e, text));
        return;
    }
    let Some(item) = tab.content.path(&name) else {
        return;
    };
    let then = recheck(
        tab,
        vec![Recheck {
            row: name,
            renamed: Some(units.clone()),
        }],
    );
    let job = Job::FileOp(FileOp::Rename {
        item,
        new_name: units,
    });
    send(app, id, Slot::FileOp, None, then, job, out);
}

// ---- replies ----

fn failure_text(f: &Failure) -> String {
    match f {
        Failure::Location { kind, at, .. } => error::describe(*kind, at),
        Failure::Other(detail) => error::operation_failed(detail),
    }
}

/// The last (or only) reply of a request sent from here. A closed tab takes nothing; what it
/// kept disabled is released all the same.
pub fn on_reply(
    app: &mut App,
    key: CancelKey,
    body: Reply,
    then: FollowUp,
    busy: Option<(Scope, Command)>,
    env: &Env,
    out: &mut Out,
) {
    let Owner::Tab(id) = key.owner else {
        return;
    };
    match (body, then) {
        // Whatever the shell did, cancelled or in part, the look shows what is left.
        (Reply::End(result), FollowUp::Recheck(rows)) => {
            let Some((tab, _)) = io::tab_mut(app, id) else {
                return;
            };
            if let Err(f) = &result {
                tab.chrome.message = Some(failure_text(f));
            }
            let paths = search::recheck_paths(tab, &rows);
            let job = Job::Exist(paths);
            send(
                app,
                id,
                Slot::FileOp,
                None,
                FollowUp::Rechecked(rows),
                job,
                out,
            );
        }
        (Reply::Bools(found), FollowUp::Rechecked(rows)) => {
            if let Some((tab, _)) = io::tab_mut(app, id) {
                search::on_rechecked(tab, &rows, &found, env);
            }
        }
        (Reply::End(Err(f)), _) => {
            if let Some((tab, _)) = io::tab_mut(app, id) {
                tab.chrome.message = Some(failure_text(&f));
            }
        }
        (Reply::Created(at), _) => {
            if let Some((tab, _)) = io::tab_mut(app, id) {
                tab.inter.renaming = Some(Name::new(at.name()));
                input::reveal(tab);
                out.push(Effect::Ui(UiAction::FocusRenameEditor(id)));
            }
        }
        (Reply::Paste { paths, cut }, FollowUp::PasteInto(dest)) => {
            paste_into(app, id, busy, paths, cut, dest, out)
        }
        (
            Reply::MenuChoice(Some(0)),
            FollowUp::Menu {
                reveal: Some(at), ..
            },
        ) => open_containing(app, id, &at, out),
        (Reply::MenuChoice(Some(row)), FollowUp::Menu { pins, reveal })
            if row == usize::from(reveal.is_some()) =>
        {
            let paths = pins.iter().map(|l| l.display().units().to_vec()).collect();
            tree::add_favorites(app, paths, None, env, out);
        }
        _ => {}
    }
}

/// Spec 07 §6.3: the item's folder in a new tab right of the results, the item selected
/// there once it is listed.
fn open_containing(app: &mut App, id: TabId, item: &Location, out: &mut Out) {
    let Some(parent) = item.parent() else {
        return;
    };
    let Some(pane) = app
        .ws
        .panes
        .iter()
        .find(|p| p.tabs.iter().any(|t| t.id == id))
    else {
        return;
    };
    let (pane, at) = (pane.id, tabs::right_of(pane, id));
    let mut tab = tabs::make_tab(app, pane, Some(parent), out);
    tab.nav.select_after = Some(Name::new(item.name()));
    tabs::insert_and_show(app, pane, at, tab, out);
}

fn paste_into(
    app: &mut App,
    id: TabId,
    busy: Option<(Scope, Command)>,
    paths: Vec<Location>,
    cut: bool,
    dest: Location,
    out: &mut Out,
) {
    let in_place = cut && !policy::paste_of_cut_into_its_own_folder_runs();
    let sources: Vec<Location> = paths
        .into_iter()
        .filter(|p| !(in_place && p.parent().as_ref() == Some(&dest)))
        .collect();
    if sources.is_empty() {
        return;
    }
    let op = if cut {
        FileOp::Move { sources, dest }
    } else {
        FileOp::Copy { sources, dest }
    };
    let cmd = busy.map(|(_, cmd)| cmd);
    send(
        app,
        id,
        Slot::FileOp,
        cmd,
        FollowUp::None,
        Job::FileOp(op),
        out,
    );
}
