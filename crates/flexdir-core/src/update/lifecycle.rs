//! Activation, restore at the start, persist-if-changed, closing as hiding, quit, the
//! window's placement, the crash limit. Spec 04 §3-§5, §12; 06 §4-§6, §10-§12.
use crate::command::Command;
use crate::effect::{CancelKey, Effect, IoRequest, Job, Owner, Reply, Slot, StoreRead, UiAction};
use crate::layout;
use crate::location::Location;
use crate::msg::Life;
use crate::persist::{
    error_entry, iso_local, GlobalViewState, PaneRecord, TabRecord, WindowPlacement,
    DEFAULT_COLUMNS, MAX_PANES,
};
use crate::policy;
use crate::settings::{restore_folder, terminal_choice};
use crate::state::{App, FollowUp, Pane, Startup, Tab, TabId};
use crate::update::{io, nav, settings, tools, tree, workspace, Env, Out};

/// Key generations of the reads the workspace waits for.
const GLOBAL: u32 = 1;
const SETTINGS: u32 = 2;
const THEME: u32 = 3;
const FAVORITES: u32 = 4;

/// Spec 04 §12: this many panics are survived within the window; the next one is fatal.
pub const CRASH_LIMIT: usize = 5;
const CRASH_WINDOW_TICKS: i64 = 60 * 10_000_000;

fn read(gen: u32, job: Job, out: &mut Out) {
    let key = CancelKey {
        owner: Owner::Workspace,
        slot: Slot::Store,
        gen,
    };
    out.push(Effect::Io(IoRequest { key, job }));
}

/// Caption buttons, the crash bar's dismiss, the tray menu rows.
pub fn command(app: &mut App, cmd: Command, env: &Env, out: &mut Out) {
    match cmd {
        // The window's own state is the screen's: it minimizes or maximizes the window and
        // reports the placement back.
        Command::Minimize | Command::ToggleMaximize => {}
        Command::CloseWindow => close_window(app, out),
        // "Seen", nothing more: the count of survived panics stays.
        Command::DismissCrash => app.crash.message = None,
        Command::OpenWindow => activate(app, Vec::new(), env, out),
        Command::Quit => quit(app, out),
        _ => {}
    }
}

pub fn handle(app: &mut App, life: Life, env: &Env, out: &mut Out) {
    match life {
        Life::Activate { args } => activate(app, args, env, out),
        // Every time the window comes on screen, not when it is merely activated again.
        Life::WindowShown => {
            tools::detect_all(&mut app.ws, out);
            if policy::window_show_rereads_tree_roots() {
                tree::load_roots(app, out);
            }
        }
        Life::WindowDeactivated => persist_if_changed(app, out),
        Life::CloseRequested => close_window(app, out),
        Life::SessionEnding => persist(app, out),
        Life::Quit => quit(app, out),
        Life::SystemThemeChanged => read(THEME, Job::SystemTheme, out),
        Life::Panicked { what } => on_panic(app, &what, env, out),
    }
}

// ---- activation (spec 06 §4-§5) ----

/// The first absolute path among the arguments; there are no switches.
pub fn folder_argument(args: &[String]) -> Option<Location> {
    args.iter().find_map(|a| {
        let units: Vec<u16> = a.encode_utf16().collect();
        Location::parse(&units).ok()
    })
}

/// "The user asked for the window": the first run, a second run's request, the tray. The
/// very first one starts the restore and waits for the layout; so do those that arrive
/// before it stands, in the order they came.
fn activate(app: &mut App, args: Vec<String>, env: &Env, out: &mut Out) {
    match &mut app.startup {
        Startup::Cold => {
            app.startup = Startup::Restoring {
                global: None,
                settings: false,
                theme: false,
                activations: vec![args],
            };
            read(GLOBAL, Job::LoadGlobal, out);
            read(SETTINGS, Job::LoadSettings, out);
            read(THEME, Job::SystemTheme, out);
        }
        Startup::Restoring { activations, .. } => activations.push(args),
        Startup::Running => activate_now(app, &args, env, out),
    }
}

