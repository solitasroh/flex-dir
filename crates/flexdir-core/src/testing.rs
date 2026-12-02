//! The scenario test harness (design §5.1). The test plays the executor: it takes the effects
//! the core asked for and feeds back the replies it wants. No fake objects.
//!
//! Behind the `testing` feature so other crates' tests can drive the same reducer.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::command::{Chord, Command, Extend, MenuId, Mods, Vk, Zone};
use crate::effect::StoreRead;
use crate::effect::{CancelKey, ComputeJob, Effect, IoReply, Job, Owner, Reply, Slot, UiAction};
use crate::item::{format, Culture, Entry, Flags, FolderChange, RowTexts, TimeZone, UtcTicks};
use crate::location::Location;
use crate::msg::{Button, Input, Life, Msg, PointerEv, Target, TimerId};
use crate::persist::{FolderView, GlobalViewState};
use crate::settings::Settings;
use crate::state::{App, OpenPhase, PaneId, Pixels, TabId};
use crate::text::{Name, WStr};
use crate::update::{self, Env};
use crate::view::{self, AppView, CellKind, CellView, ItemAreaView, MenuRowView, StatusBarView};
use crate::viewmode::{Move, Point, Rect, ViewMode, Viewport};

struct Utc;
impl TimeZone for Utc {
    fn offset_minutes_at(&self, _utc: UtcTicks) -> i32 {
        0
    }
}

fn culture() -> Culture {
    Culture {
        group_separator: ",".into(),
        decimal_separator: ".".into(),
        date_separator: "-".into(),
        time_separator: ":".into(),
        short_date: "yyyy-MM-dd".into(),
        short_time: "tt h:mm".into(),
        am: "오전".into(),
        pm: "오후".into(),
    }
}

/// Panics on a path the address bar would reject.
pub fn loc(path: &str) -> Location {
    let units: Vec<u16> = path.encode_utf16().collect();
    Location::parse(&units).unwrap_or_else(|e| panic!("{path}: {e:?}"))
}

/// A row as the executor builds it; the size text uses the harness culture.
pub fn entry(name: &str, size: i64, flags: Flags) -> Arc<Entry> {
    let empty: Arc<str> = Arc::from("");
    let texts = RowTexts {
        size: Arc::from(format::size(
            size,
            flags.contains(Flags::DIRECTORY),
            &culture(),
        )),
        modified: empty.clone(),
        type_name: empty,
    };
    Arc::new(Entry::new(WStr::from(name), size, None, flags, texts))
}

/// A search result `path` below the start folder (spec 07 §5.1), a file.
pub fn below(path: &str, size: i64) -> Arc<Entry> {
    let e = entry(path, size, Flags::NONE);
    Arc::new(Entry::below(
        WStr::from(path),
        e.size,
        e.modified,
        e.flags,
        e.texts.clone(),
    ))
}

pub fn file(name: &str, size: i64) -> Arc<Entry> {
    entry(name, size, Flags::NONE)
}

pub fn dir(name: &str) -> Arc<Entry> {
    entry(name, 0, Flags::DIRECTORY)
}

/// What one or more steps asked the outside world to do, in order.
pub struct Effects(pub Vec<Effect>);

