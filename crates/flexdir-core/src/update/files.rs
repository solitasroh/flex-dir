//! Copy/cut/paste/delete, rename, new folder, drop, item activation, the context menu: which
//! job each asks for, and what its reply leaves in the tab. Spec 03 §12-§16, 05 드래그앤드롭.
//!
//! Nothing here edits the list: the watch brings what a file operation did (spec 03 §14).
//! Every failure becomes the tab's status line, and the status itself is left alone.
use crate::command::{self, Command, Mods};
use crate::effect::{
    CancelKey, Effect, Failure, FileOp, IoRequest, Job, Owner, Reply, Slot, UiAction,
};
use crate::error;
use crate::item::entry_location;
use crate::location::Location;
use crate::msg::{DropEffect, DropPoint, Target};
use crate::policy;
use crate::state::{App, FollowUp, Pending, Scope, Tab, TabId};
use crate::text::{Name, WStr};
use crate::update::{input, io, nav, tree, Env, Out};
use crate::viewmode::Point;

/// What a new folder is asked to be called; the executor makes it unique (`새 폴더 (2)`).
pub const NEW_FOLDER_NAME: &str = "새 폴더";

/// The shell menu's own rows, numbered from 0 (spec 03 §16).
const MENU_ITEMS: &[&str] = &["즐겨찾기에 추가"];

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
    let key = CancelKey {
        owner: Owner::Tab(tab),
        slot,
        gen: app.next_op,
    };
    app.next_op += 1;
    let busy = busy.map(|cmd| (command::scope(app, cmd, Target::Tab(tab)), cmd));
    if let Some(running) = busy {
        app.busy.insert(running);
    }
    app.inflight.insert(key, Pending { busy, then });
    out.push(Effect::Io(IoRequest { key, job }));
}

/// Spec 03 §14 공통: the selection walked in screen order; a selected name no longer listed
/// is left out.
fn selected_in_screen_order(tab: &Tab) -> Vec<Location> {
    let Some(folder) = &tab.nav.folder else {
        return Vec::new();
    };
    tab.content
        .entries
        .iter()
        .filter(|e| tab.inter.selection.contains(&e.name))
        .filter_map(|e| entry_location(folder, e))
        .collect()
}