/// The use is written down first, the window shown next, and only then the folder opened:
/// a folder that fails to open is still a use, and the window never waits for storage.
fn activate_now(app: &mut App, args: &[String], _env: &Env, out: &mut Out) {
    io::tell(Job::UsageRecord, out);
    out.push(Effect::Ui(UiAction::PresentWindow));
    if app.window.minimized && policy::activation_restores_minimized_window() {
        out.push(Effect::Ui(UiAction::ApplyPlacement));
    }
    if let Some(folder) = folder_argument(args) {
        let active = app.ws.active;
        if let Some(pane) = app.ws.panes.iter_mut().find(|p| p.id == active) {
            nav::navigate(pane.active_tab_mut(), folder, out);
        }
    }
}

// ---- restore (spec 04 §3) ----

/// Replies owned by the workspace: stores, the tree's roots, the theme.
pub fn on_reply(app: &mut App, key: CancelKey, body: Reply, env: &Env, out: &mut Out) {
    match (key.slot, key.gen) {
        (Slot::TreeChildren, _) => return tree::on_roots(app, key, body),
        (Slot::Store, GLOBAL) => {
            // A state that cannot be read is no state: the defaults, quietly.
            let read = match body {
                Reply::Global(global) => global,
                _ => GlobalViewState::default(),
            };
            if let Startup::Restoring { global, .. } = &mut app.startup {
                *global = Some(read);
            }
        }
        (Slot::Store, SETTINGS) => {
            let read = match body {
                Reply::Settings(read) => read,
                _ => StoreRead::Unreadable,
            };
            settings::load(app, read);
            if let Startup::Restoring { settings, .. } = &mut app.startup {
                *settings = true;
            }
        }
        (Slot::Store, THEME) => {
            settings::on_system_theme(app, body);
            if let Startup::Restoring { theme, .. } = &mut app.startup {
                *theme = true;
            }
        }
        (Slot::Store, FAVORITES) => {
            if let Reply::Favorites(read) = body {
                tree::on_favorites(app, read);
            }
            return;
        }
        _ => return,
    }
    let ready = matches!(
        &app.startup,
        Startup::Restoring {
            global: Some(_),
            settings: true,
            theme: true,
            ..
        }
    );
    if ready {
        let Startup::Restoring {
            global: Some(global),
            activations,
            ..
        } = std::mem::replace(&mut app.startup, Startup::Running)
        else {
            return;
        };
        lay_out(app, global, env, out);
        for args in activations {
            activate_now(app, &args, env, out);
        }
        settings::check_update(app, false, None, out);
    }
}

/// Spec 04 §3.2, in its order: the settings stand before any folder opens (start folder
/// rule, hidden policy), panes are made, ratios and placement set, the tree starts reading,
/// and each visible pane's active tab starts opening. Nothing here waits for storage.
fn lay_out(app: &mut App, global: GlobalViewState, env: &Env, out: &mut Out) {
    let choice = terminal_choice(&app.settings.value);
    let show_hidden = app.settings.value.show_hidden;
    for pane in &mut app.ws.panes {
        pane.show_hidden = show_hidden;
        pane.terminal = choice.clone();
    }
    let remembered = global.panes.unwrap_or_default();
    let count = layout::split_count(i32::from(global.pane_count));
    let want = remembered
        .len()
        .max(usize::from(count))
        .min(usize::from(MAX_PANES));
    while app.ws.panes.len() < want {
        workspace::new_pane(app, out);
    }
    app.ws.col_ratio = layout::clamp_ratio(global.splitter_ratio);
    app.ws.row_ratio = layout::clamp_ratio(global.row_ratio);
    app.ws.visible = count;
    if global.window.is_some() {
        app.window.placement = global.window;
        out.push(Effect::Ui(UiAction::ApplyPlacement));
    }

    app.tree.visible = global.tree_visible;
    tree::set_width(&mut app.tree, global.tree_width as f32);
    app.tree.show_hidden = show_hidden;
    tree::load_roots(app, out);
    read(FAVORITES, Job::LoadFavorites, out);

    let mut records = remembered.into_iter();
    for at in 0..app.ws.panes.len() {
        let record = records.next();
        let visible = at < usize::from(count);
        let next_id = &mut app.next_id;
        let pane = &mut app.ws.panes[at];
        let columns = record.as_ref().map_or(DEFAULT_COLUMNS, |r| r.columns);
        pane.columns = workspace::clamp_columns(columns);
        let last = restore_tabs(pane, record, next_id);
        let fallback = env.profile_folder.as_ref();
        let folder = restore_folder(&app.settings.value, last.as_ref(), fallback);
        // The custom terminal and the hidden policy reach the tabs before they open.
        tools::set_terminal(pane, &choice, out);
        let tab = pane.active_tab_mut();
        tab.nav.pending = folder;
        if visible && tab.nav.pending.is_some() {
            nav::activate(tab, out);
        }
    }
}

