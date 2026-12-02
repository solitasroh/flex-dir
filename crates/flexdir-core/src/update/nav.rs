//! Opening a folder and following it to the end: ways to open, the order of one open,
//! progressive fill, completion, failure and the NotFound climb, the status line.
//! Spec 01 §10, 03 §2, §18, §19, §27.
use std::sync::Arc;
use std::time::Duration;

use crate::effect::{CancelKey, Failure, Job, Reply, Slot};
use crate::error::{self, ErrorKind};
use crate::git::{self, GitCount, GitHead, GitMarks, GitShown, GitStatus};
use crate::history::Visit;
use crate::item::{format, Culture, Entry};
use crate::location::{Location, ParseError, Segment};
use crate::persist::{iso_local, perf_line, FolderView, PerfPoint};
use crate::policy;
use crate::selection::Selection;
use crate::state::{
    Content, Gen, GitWork, KnownFolders, Nav, OpenPhase, OpenReason, Opener, Status, Tab, TabId,
    Workspace, FIRST_TAB,
};
use crate::update::listing::{self, Labels};
use crate::update::{input, io, search, watch, Env, Out};

/// Request size of a known-folder menu icon: the 16 px cell is 24 device pixels at 150%, so
/// a 16 px original would blur (spec 03 §21).
const KNOWN_FOLDER_ICON_PX: u32 = 32;

/// U+00B7 and U+2014 with spaces, as everywhere on the status line (spec 01 §0.2).
const THROTTLED_TAIL: &str = " \u{00B7} 자동 갱신이 느려졌습니다 \u{2014} 새로 고침(F5)";

impl Nav {
    /// Starts a new generation. Bumping it and cancelling what the previous one started are
    /// one act, so no path can make results stale and leave their work running.
    pub(crate) fn issue(&mut self, tab: TabId, out: &mut Out) -> u32 {
        let previous = self.gen.0;
        for slot in [
            Slot::Enumerate,
            Slot::Watch,
            Slot::ViewState,
            Slot::Stat,
            Slot::Compute,
            Slot::Git,
            Slot::GitWatch,
        ] {
            out.cancel(tab, slot, previous);
        }
        self.git_work = GitWork::default();
        self.gen = Gen(previous + 1);
        self.awaiting_release = None;
        self.opened_by = None;
        self.gen.0
    }
}

/// Opens `to` and records it in the history (spec 03 §2.1). A results screen is kept for
/// going back to it (spec 07 §6.1).
pub fn navigate(tab: &mut Tab, to: Location, out: &mut Out) {
    search::leave(tab, out);
    tab.nav.history.navigate(Visit::Folder(to.clone()));
    begin_open(tab, to, OpenReason::Navigate, out);
}

pub fn go_back(tab: &mut Tab, env: &Env, out: &mut Out) {
    if let Some(to) = tab.nav.history.back().cloned() {
        revisit(tab, to, env, out);
    }
}

pub fn go_forward(tab: &mut Tab, env: &Env, out: &mut Out) {
    if let Some(to) = tab.nav.history.forward().cloned() {
        revisit(tab, to, env, out);
    }
}

fn revisit(tab: &mut Tab, to: Visit, env: &Env, out: &mut Out) {
    match to {
        Visit::Folder(at) => {
            search::leave(tab, out);
            begin_open(tab, at, OpenReason::History, out);
        }
        Visit::Results => search::restore(tab, env, out),
    }
}

/// From results, the start folder (spec 07 §5.7).
pub fn go_up(tab: &mut Tab, out: &mut Out) {
    let up = match &tab.results {
        Some(r) => Some(r.start.clone()),
        None => tab.nav.folder.as_ref().and_then(Location::parent),
    };
    if let Some(up) = up {
        navigate(tab, up, out);
    }
}

/// Rereads the current folder without touching the history.
pub fn refresh(tab: &mut Tab, reason: OpenReason, out: &mut Out) {
    if let Some(folder) = tab.nav.folder.clone() {
        begin_open(tab, folder, reason, out);
    }
}