/// Every selected name under the folder: listed ones in screen order, then the rest.
fn all_selected(tab: &Tab, folder: &Location) -> Vec<Location> {
    let listed = tab
        .content
        .entries
        .iter()
        .filter(|e| tab.inter.selection.contains(&e.name))
        .map(|e| &e.name);
    let unlisted = tab
        .inter
        .selection
        .names()
        .filter(|n| !tab.content.entries.iter().any(|e| e.name == **n));
    listed
        .chain(unlisted)
        .filter_map(|n| folder.child_of_listing(n))
        .collect()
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

/// Delete: to the recycle bin; there is no permanent delete.
pub fn delete(app: &mut App, target: Target, out: &mut Out) {
    let Some(tab) = app.tab(target) else {
        return;
    };
    let items = selected_in_screen_order(tab);
    if !items.is_empty() {
        let id = tab.id;
        let job = Job::FileOp(FileOp::Recycle(items));
        send(
            app,
            id,
            Slot::FileOp,
            Some(Command::Delete),
            FollowUp::None,
            job,
            out,
        );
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
    if moving && src.nav.folder.as_ref() == Some(&dest) {
        return;
    }
    let sources = selected_in_screen_order(src);
    if sources.is_empty() {
        return;
    }
    let id = src.id;
    let op = if moving {
        FileOp::Move { sources, dest }
    } else {
        FileOp::Copy { sources, dest }
    };
    send(
        app,
        id,
        Slot::FileOp,
        Some(cmd),
        FollowUp::None,
        Job::FileOp(op),
        out,
    );
}

/// Double click or Enter on an item (spec 03 §15): a folder opens in this tab, with history;
/// a file goes to its associated program.
pub fn activate(app: &mut App, id: TabId, index: usize, out: &mut Out) {
    let Some(tab) = app.tab_mut(Target::Tab(id)) else {
        return;
    };
    let entry = tab.content.entries[index].clone();
    let Some(at) = tab
        .nav
        .folder
        .as_ref()
        .and_then(|f| entry_location(f, &entry))
    else {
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
    let Some(folder) = tab.nav.folder.clone() else {
        return;
    };
    let targets = all_selected(tab, &folder);
    let names = targets.iter().map(|l| l.name()).collect();
    let pins = if targets.is_empty() {
        vec![folder.clone()]
    } else {
        targets
    };
    let job = Job::ShellMenu {
        folder,
        names,
        screen,
        app_items: MENU_ITEMS.iter().map(|s| s.to_string()).collect(),
    };
    send(
        app,
        id,
        Slot::ShellMenu,
        None,
        FollowUp::Pin(pins),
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
    let Some(folder) = &tab.nav.folder else {
        return false;
    };
    let paths = all_selected(tab, folder);
    if paths.is_empty() {
        return false;
    }
    out.push(Effect::Ui(UiAction::DragOut { paths }));
    true
}

/// Spec 05 파일 드롭·즐겨찾기로 끌어 놓기: the effect a file drop shows while it is dragged
/// over `at` with these keys held (read from the drag's own key state). Copy is the default,
/// unlike Explorer; Alt means nothing.
pub fn drop_effect(at: &DropPoint, mods: Mods) -> DropEffect {
    match at {
        DropPoint::Item { .. } if mods.alt => DropEffect::None,
        DropPoint::Item { .. } if mods.shift => DropEffect::Move,
        DropPoint::Item { .. } => DropEffect::Copy,
        DropPoint::Tree => DropEffect::Link,
        DropPoint::TabStrip(_) | DropPoint::Nowhere => DropEffect::None,
    }
}

/// The folder a drop lands in (spec 05 파일 드롭): a folder item under the point, else the
/// folder the pane shows; nothing for a pane that has none.
fn drop_target(tab: &Tab, at: Point) -> Option<Location> {
    let folder = tab.nav.folder.as_ref()?;
    match input::hit(tab, at) {
        input::Hit::Entry(i) if tab.content.entries[i].is_dir() => {
            entry_location(folder, &tab.content.entries[i])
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
        DropPoint::Tree => tree::add_favorites(app, paths, env, out),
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
    let Some(folder) = tab.nav.folder.clone() else {
        return;
    };
    let Some(name) = tab.inter.renaming.take() else {
        return;
    };
    input::reveal(tab);
    let units: Vec<u16> = text.encode_utf16().collect();
    if text.trim().is_empty() || Name::new(WStr::from_units(&units)) == name {
        return;
    }
    if let Err(e) = folder.child(&units) {
        tab.chrome.message = Some(error::name_error(e, text));
        return;
    }
    let Some(item) = folder.child_of_listing(&name) else {
        return;
    };
    let job = Job::FileOp(FileOp::Rename {
        item,
        new_name: units,
    });
    send(app, id, Slot::FileOp, None, FollowUp::None, job, out);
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
pub fn on_reply(app: &mut App, key: CancelKey, body: Reply, env: &Env, out: &mut Out) {
    let Some(pending) = app.inflight.remove(&key) else {
        return;
    };
    if let Some(running) = pending.busy {
        app.busy.remove(&running);
    }
    let Owner::Tab(id) = key.owner else {
        return;
    };
    match (body, pending.then) {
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
            paste_into(app, id, pending.busy, paths, cut, dest, out)
        }
        (Reply::MenuChoice(Some(0)), FollowUp::Pin(pins)) => {
            let paths = pins.iter().map(|l| l.display().units().to_vec()).collect();
            tree::add_favorites(app, paths, env, out);
        }
        _ => {}
    }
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