/// Spec 04 §3.3: as many tabs as were remembered; the tab the pane already has becomes the
/// active one and the rest only hold their folder. Returns the remembered folder of the
/// active tab, if any.
fn restore_tabs(
    pane: &mut Pane,
    record: Option<PaneRecord>,
    next_id: &mut u64,
) -> Option<Location> {
    let record = record.filter(|r| !r.tabs.is_empty())?;
    let active = record.active.min(record.tabs.len() - 1);
    let mut standing = pane.tabs.pop();
    let mut last = None;
    for (at, saved) in record.tabs.into_iter().enumerate() {
        let TabRecord {
            folder,
            pinned,
            title,
        } = saved;
        let standing = if at == active { standing.take() } else { None };
        let mut tab = standing.unwrap_or_else(|| {
            *next_id += 1;
            Tab::new(TabId(*next_id - 1))
        });
        if at == active {
            pane.active = tab.id;
            last = Some(folder.clone());
        }
        tab.chrome.pinned = pinned;
        tab.chrome.title = title;
        tab.nav.pending = Some(folder);
        pane.tabs.push(tab);
    }
    last
}

// ---- saving (spec 04 §4) ----

/// One pane as the file holds it: a tab without a folder is left out, the active index
/// counts among the kept ones, and a pane with nothing left has nothing to hold.
fn pane_record(pane: &Pane) -> Option<PaneRecord> {
    // (place in the pane, tab, folder written for it)
    let mut kept: Vec<(usize, &Tab, Location)> = pane
        .tabs
        .iter()
        .enumerate()
        .filter_map(|(i, t)| Some((i, t, t.nav.folder.clone().or(t.nav.pending.clone())?)))
        .collect();
    // Results are not saved, but a pane of nothing else keeps its place in the split: each
    // results tab as its start folder (spec 07 §7).
    if kept.is_empty() {
        kept = pane
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(i, t)| Some((i, t, t.results.as_ref()?.start.clone())))
            .collect();
    }
    if kept.is_empty() {
        return None;
    }
    let at = pane.tabs.iter().position(|t| t.id == pane.active);
    let active_results = pane.active_tab().results.is_some();
    let active = match kept.iter().position(|(_, t, _)| t.id == pane.active) {
        Some(i) => i,
        // The nearest kept tab left of an active results tab, else the first right of it.
        None if active_results => kept
            .iter()
            .rposition(|(i, _, _)| Some(*i) < at)
            .unwrap_or(0),
        None => 0,
    };
    let tabs = kept.into_iter().map(|(_, t, folder)| TabRecord {
        folder,
        pinned: t.chrome.pinned,
        title: t.chrome.title.clone(),
    });
    Some(PaneRecord {
        tabs: tabs.collect(),
        active,
        columns: pane.columns,
    })
}

/// Spec 04 §4.1. Folded panes are saved too. A pane with nothing to hold is skipped, which
/// moves the panes after it one slot forward at the next start.
pub fn global_shape(app: &App) -> GlobalViewState {
    let panes: Vec<PaneRecord> = app.ws.panes.iter().filter_map(pane_record).collect();
    GlobalViewState {
        splitter_ratio: app.ws.col_ratio,
        window: app.window.placement.clone(),
        panes: (!panes.is_empty()).then_some(panes),
        pane_count: app.ws.visible,
        row_ratio: app.ws.row_ratio,
        tree_visible: app.tree.visible,
        tree_width: f64::from(app.tree.width),
    }
}