impl Effects {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn cancels(&self, tab: TabId, slot: Slot) -> bool {
        self.0
            .iter()
            .any(|e| matches!(e, Effect::Cancel(k) if k.owner == Owner::Tab(tab) && k.slot == slot))
    }
    fn requests(&self, tab: TabId, slot: Slot) -> impl Iterator<Item = (CancelKey, &Job)> {
        self.0.iter().filter_map(move |e| match e {
            Effect::Io(r) if r.key.owner == Owner::Tab(tab) && r.key.slot == slot => {
                Some((r.key, &r.job))
            }
            _ => None,
        })
    }
    pub fn count(&self, tab: TabId, slot: Slot) -> usize {
        self.requests(tab, slot).count()
    }
    /// Key of the latest request in that slot, if any.
    pub fn try_io(&self, tab: TabId, slot: Slot) -> Option<CancelKey> {
        self.requests(tab, slot).last().map(|(key, _)| key)
    }
    pub fn io(&self, tab: TabId, slot: Slot) -> CancelKey {
        self.try_io(tab, slot)
            .unwrap_or_else(|| panic!("no {slot:?} request for {tab:?}"))
    }
    pub fn job(&self, tab: TabId, slot: Slot) -> &Job {
        self.requests(tab, slot)
            .last()
            .map(|(_, job)| job)
            .unwrap_or_else(|| panic!("no {slot:?} request for {tab:?}"))
    }
    /// What was asked of the UI thread, in order.
    pub fn ui(&self) -> Vec<&UiAction> {
        self.0
            .iter()
            .filter_map(|e| match e {
                Effect::Ui(a) => Some(a),
                _ => None,
            })
            .collect()
    }
    pub fn timer(&self) -> Option<(TimerId, Duration)> {
        self.0.iter().rev().find_map(|e| match e {
            Effect::Timer { id, after } => Some((*id, *after)),
            _ => None,
        })
    }
    /// Every request, whoever owns it, in order.
    pub fn jobs(&self) -> Vec<(CancelKey, &Job)> {
        jobs(&self.0).collect()
    }
    /// Key of the latest request whose job `is` picks.
    pub fn key_of(&self, is: impl Fn(&Job) -> bool) -> Option<CancelKey> {
        key_of(&self.0, is)
    }
    /// The watch of `tab` that was let go, if one was.
    pub fn released(&self, tab: TabId) -> Option<CancelKey> {
        released(&self.0, tab)
    }
}

fn jobs(effects: &[Effect]) -> impl DoubleEndedIterator<Item = (CancelKey, &Job)> {
    effects.iter().filter_map(|e| match e {
        Effect::Io(r) => Some((r.key, &r.job)),
        _ => None,
    })
}

fn key_of(effects: &[Effect], is: impl Fn(&Job) -> bool) -> Option<CancelKey> {
    jobs(effects)
        .rev()
        .find(|(_, job)| is(job))
        .map(|(key, _)| key)
}

fn released(effects: &[Effect], tab: TabId) -> Option<CancelKey> {
    effects.iter().find_map(|e| match e {
        Effect::Cancel(k) if k.owner == Owner::Tab(tab) && k.slot == Slot::Watch => Some(*k),
        _ => None,
    })
}

fn is_picture(e: &Effect) -> bool {
    match e {
        Effect::Io(r) => r.key.slot == Slot::Visuals,
        Effect::Cancel(k) => k.slot == Slot::Visuals,
        _ => false,
    }
}

pub struct Harness {
    app: App,
    now: UtcTicks,
    mono_ms: u64,
    culture: Culture,
    effects: Vec<Effect>,
    /// Icon and thumbnail requests, kept apart from `effects`: nearly every step that
    /// changes what is drawn asks for some.
    pictures: Vec<Effect>,
    /// Saves answered "written" as soon as they are asked, as an executor on a healthy disk
    /// does; the commands that wait on them are then free again.
    answer_saves: bool,
    /// Type icons answered "none" as soon as they are asked; thumbnails wait for them.
    answer_icons: bool,
    /// The tab `pause` sent off screen.
    paused: Option<TabId>,
    pub profile_folder: Option<Location>,
    pub state_folder: Option<Location>,
    /// Latest compute job per key, as the executor's "latest wins" keeps it.
    computes: HashMap<CancelKey, ComputeJob>,
    /// Latest request per tab and slot, with its position in the order of all requests.
    latest: HashMap<(Owner, Slot), (u64, CancelKey)>,
    /// Names the latest `Stat` job asked for.
    stat_names: Vec<WStr>,
    requests: u64,
    clicks: u32,
}