/// Enter in the address box or a breadcrumb click. Not taken while the open the previous
/// one started is still going (spec 03 §2.8).
pub fn submit_address(tab: &mut Tab, text: &str, out: &mut Out) {
    let running = tab.nav.opened_by == Some(Opener::Address) && tab.nav.phase != OpenPhase::Idle;
    if running && policy::running_command_is_not_taken_again() {
        return;
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    match Location::parse(&units) {
        Ok(to) => {
            navigate(tab, to, out);
            tab.nav.opened_by = Some(Opener::Address);
        }
        Err(e) => on_address_rejected(tab, text, e),
    }
}

/// Folder and list are left alone, and so is the typed text, so the typo can be fixed.
pub fn on_address_rejected(tab: &mut Tab, input: &str, e: ParseError) {
    if policy::rejected_address_is_error_status() {
        tab.chrome.status = Status::Error;
    }
    tab.chrome.message = Some(error::parse_error(e, input));
}

/// The tab comes on screen (spec 03 §4.6): a restored tab opens its pending folder, with
/// history; an opened one rereads, which makes up for missed changes and re-arms the watch.
pub fn activate(tab: &mut Tab, out: &mut Out) {
    match tab.nav.pending.take() {
        Some(pending) => navigate(tab, pending, out),
        None => refresh(tab, OpenReason::TabActivated, out),
    }
}

/// `activate`, but only after the watch `release` (a leaving tab's) has really ended.
pub fn open_after(tab: &mut Tab, release: Option<CancelKey>, out: &mut Out) {
    match release {
        Some(_) => tab.nav.awaiting_release = release,
        None => activate(tab, out),
    }
}

/// The setting reaches every tab of every pane, folded ones included; only the visible
/// panes' active tabs reread now, the rest when they next come on screen (spec 03 §19).
pub fn show_hidden_changed(ws: &mut Workspace, show: bool, out: &mut Out) {
    for pane in &mut ws.panes {
        pane.show_hidden = show;
    }
    let visible = ws.visible_panes().len();
    for pane in &mut ws.panes[..visible] {
        refresh(pane.active_tab_mut(), OpenReason::PolicyChanged, out);
    }
}

/// Steps 1-3 of spec 03 §2.3: new generation first (the previous listing, watch and view
/// read are cancelled now, not when the next listing is asked for), the watch at the same
/// moment, then the folder's view state. The listing starts when that answers.
pub fn begin_open(tab: &mut Tab, target: Location, reason: OpenReason, out: &mut Out) {
    open(tab, target, reason, None, out);
}

fn open(
    tab: &mut Tab,
    target: Location,
    reason: OpenReason,
    climbed_from: Option<String>,
    out: &mut Out,
) {
    let gen = tab.nav.issue(tab.id, out);
    watch::restart(&mut tab.watch, tab.id, gen, &target, out);
    out.io(
        tab.id,
        Slot::ViewState,
        gen,
        Job::LoadFolderView(target.clone()),
    );
    tab.nav.climbed_from = climbed_from;
    tab.nav.phase = OpenPhase::LoadingView {
        moving: tab.nav.folder.as_ref() != Some(&target),
        target,
        reason,
    };
}

/// Step 4 of spec 03 §2.3, all at once. `None` is "no memory" or a failed read: the default
/// view, never the previous folder's.
pub fn on_view_state(
    tab: &mut Tab,
    show_hidden: bool,
    view: Option<FolderView>,
    env: &Env,
    out: &mut Out,
) {
    let OpenPhase::LoadingView { target, moving, .. } = &tab.nav.phase else {
        return;
    };
    let (target, moving) = (target.clone(), *moving);
    if moving {
        out.cancel(tab.id, Slot::Visuals, tab.visuals.gen);
        tab.visuals.gen += 1;
        tab.visuals.visible.clear();
        tab.visuals.thumbs.clear();
        tab.visuals.held = None;
        // Only the tab the process started with is timed (spec 06 §12.4).
        tab.nav.first_item_since = (tab.id == FIRST_TAB).then_some(env.mono_ms);
    }
    if moving || policy::reread_closes_address_edit() {
        tab.nav.address_edit = target.display().to_display();
        tab.nav.address_editing = false;
    }
    tab.nav.folder = Some(target.clone());

    let view = view.unwrap_or_default();
    let regrouped = view.group != tab.content.view.group;
    tab.content.view = view;
    if regrouped && policy::restored_group_resorts_shown_list() {
        listing::order_changed(tab, out);
    }
    listing::layout_changed(tab, env);

    tab.chrome.status = Status::Enumerating;
    tab.chrome.message = Some(format::reading(0, env.culture));
    if moving {
        tab.inter.selection.clear();
        tab.inter.focus = None;
        if policy::leaving_folder_ends_rename() {
            tab.inter.renaming = None;
        }
    }
    if moving || policy::reread_resets_watch_backoff() {
        tab.watch.overflow_count = 0;
        tab.watch.last_overflow_ms = None;
        tab.watch.throttled = false;
    }

    tab.content.reread_buffer.clear();
    tab.nav.phase = OpenPhase::Enumerating {
        moving,
        batches: 0,
        shown: 0,
    };
    out.io(
        tab.id,
        Slot::Enumerate,
        tab.nav.gen.0,
        Job::Enumerate {
            folder: target,
            prep: listing::row_prep(&tab.content, show_hidden, env),
        },
    );
}

/// Moving: the first batch replaces the previous folder's list, later ones append, each as
/// received. Same folder: batches are held back for the merge at the end (spec 03 §2.4).
pub fn on_batch(tab: &mut Tab, batch: Vec<Arc<Entry>>, env: &Env, out: &mut Out) {
    let OpenPhase::Enumerating {
        moving,
        batches,
        shown,
    } = &mut tab.nav.phase
    else {
        return;
    };
    *batches += 1;
    *shown += batch.len();
    let (moving, first, shown) = (*moving, *batches == 1, *shown);
    if !moving {
        tab.content.reread_buffer.extend(batch);
    } else if first {
        let folder = tab.nav.folder.as_ref().expect("a listing has a folder");
        tab.content.replace(folder, batch);
        tab.inter.viewport.offset = (0.0, 0.0);
        listing::list_changed(tab, Labels::Carried(Vec::new()), &[], env);
    } else {
        tab.content.entries.extend(batch);
        listing::list_changed(tab, Labels::Kept, &[], env);
    }
    if moving {
        record_first_item(tab, env, out);
    }
    tab.chrome.message = Some(format::reading(shown as u64, env.culture));
}

/// Spec 06 §12.4: the first list change after the folder changed ends the timing. It is
/// written down only when that change brought items; an emptied list is not a first item.
fn record_first_item(tab: &mut Tab, env: &Env, out: &mut Out) {
    let Some(since) = tab.nav.first_item_since.take() else {
        return;
    };
    if tab.content.entries.is_empty() {
        return;
    }
    let elapsed = Duration::from_millis(env.mono_ms.saturating_sub(since));
    let at = iso_local(env.now, env.tz.offset_minutes_at(env.now));
    io::tell(
        Job::PerfRecord(perf_line(&at, PerfPoint::FirstItem, elapsed)),
        out,
    );
}

/// The listing ended. Batches were sorted only within themselves, so two or more need one
/// full sort; a same-folder reread needs its merge. Both run on a worker and the open
/// completes when the result is applied.
pub fn on_end(
    tab: &mut Tab,
    show_hidden: bool,
    result: Result<(), Failure>,
    env: &Env,
    out: &mut Out,
) {
    let OpenPhase::Enumerating {
        moving,
        batches,
        shown,
    } = tab.nav.phase
    else {
        return;
    };
    match result {
        Err(failure) => fail_open(tab, failure, env, out),
        Ok(()) if moving && batches <= 1 => {
            if shown == 0 {
                let folder = tab.nav.folder.as_ref().expect("a listing has a folder");
                tab.content.replace(folder, Vec::new());
                listing::list_changed(tab, Labels::Kept, &[], env);
                tab.nav.first_item_since = None;
            }
            finish_open(tab, show_hidden, env, out);
        }
        Ok(()) => {
            tab.nav.phase = OpenPhase::Settling { moving };
            listing::recompute(tab, out);
        }
    }
}

/// Spec 03 §2.5, then what waits for a finished list: free space, and the changes the watch
/// collected meanwhile.
pub(crate) fn finish_open(tab: &mut Tab, show_hidden: bool, env: &Env, out: &mut Out) {
    if !tab.inter.selection.is_empty() {
        let listed = tab.content.entries.iter().map(|e| &e.name);
        tab.inter.selection.retain(listed);
    }
    if let Some(name) = tab.nav.select_after.take() {
        if tab.content.entries.iter().any(|e| e.name == name) {
            tab.inter.selection.select_single(&name);
            tab.inter.focus = Some(name);
            input::reveal(tab);
        }
    }
    tab.chrome.status = if tab.content.entries.is_empty() {
        Status::Empty
    } else {
        Status::Idle
    };
    tab.nav.phase = OpenPhase::Idle;
    refresh_status(tab, env.culture);
    if let Some(vanished) = tab.nav.climbed_from.take() {
        tab.chrome.message = Some(vanished);
    }
    if let Some(folder) = tab.nav.folder.clone() {
        out.io(
            tab.id,
            Slot::FreeSpace,
            tab.nav.gen.0,
            Job::FreeSpace(folder.clone()),
        );
        ask_git(tab, folder, out);
    }
    if matches!(tab.chrome.known_folders, KnownFolders::NotAsked) {
        tab.chrome.known_folders = KnownFolders::Asking;
        out.io(tab.id, Slot::KnownFolders, 0, Job::KnownFolders);
    }
    watch::flush_held(tab, show_hidden, env, out);
}

/// Spec 03 §2.6: the path stays, the list goes, the reason shows. Only a vanished path moves
/// on its own, one level, and never from a climb.
fn fail_open(tab: &mut Tab, failure: Failure, env: &Env, out: &mut Out) {
    let folder = tab.nav.folder.clone().expect("a listing has a folder");
    let (kind, at) = match failure {
        Failure::Location { kind, at, .. } => (kind, at),
        Failure::Other(_) => (ErrorKind::Unknown, folder.clone()),
    };
    let reason = error::describe(kind, &at);
    tab.content.replace(&folder, Vec::new());
    tab.content.reread_buffer.clear();
    listing::list_changed(tab, Labels::Kept, &[], env);
    tab.chrome.status = Status::Error;
    tab.chrome.message = Some(reason.clone());
    tab.nav.phase = OpenPhase::Idle;
    tab.nav.first_item_since = None;
    watch::stop(tab, out);
    if policy::failed_open_clears_free_space() {
        tab.nav.free_space.clear();
    }
    set_git(&mut tab.nav, None, env.culture);
    let climbed = tab.nav.climbed_from.take().is_some();
    if kind == ErrorKind::NotFound && !climbed {
        if let Some(parent) = folder.parent() {
            // The climb is part of the run that opened the vanished folder.
            let opener = tab.nav.opened_by;
            tab.nav.history.navigate(Visit::Folder(parent.clone()));
            open(tab, parent, OpenReason::Navigate, Some(reason), out);
            tab.nav.opened_by = opener;
        }
    }
}

fn set_git(nav: &mut Nav, shown: Option<GitShown>, culture: &Culture) {
    if shown.is_none() {
        nav.git_marks = None;
    }
    nav.git_chip = shown.as_ref().map(|s| git::chip(s, culture));
    nav.git = shown;
}

/// Spec 08 §6.1: reads `folder`'s repository. A read already running is replaced.
pub(crate) fn ask_git(tab: &mut Tab, folder: Location, out: &mut Out) {
    let work = &mut tab.nav.git_work;
    work.asked = Some(folder.clone());
    work.busy = true;
    work.due = false;
    out.io(tab.id, Slot::Git, tab.nav.gen.0, Job::Git(folder));
}

/// Spec 08 §6.1: something in the repository changed, so it is read again; changes that come
/// while a read runs make one more read after it. A read that gave up waits for `F5`.
pub(crate) fn reread_git(tab: &mut Tab, out: &mut Out) {
    let gave_up = !matches!(&tab.nav.git, Some(s) if s.count != GitCount::GaveUp);
    let work = &mut tab.nav.git_work;
    let Some(folder) = work.asked.clone().filter(|_| !gave_up) else {
        return;
    };
    if work.busy {
        work.due = true;
        return;
    }
    ask_git(tab, folder, out);
}

/// Spec 08 §6.1: a tab off the screen neither reads nor watches; it reads again when it comes
/// back, as its folder is opened again then.
pub(crate) fn stop_git(tab: &mut Tab, out: &mut Out) {
    let work = std::mem::take(&mut tab.nav.git_work);
    let gen = tab.nav.gen.0;
    if work.busy {
        out.cancel(tab.id, Slot::Git, gen);
    }
    if work.watching.is_some() {
        out.cancel(tab.id, Slot::GitWatch, gen);
    }
}

/// Spec 08 §6.2: the head comes first. A re-read of the same repository keeps the count and
/// the marks it had until the new ones arrive; another repository starts reading. Marks
/// belong to the folder they were read for, so they never land on another folder's rows.
/// The repository's `.git` folder is watched from its first head on.
pub fn on_git_head(tab: &mut Tab, head: Option<GitHead>, culture: &Culture, out: &mut Out) {
    let nav = &mut tab.nav;
    let same = |was: &GitShown, head: &GitHead| was.head.root == head.root;
    let shown = head.map(|head| {
        let count = match &nav.git {
            Some(was) if same(was, &head) => was.count,
            _ => GitCount::Reading,
        };
        GitShown { head, count }
    });
    if !matches!((&nav.git, &shown), (Some(was), Some(now)) if same(was, &now.head)) {
        nav.git_marks = None;
    }
    let dir = shown.as_ref().map(|s| s.head.git_dir.clone());
    set_git(nav, shown, culture);
    let work = &mut tab.nav.git_work;
    match dir {
        Some(dir) if work.watching.as_ref() != Some(&dir) => {
            work.watching = Some(dir.clone());
            out.io(tab.id, Slot::GitWatch, tab.nav.gen.0, Job::GitWatch(dir));
        }
        Some(_) => {}
        None => {
            work.busy = false;
            work.due = false;
        }
    }
}

/// Spec 08 §6.3: a read that gave up shows `· 변경 ?` and no marks.
pub fn on_git_changes(tab: &mut Tab, status: Option<GitStatus>, culture: &Culture, out: &mut Out) {
    let nav = &mut tab.nav;
    nav.git_work.busy = false;
    let Some(mut shown) = nav.git.take() else {
        return;
    };
    shown.count = status
        .as_ref()
        .map_or(GitCount::GaveUp, |s| GitCount::Known(s.changes));
    nav.git_marks = status
        .zip(nav.folder.clone())
        .map(|(s, at)| GitMarks::new(at, &s));
    set_git(nav, Some(shown), culture);
    if std::mem::take(&mut tab.nav.git_work.due) {
        reread_git(tab, out);
    }
}

pub fn on_free_space(nav: &mut Nav, space: Option<(u64, u64)>, culture: &Culture) {
    nav.free_space = space.map_or_else(String::new, |(free, _)| {
        format::free_space(i64::try_from(free).unwrap_or(i64::MAX), culture)
    });
}

/// Spec 03 §21. The list comes first and fills the menu without icons. The folders' icons
/// are then asked for one after another, each under its row's number, and the menu gets
/// them together when the last one is in. A list that could not be read leaves the menu
/// empty for good; an icon that could not be read leaves its row without one.
pub fn on_known_folders(tab: &mut Tab, key: CancelKey, body: Reply, out: &mut Out) {
    let id = tab.id;
    let ask = |row: usize, at: &Location, out: &mut Out| {
        let job = Job::ItemIcon {
            at: at.clone(),
            px: KNOWN_FOLDER_ICON_PX,
        };
        out.io(id, Slot::KnownFolders, row as u32 + 1, job);
    };
    match (key.gen, body, &mut tab.chrome.known_folders) {
        (0, Reply::Places(places), _) => {
            if let Some((_, at)) = places.first() {
                ask(0, at, out);
            }
            let rows = places.into_iter().map(|(label, at)| (label, at, None));
            tab.chrome.known_folders = KnownFolders::Ready(rows.collect(), Vec::new());
        }
        (0, _, _) => tab.chrome.known_folders = KnownFolders::Failed,
        (row, body, KnownFolders::Ready(rows, read)) if row as usize == read.len() + 1 => {
            read.push(match body {
                Reply::Image(icon) => icon,
                _ => None,
            });
            match rows.get(read.len()) {
                Some((_, at, _)) => ask(read.len(), at, out),
                None => {
                    for (shown, icon) in rows.iter_mut().zip(read.drain(..)) {
                        shown.2 = icon;
                    }
                }
            }
        }
        _ => {}
    }
}

/// A row of the known-folder menu: that folder opens in this tab, with history.
/// The address's parts, root first: the folder's, or a results tab's start folder's
/// (spec 07 §5.2).
pub fn crumbs(tab: &Tab) -> Vec<Segment> {
    let start = tab.results.as_ref().map(|r| &r.start);
    tab.nav
        .folder
        .iter()
        .chain(start)
        .flat_map(|f| f.segments())
        .collect()
}

/// Spec 05 3-3: a part of the address opens as a click on it would.
pub fn open_crumb(tab: &mut Tab, index: u8, out: &mut Out) {
    if let Some(part) = crumbs(tab).get(usize::from(index)) {
        submit_address(tab, &part.path.to_display(), out);
    }
}

pub fn open_known_folder(tab: &mut Tab, row: u8, out: &mut Out) {
    let KnownFolders::Ready(rows, _) = &tab.chrome.known_folders else {
        return;
    };
    if let Some((_, at, _)) = rows.get(usize::from(row)) {
        let at = at.clone();
        navigate(tab, at, out);
    }
}

/// Rebuilds the status line from count and selection. Progress and a failure reason outrank
/// the summary, so it stays out while reading and in the error status (spec 03 §18.1).
pub fn refresh_status(tab: &mut Tab, culture: &Culture) {
    if matches!(tab.chrome.status, Status::Enumerating | Status::Error) {
        return;
    }
    if tab.results.is_some() {
        tab.chrome.message = Some(search::line(tab, culture));
        return;
    }
    let line = status_line(
        &tab.content,
        &tab.inter.selection,
        tab.watch.throttled,
        culture,
    );
    tab.chrome.message = Some(line);
}

pub fn status_line(
    content: &Content,
    selection: &Selection,
    throttled: bool,
    culture: &Culture,
) -> String {
    let mut line = if content.entries.is_empty() {
        format::EMPTY_FOLDER.to_string()
    } else {
        // Nothing selected is the common case, and 100k rows are not walked for it.
        let selected = content
            .entries
            .iter()
            .filter(|e| !selection.is_empty() && !e.is_dir() && selection.contains(&e.name));
        let bytes = selected.map(|e| e.size).sum();
        format::selection(
            content.entries.len() as u64,
            selection.len() as u64,
            bytes,
            culture,
        )
    };
    if throttled {
        line.push_str(THROTTLED_TAIL);
    }
    line
}

/// Spec 03 §27. Everything the tab started is cancelled and nothing that still answers is
/// taken: the new generation makes it stale.
pub fn dispose(tab: &mut Tab, out: &mut Out) {
    let gen = tab.nav.gen.0;
    out.cancel(tab.id, Slot::Visuals, tab.visuals.gen);
    out.cancel(tab.id, Slot::Tools, tab.chrome.tools.detect_gen);
    tab.nav.issue(tab.id, out);
    out.cancel(tab.id, Slot::FreeSpace, gen);
    out.cancel(tab.id, Slot::Git, gen);
    out.cancel(tab.id, Slot::KnownFolders, gen);
    tab.nav.phase = OpenPhase::Idle;
    tab.watch.active = false;
}
