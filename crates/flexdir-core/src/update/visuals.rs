//! Thumbnail and icon request scheduling over the visible window. Spec 03 §17.
//!
//! What is asked and what is not is decided here; how many run at once is the executor's
//! (four, shared by icons and thumbnails).
use std::collections::HashSet;
use std::sync::Arc;

use crate::effect::{Job, Owner, Reply, Slot};
use crate::item::{entry_location, Entry};
use crate::state::{App, FollowUp, IconState, Tab, ThumbKey, ThumbState};
use crate::text::{Name, WStr};
use crate::update::{io, listing, Out};
use crate::viewmode::{self, Slot as Drawn};

pub(crate) type IconKey = (WStr, bool, u32);

fn thumb_key(e: &Entry) -> ThumbKey {
    ThumbKey {
        name: e.name.clone(),
        size: e.size,
        modified: e.modified.map(|t| t.0),
    }
}

pub(crate) fn icon_key(e: &Entry, px: u32) -> IconKey {
    (e.ext.raw().clone(), e.is_dir(), px)
}

/// The entries drawn now, in screen order.
fn visible_rows(tab: &Tab) -> Vec<Arc<Entry>> {
    let grid = listing::grid(&tab.content, &tab.inter.viewport);
    let window = viewmode::visible_window(&grid, &tab.inter.viewport);
    let entry = |slot: usize| match &tab.content.slots_cache {
        None => tab.content.entries.get(slot),
        Some(grouped) => match grouped.slots.get(slot) {
            Some(Drawn::Entry(i)) => tab.content.entries.get(*i),
            _ => None,
        },
    };
    window.filter_map(entry).cloned().collect()
}

/// Run after every step: a tab on screen whose drawn rows changed (scroll, view mode, list
/// update) starts a new generation of requests.
pub(crate) fn refresh(app: &mut App, out: &mut Out) {
    let mut icons: Vec<IconKey> = Vec::new();
    let visible = app.ws.visible_panes().len();
    for pane in &mut app.ws.panes[..visible] {
        let tab = pane.active_tab_mut();
        // What is drawn can only have changed with the list, the scroll position or size,
        // the view mode, or a group folding; most steps touch none of them.
        let slots = tab.content.slots_cache.as_ref().map(|g| g.slots.len());
        let drawn_from = (
            tab.content.rev,
            tab.inter.viewport,
            tab.content.view.mode,
            slots,
        );
        if tab.nav.folder.is_none() || tab.visuals.drawn_from == Some(drawn_from) {
            continue;
        }
        tab.visuals.drawn_from = Some(drawn_from);
        let rows = visible_rows(tab);
        let px = viewmode::spec(tab.content.view.mode).icon_px;
        let keys: Vec<ThumbKey> = rows.iter().map(|e| thumb_key(e)).collect();
        if keys == tab.visuals.visible && px == tab.visuals.px {
            continue;
        }
        icons.extend(rows.iter().map(|e| icon_key(e, px)));
        reschedule(tab, &rows, keys, px, out);
    }
    for key in icons {
        ask_icon(app, key, out);
    }
}

/// Spec 03 §17.2. Requests still running are cancelled with their generation, also those
/// of rows that stay: a cancelled request is no verdict, so the new generation asks again.
/// A row that left gives its picture back and keeps its verdict.
fn reschedule(tab: &mut Tab, rows: &[Arc<Entry>], keys: Vec<ThumbKey>, px: u32, out: &mut Out) {
    let visuals = &mut tab.visuals;
    out.cancel(tab.id, Slot::Visuals, visuals.gen);
    visuals.gen += 1;
    visuals.px = px;
    let staying: HashSet<&ThumbKey> = keys.iter().collect();
    visuals
        .thumbs
        .retain(|_, state| !matches!(state, ThumbState::Asked));
    for (key, state) in &mut visuals.thumbs {
        if !staying.contains(key) {
            *state = ThumbState::Done(None);
        }
    }
    let folder = tab.nav.folder.clone();
    for (entry, key) in rows.iter().zip(&keys) {
        if visuals.thumbs.contains_key(key) {
            continue;
        }
        // Folders have no thumbnail, and touching a cloud placeholder or an offline file
        // starts a download: their verdict is "none" without asking.
        let at = folder.as_ref().and_then(|f| entry_location(f, entry));
        match at.filter(|_| !entry.is_dir() && !entry.content_risky()) {
            Some(at) => {
                visuals.thumbs.insert(key.clone(), ThumbState::Asked);
                out.io(
                    tab.id,
                    Slot::Visuals,
                    visuals.gen,
                    Job::Thumbnail { at, px },
                );
            }
            None => {
                visuals.thumbs.insert(key.clone(), ThumbState::Done(None));
            }
        }
    }
    visuals.visible = keys;
}

/// One request per (extension, folder or file, size), however many rows share it. A request
/// in flight counts, and so does a failure: neither is asked for again. Icons belong to no
/// folder and no scroll position cancels them.
fn ask_icon(app: &mut App, key: IconKey, out: &mut Out) {
    if app.icons.contains_key(&key) {
        return;
    }
    app.icons.insert(key.clone(), IconState::Pending);
    let (ext, dir, px) = key.clone();
    let job = Job::TypeIcon { ext, dir, px };
    let then = FollowUp::Icon(key);
    io::ask(app, Owner::Workspace, Slot::Visuals, None, then, job, out);
}

pub fn on_icon(app: &mut App, key: IconKey, body: Reply) {
    let icon = match body {
        Reply::Image(icon) => icon,
        _ => None,
    };
    app.icons.insert(key, IconState::Done(icon));
}

/// A thumbnail of the current generation: a picture or none, either way a verdict.
pub fn on_reply(tab: &mut Tab, body: Reply) {
    let Reply::Thumbnail { at, image } = body else {
        return;
    };
    let name = Name::new(at.name());
    let visuals = &mut tab.visuals;
    let asked = visuals.visible.iter().find(|k| k.name == name);
    if let Some(state) = asked.and_then(|k| visuals.thumbs.get_mut(k)) {
        if matches!(state, ThumbState::Asked) {
            *state = ThumbState::Done(image);
        }
    }
}