impl Default for Harness {
    fn default() -> Self {
        Harness::new()
    }
}

impl Harness {
    /// One pane, one tab that has opened nothing, default settings, and an item area tall
    /// enough to draw 400 Details rows.
    pub fn new() -> Harness {
        Harness::with_settings(Settings::default())
    }

    pub fn with_settings(settings: Settings) -> Harness {
        let mut h = Harness {
            app: App::new(settings),
            // 2026-01-01T00:00:00Z
            now: UtcTicks(639_028_224_000_000_000),
            mono_ms: 1_000_000,
            culture: culture(),
            effects: Vec::new(),
            pictures: Vec::new(),
            answer_saves: true,
            answer_icons: true,
            paused: None,
            profile_folder: None,
            state_folder: None,
            computes: HashMap::new(),
            latest: HashMap::new(),
            stat_names: Vec::new(),
            requests: 0,
            clicks: 0,
        };
        h.size_area();
        h
    }

    /// Gives the active tab's item area its size: tall enough to draw 400 Details rows. A
    /// tab that was never on screen has none and draws nothing.
    pub fn size_area(&mut self) {
        let tab = self.active_tab();
        self.input(Input::Viewport {
            tab,
            viewport: Viewport {
                size: (800.0, 9_600.0),
                offset: (0.0, 0.0),
            },
        });
    }

    /// A process started with what its files held: the first activation, then the three
    /// reads answered. The roots of the tree, the favorites and the update check are left
    /// for the test to answer.
    pub fn restored(global: Option<GlobalViewState>, settings: Settings) -> Harness {
        let mut h = Harness::new();
        h.profile_folder = Some(loc("C:\\Users\\me"));
        h.state_folder = Some(loc("C:\\Users\\me\\AppData\\Roaming\\flex-dir"));
        h.take_effects();
        h.life(Life::Activate { args: Vec::new() });
        h.answer_startup(global, settings);
        h
    }

    /// Answers the reads a first activation asked for; no saved state is `None`.
    pub fn answer_startup(&mut self, global: Option<GlobalViewState>, settings: Settings) {
        let asked = |is: fn(&Job) -> bool| key_of(&self.effects, is).expect("the start asks");
        let keys = [
            asked(|j| matches!(j, Job::LoadGlobal)),
            asked(|j| matches!(j, Job::LoadSettings)),
            asked(|j| matches!(j, Job::SystemTheme)),
        ];
        let global = match global {
            Some(global) => Reply::Global(global),
            None => Reply::End(Ok(())),
        };
        self.reply(keys[0], global);
        self.reply(keys[1], Reply::Settings(StoreRead::Ok(settings)));
        self.reply(keys[2], Reply::Bool(false));
    }

    pub fn active_tab(&self) -> TabId {
        self.app.ws.active_pane().active
    }

    pub fn active_pane(&self) -> PaneId {
        self.app.ws.active
    }

    fn step(&mut self, msg: Msg) {
        let env = Env {
            now: self.now,
            mono_ms: self.mono_ms,
            tz: &Utc,
            culture: &self.culture,
            double_click_ms: 500,
            drag_threshold: (4.0, 4.0),
            profile_folder: self.profile_folder.clone(),
            state_folder: self.state_folder.clone(),
            version: "0.0.0-test",
        };
        let out = update::step(&mut self.app, msg, &env);
        let (mut saved, mut icons) = (Vec::new(), Vec::new());
        for e in &out {
            let Effect::Io(r) = e else { continue };
            self.requests += 1;
            self.latest
                .insert((r.key.owner, r.key.slot), (self.requests, r.key));
            match &r.job {
                Job::Compute(job) => {
                    self.computes.insert(r.key, job.clone());
                }
                Job::Stat { names, .. } => self.stat_names = names.clone(),
                Job::TypeIcon { .. } => icons.push(r.key),
                Job::SaveFolderView(..) | Job::SaveFavorites(_) | Job::SaveSettings(_) => {
                    saved.push(r.key)
                }
                _ => {}
            }
        }
        let (pictures, rest): (Vec<Effect>, Vec<Effect>) = out.into_iter().partition(is_picture);
        self.pictures.extend(pictures);
        self.effects.extend(rest);
        if self.answer_saves {
            for key in saved {
                self.reply(key, Reply::End(Ok(())));
            }
        }
        if self.answer_icons {
            for key in icons {
                self.reply(key, Reply::Image(None));
            }
        }
    }

