//! Thumbnail and icon request scheduling over the visible window. Spec 03 §17.
//!
//! What is asked and what is not is decided here, and that a row's type icon is in before
//! its thumbnail is asked for; how many run at once is the executor's (four, shared by icons
//! and thumbnails).
use std::collections::HashSet;
use std::sync::Arc;

use crate::effect::{Job, Owner, Reply, Slot};
use crate::item::Entry;
use crate::state::{App, FollowUp, HeldThumbs, IconState, Tab, ThumbKey, ThumbState};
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
/// update) starts a new generation of requests. Icons are asked for first; the thumbnails
/// follow at once only when every icon they wait for is in already.
pub(crate) fn refresh(app: &mut App, out: &mut Out) {
    let mut icons: Vec<IconKey> = Vec::new();
    let scale = app.window.scale;
    let visible = app.ws.visible_panes().len();
    for pane in &mut app.ws.panes[..visible] {
        let tab = pane.active_tab_mut();
        // What is drawn can only have changed with the list, the scroll position or size,
        // the view mode, a group folding, or the screen's scale; most steps touch none.
        let slots = tab.content.slots_cache.as_ref().map(|g| g.slots.len());
        let px = viewmode::picture_px(tab.content.view.mode, scale);
        let drawn_from = (
            tab.content.rev,
            tab.inter.viewport,
            tab.content.view.mode,
            slots,
            px,
        );
        if tab.nav.folder.is_none() || tab.visuals.drawn_from == Some(drawn_from) {
            continue;
        }
        tab.visuals.drawn_from = Some(drawn_from);
        let rows = visible_rows(tab);
        let keys: Vec<ThumbKey> = rows.iter().map(|e| thumb_key(e)).collect();
        if keys == tab.visuals.visible && px == tab.visuals.px {
            continue;
        }
        let shown: Vec<IconKey> = rows.iter().map(|e| icon_key(e, px)).collect();
        icons.extend(shown.iter().cloned());
        reschedule(tab, &rows, keys, shown, px, out);
    }
    if icons.is_empty() {
        return;
    }
    for key in icons {
        ask_icon(app, key, out);
    }
    ask_held(app, out);
}

/// Asks for the thumbnails that were waiting, in every tab whose icons are all in.
fn ask_held(app: &mut App, out: &mut Out) {
    let icons = &app.icons;
    let is_in = |key: &IconKey| matches!(icons.get(key), Some(IconState::Done(_)));
    for tab in app.ws.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
        let visuals = &mut tab.visuals;
        if let Some(held) = visuals.held.take_if(|held| held.icons.iter().all(is_in)) {
            for at in held.at {
                let job = Job::Thumbnail { at, px: visuals.px };
                out.io(tab.id, Slot::Visuals, visuals.gen, job);
            }
        }
    }
}

/// Spec 03 §17.2. Requests still running are cancelled with their generation, also those
/// of rows that stay: a cancelled request is no verdict, so the new generation asks again.
/// A row that left gives its picture back and keeps its verdict. The thumbnails to ask for
/// are held until the icons the rows show are in.
fn reschedule(
    tab: &mut Tab,
    rows: &[Arc<Entry>],
    keys: Vec<ThumbKey>,
    icons: Vec<IconKey>,
    px: u32,
    out: &mut Out,
) {
    let (visuals, content) = (&mut tab.visuals, &tab.content);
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
    let mut ask = Vec::new();
    for (entry, key) in rows.iter().zip(&keys) {
        if visuals.thumbs.contains_key(key) {
            continue;
        }
        // Folders have no thumbnail, and touching a cloud placeholder or an offline file
        // starts a download: their verdict is "none" without asking.
        let at = content.path(&entry.name);
        match at.filter(|_| !entry.is_dir() && !entry.content_risky()) {
            Some(at) => {
                visuals.thumbs.insert(key.clone(), ThumbState::Asked);
                ask.push(at);
            }
            None => {
                visuals.thumbs.insert(key.clone(), ThumbState::Done(None));
            }
        }
    }
    visuals.visible = keys;
    visuals.held = Some(HeldThumbs { icons, at: ask });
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

pub fn on_icon(app: &mut App, key: IconKey, body: Reply, out: &mut Out) {
    let icon = match body {
        Reply::Image(icon) => icon,
        _ => None,
    };
    app.icons.insert(key, IconState::Done(icon));
    ask_held(app, out);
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