/// Writes the state as it is now. It becomes "the last save" only when the write succeeded,
/// so a failed save is tried again by the next `persist_if_changed`.
fn persist(app: &mut App, out: &mut Out) {
    let state = global_shape(app);
    let then = FollowUp::Saved(state.clone());
    let job = Job::SaveGlobal(state);
    io::ask(app, Owner::Workspace, Slot::Store, None, then, job, out);
}

/// The file is not touched while the state equals the last one written.
fn persist_if_changed(app: &mut App, out: &mut Out) {
    if app.last_saved.as_ref() != Some(&global_shape(app)) {
        persist(app, out);
    }
}

pub fn on_saved(app: &mut App, state: GlobalViewState, body: Reply) {
    if matches!(body, Reply::End(Ok(()))) {
        app.last_saved = Some(state);
    }
}

/// Spec 06 §6.1: closing hides. The process, the tray icon and every tab live on; the save
/// starts and is not waited for.
fn close_window(app: &mut App, out: &mut Out) {
    out.push(Effect::Ui(UiAction::HideWindow));
    persist(app, out);
}

/// The tray's `완전 종료`: the save is asked for before the loop ends; the host waits for
/// its answer, then tears down (spec 06 §10.2).
fn quit(app: &mut App, out: &mut Out) {
    persist(app, out);
    out.push(Effect::Ui(UiAction::QuitEventLoop));
}

// ---- window placement (spec 06 §6.3) ----

/// The window moved, was resized or changed state. Recorded, never saved from here: a drag
/// sends dozens a second. A minimized window keeps the placement it had; a window with no
/// size was never shown, and a size of zero saved would start the next run invisible.
pub fn placement_changed(
    app: &mut App,
    bounds: (f32, f32, f32, f32),
    maximized: bool,
    minimized: bool,
) {
    app.window.minimized = minimized;
    let (x, y, w, h) = bounds;
    if minimized || !(w > 0.0 && h > 0.0) {
        return;
    }
    app.window.placement = Some(WindowPlacement {
        x: f64::from(x),
        y: f64::from(y),
        w: f64::from(w),
        h: f64::from(h),
        maximized,
    });
}

// ---- unhandled panics (spec 04 §12, 06 §11) ----

/// What the crash bar names. The C# app named the exception's type; a panic has no such
/// name, and its message is left to `error.log`.
fn crash_name(_what: &str) -> &'static str {
    "panic"
}

pub fn crash_text(what: &str) -> String {
    format!(
        "문제가 생겼지만 계속 쓸 수 있습니다 \u{2014} {} (error.log)",
        crash_name(what)
    )
}

/// A step panicked. Frequency decides, not the kind: up to five within any minute are
/// survived, each replacing the bar's line and going to `error.log`; one more is fatal, and
/// the bar is left as it was. The fatal entry is written by the bridge before the process
/// ends, synchronously: it is the line most needed.
fn on_panic(app: &mut App, what: &str, env: &Env, out: &mut Out) {
    let crash = &mut app.crash;
    let old = |at: &crate::item::UtcTicks| env.now.0 - at.0 > CRASH_WINDOW_TICKS;
    while crash.recovered_at.front().is_some_and(old) {
        crash.recovered_at.pop_front();
    }
    let at = iso_local(env.now, env.tz.offset_minutes_at(env.now));
    if crash.recovered_at.len() >= CRASH_LIMIT {
        let entry = error_entry(&at, false, what);
        out.push(Effect::Ui(UiAction::Fatal { entry }));
        return;
    }
    crash.recovered_at.push_back(env.now);
    crash.message = Some(crash_text(what));
    io::tell(Job::ErrorRecord(error_entry(&at, true, what)), out);
}