    /// From now on a type icon stays unanswered until the test answers it.
    pub fn hold_icons(&mut self) {
        self.answer_icons = false;
    }

    /// From now on a view, favorites or settings save stays unanswered until the test
    /// answers it.
    pub fn hold_saves(&mut self) {
        self.answer_saves = false;
    }

    pub fn life(&mut self, l: Life) {
        self.step(Msg::Life(l));
    }

    pub fn input(&mut self, i: Input) {
        self.step(Msg::Input(i));
    }

    pub fn command(&mut self, c: Command, t: Target) {
        self.step(Msg::Command { cmd: c, target: t });
    }

    /// Plays the executor answering request `req`.
    pub fn reply(&mut self, req: CancelKey, r: Reply) {
        self.step(Msg::Io(IoReply { key: req, body: r }));
    }

    pub fn fire(&mut self, id: TimerId) {
        self.step(Msg::Timer(id));
    }

    /// Runs the latest pure job asked under `req` inline and feeds its result back.
    pub fn run_compute(&mut self, req: CancelKey) {
        let job = self
            .computes
            .remove(&req)
            .unwrap_or_else(|| panic!("no compute job pending for {req:?}"));
        self.reply(req, job.run());
    }

    pub fn advance_ms(&mut self, ms: u64) {
        self.mono_ms += ms;
        self.now = UtcTicks(self.now.0 + ms as i64 * 10_000);
    }

    /// The picture behind a cell's `image` key, as the bridge looks it up.
    pub fn pixels(&self, key: usize) -> Option<Pixels> {
        view::pixels(&self.app, key)
    }

    /// What was asked since the last `take_effects`, left in place.
    pub fn effects(&self) -> &[Effect] {
        &self.effects
    }

    pub fn take_effects(&mut self) -> Effects {
        Effects(std::mem::take(&mut self.effects))
    }

    /// The icon and thumbnail requests and cancellations made so far.
    pub fn take_pictures(&mut self) -> Effects {
        Effects(std::mem::take(&mut self.pictures))
    }

    pub fn view(&self) -> AppView {
        view::project(&self.app)
    }

    /// The rows of an app menu opened on `target`, as (label, checked, enabled); separators
    /// are left out and a submenu's rows follow its own.
    pub fn menu(&self, id: MenuId, target: Target) -> Vec<(String, bool, bool)> {
        fn flat(rows: Vec<MenuRowView>, out: &mut Vec<(String, bool, bool)>) {
            for row in rows {
                match row {
                    MenuRowView::Item {
                        label,
                        checked,
                        enabled,
                        ..
                    } => out.push((label, checked, enabled)),
                    MenuRowView::Separator => {}
                    MenuRowView::Submenu { rows, .. } => flat(rows, out),
                }
            }
        }
        let mut out = Vec::new();
        flat(view::menu(&self.app, id, target).rows, &mut out);
        out
    }

    /// Whether each top-level row of an app menu has a picture, in order.
    pub fn menu_pictures(&self, id: MenuId, target: Target) -> Vec<bool> {
        let rows = view::menu(&self.app, id, target).rows.into_iter();
        rows.filter_map(|row| match row {
            MenuRowView::Item { image, .. } => Some(image.is_some()),
            _ => None,
        })
        .collect()
    }

    /// Whether `cmd` would run now for `target` (its grey-out rule and not already running).
    pub fn enabled(&self, cmd: Command, target: Target) -> bool {
        crate::command::enabled(&self.app, cmd, target)
    }

    // What the user sees in the active tab, read through `view()` only.

    /// The active pane's item area.
    pub fn area(&self) -> ItemAreaView {
        let view = self.view();
        let pane = view.panes.into_iter().find(|p| p.active);
        pane.expect("one pane is active").area
    }

    /// The active pane's drawn cells.
    pub fn cells(&self) -> Vec<CellView> {
        self.area().cells
    }

    /// Names of the drawn entries, in screen order.
    pub fn names(&self) -> Vec<String> {
        let cells = self.cells().into_iter();
        cells
            .filter(|c| c.kind == CellKind::Entry)
            .map(|c| c.name)
            .collect()
    }

    /// Names of the drawn entries that are selected, in screen order.
    pub fn selected(&self) -> Vec<String> {
        let cells = self.cells().into_iter();
        cells
            .filter(|c| c.kind == CellKind::Entry && c.selected)
            .map(|c| c.name)
            .collect()
    }

    pub fn focused(&self) -> Option<String> {
        self.cells().into_iter().find(|c| c.focused).map(|c| c.name)
    }

    /// Drawn group headers: (label, entries in the group, collapsed).
    pub fn headers(&self) -> Vec<(String, usize, bool)> {
        let cells = self.cells().into_iter();
        cells
            .filter_map(|c| match c.kind {
                CellKind::GroupHeader {
                    label,
                    count,
                    collapsed,
                } => Some((label, count, collapsed)),
                CellKind::Entry => None,
            })
            .collect()
    }

    /// Left text of the active pane's status bar.
    pub fn status(&self) -> String {
        self.status_bar().left
    }

    /// The active pane's status bar.
    pub fn status_bar(&self) -> StatusBarView {
        let panes = self.view().panes;
        let active = panes
            .into_iter()
            .find(|p| p.active)
            .expect("a pane is active");
        active.status
    }

    // Playing the executor for a whole open.

    /// The latest request of the active tab in `slot` if it was asked after request `since`.
    fn latest_after(&self, since: u64, slot: Slot) -> Option<CancelKey> {
        let (at, key) = *self.latest.get(&(Owner::Tab(self.active_tab()), slot))?;
        (at > since).then_some(key)
    }

    /// Answers the view-state read the active tab is waiting on and returns the key of the
    /// enumeration that follows.
    pub fn answer_view(&mut self, view: Option<FolderView>) -> CancelKey {
        let key = self
            .latest_after(0, Slot::ViewState)
            .expect("an open is waiting for its view state");
        let before = self.requests;
        self.reply(key, Reply::FolderView(view));
        self.latest_after(before, Slot::Enumerate)
            .expect("the view state starts the enumeration")
    }

    /// Sends `entries` as the executor batches them (1, then 256 each) and ends the stream.
    /// The executor sorts inside a batch; pass them in the order they should arrive.
    pub fn list(&mut self, en: CancelKey, entries: Vec<Arc<Entry>>) {
        let mut rest = entries.as_slice();
        let mut size = 1;
        while !rest.is_empty() {
            let (batch, tail) = rest.split_at(size.min(rest.len()));
            self.reply(en, Reply::Batch(batch.to_vec()));
            rest = tail;
            size = 256;
        }
        self.reply(en, Reply::End(Ok(())));
    }

    /// Runs the compute job the active tab asked for, if one is pending.
    pub fn settle(&mut self) {
        if let Some(key) = self.latest_after(0, Slot::Compute) {
            if self.computes.contains_key(&key) {
                self.run_compute(key);
            }
        }
    }

    /// The open the active tab is in the middle of, played to its end: no remembered view,
    /// `entries` listed, the final sort or merge run.
    pub fn serve(&mut self, entries: Vec<Arc<Entry>>) {
        let en = self.answer_view(None);
        self.list(en, entries);
        self.settle();
    }

    /// Types `path` into the address bar, presses Enter and serves the open.
    pub fn open(&mut self, path: &str, entries: Vec<Arc<Entry>>) {
        let tab = self.active_tab();
        self.input(Input::AddressSubmit {
            tab,
            text: path.into(),
        });
        self.serve(entries);
    }

    /// One watch group for the active tab's current watch, applied to the end: the changed
    /// names are read back as `found` (a name not in `found` is gone), then merged.
    pub fn change(&mut self, changes: Vec<FolderChange>, found: Vec<Arc<Entry>>) {
        let watch = self.watch_key();
        let before = self.requests;
        self.reply(watch, Reply::Changes(changes));
        if let Some(stat) = self.latest_after(before, Slot::Stat) {
            self.answer_stat(stat, &found);
        }
        self.settle();
    }

    /// Answers a single-entry read: each asked name gets its row from `found`, or "not there".
    pub fn answer_stat(&mut self, stat: CancelKey, found: &[Arc<Entry>]) {
        let answers = self
            .stat_names
            .iter()
            .map(|n| {
                let name = Name::new(n.clone());
                (n.clone(), found.iter().find(|e| e.name == name).cloned())
            })
            .collect();
        self.reply(stat, Reply::Stat(answers));
    }

    /// Key of the watch the active tab's current open asked for.
    pub fn watch_key(&self) -> CancelKey {
        let tab = self.app.ws.active_pane().active_tab();
        update::tab_key(tab.id, Slot::Watch, tab.nav.gen.0)
    }

    // The user's hands, through the same `Msg`s the bridge sends.

    /// A key press with focus in `zone` of the active pane; `text` is what the key typed.
    pub fn key(&mut self, zone: Zone, mods: Mods, vk: Vk, text: Option<char>) {
        let pane = self.app.ws.active;
        self.input(Input::Key {
            zone,
            in_pane: Some(pane),
            chord: Chord { vk, mods },
            text,
        });
    }

    /// Types `text` into the list, one key per character.
    pub fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.key(Zone::List, Mods::default(), Vk(0), Some(c));
        }
    }

    pub fn pointer(&mut self, ev: PointerEv) {
        let tab = self.active_tab();
        self.input(Input::Pointer { tab, ev });
    }

    /// Item-area rectangle (viewport coordinates) of the drawn entry `name`.
    pub fn cell(&self, name: &str) -> Option<Rect> {
        let offset = self.area().offset;
        let cell = self
            .cells()
            .into_iter()
            .find(|c| c.kind == CellKind::Entry && c.name == name)?;
        Some(Rect {
            x: cell.rect.x - offset.0,
            y: cell.rect.y - offset.1,
            ..cell.rect
        })
    }

    /// A press and release of the left button at `at`, the list already focused.
    pub fn click_at(&mut self, at: Point, mods: Mods) {
        self.pointer(PointerEv::Down {
            at,
            button: Button::Left,
            mods,
            list_had_focus: true,
        });
        self.pointer(PointerEv::Up {
            at,
            button: Button::Left,
            mods,
            screen: (0, 0),
        });
    }

    /// A click inside `name`'s cell. Consecutive clicks land a few pixels apart so that they
    /// never count as a double click.
    pub fn click(&mut self, name: &str, mods: Mods) {
        let rect = self
            .cell(name)
            .unwrap_or_else(|| panic!("{name} is not drawn"));
        self.clicks += 1;
        let nudge = if self.clicks.is_multiple_of(2) {
            0.0
        } else {
            6.0
        };
        let at = Point {
            x: rect.x + 2.0 + nudge,
            y: rect.y + rect.h / 2.0,
        };
        self.click_at(at, mods);
    }

    /// Selects exactly `names` by clicking the first and Ctrl+clicking the rest; the last one
    /// is the anchor and the focus.
    pub fn select(&mut self, names: &[&str]) {
        for (i, n) in names.iter().enumerate() {
            let mods = Mods {
                ctrl: i > 0,
                ..Mods::default()
            };
            self.click(n, mods);
        }
    }

    /// Moves the focus to `name` and leaves the selection alone (Ctrl+arrow steps).
    pub fn focus(&mut self, name: &str) {
        let step = match self.area().mode {
            ViewMode::Details | ViewMode::List => Move::Down,
            ViewMode::Tiles | ViewMode::LargeIcons => Move::Right,
        };
        let focus_only = |m| Command::MoveFocus(m, Extend::FocusOnly);
        self.command(focus_only(Move::Home), Target::Active);
        for _ in 0..self.names().len() {
            if self.focused().as_deref() == Some(name) {
                return;
            }
            self.command(focus_only(step), Target::Active);
        }
    }

    /// A click on the group header labelled `label`; with none drawn, nothing is clicked.
    pub fn toggle_group(&mut self, label: &str) {
        let offset = self.area().offset;
        let header = self
            .cells()
            .into_iter()
            .find(|c| matches!(&c.kind, CellKind::GroupHeader { label: l, .. } if l == label));
        if let Some(cell) = header {
            let at = Point {
                x: cell.rect.x - offset.0 + 2.0,
                y: cell.rect.y - offset.1 + cell.rect.h / 2.0,
            };
            self.click_at(at, Mods::default());
        }
    }

    /// Plays the executor after a tab came in front: every watch let go so far has ended,
    /// and the open the tab then starts, if it starts one, lists `entries`.
    pub fn finish_switch(&mut self, entries: Vec<Arc<Entry>>) {
        let ended: Vec<CancelKey> = self
            .effects
            .iter()
            .filter_map(|e| match e {
                Effect::Cancel(k) if k.slot == Slot::Watch => Some(*k),
                _ => None,
            })
            .collect();
        for watch in ended {
            self.reply(watch, Reply::Released);
        }
        let opening = &self.app.ws.active_pane().active_tab().nav.phase;
        if matches!(opening, OpenPhase::LoadingView { .. }) {
            self.serve(entries);
        }
    }

    /// The global state as a save would write it now: the window loses activation and the
    /// save it asks for is read.
    pub fn saved(&mut self) -> GlobalViewState {
        let before = self.effects.len();
        self.life(Life::WindowDeactivated);
        let asked = self.effects.split_off(before);
        let state = asked.into_iter().find_map(|e| match e {
            Effect::Io(r) => match r.job {
                Job::SaveGlobal(state) => Some(state),
                _ => None,
            },
            _ => None,
        });
        state.expect("a window that lost activation saves what changed")
    }

    /// The active tab leaves the screen: `Ctrl+T` puts a new tab in front of it. Returns the
    /// watch it let go of, if it held one.
    pub fn pause(&mut self) -> Option<CancelKey> {
        let tab = self.active_tab();
        let before = self.effects.len();
        self.command(Command::NewTab, Target::Active);
        self.paused = Some(tab);
        released(&self.effects[before..], tab)
    }

    /// The paused tab is clicked and comes back on screen.
    pub fn resume(&mut self) {
        let tab = self.paused.take().expect("a tab was paused");
        self.command(Command::ActivateTab, Target::Tab(tab));
    }

    /// The active tab is closed from its menu, after `Ctrl+T` gave the pane a second tab (a
    /// pane's last tab does not close).
    pub fn close(&mut self) {
        let tab = self.active_tab();
        self.command(Command::NewTab, Target::Active);
        self.command(Command::CloseTab, Target::Tab(tab));
    }

    /// The settings panel's "show hidden items" check box.
    pub fn set_show_hidden(&mut self, show: bool) {
        self.input(Input::SettingCheck {
            key: "showHiddenItems",
            checked: show,
        });
    }
}
