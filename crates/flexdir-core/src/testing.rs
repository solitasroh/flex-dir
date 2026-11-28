//! The scenario test harness (design §5.1). The test plays the executor: it takes the effects
//! the core asked for and feeds back the replies it wants. No fake objects.
//!
//! Behind the `testing` feature so other crates' tests can drive the same reducer.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use crate::command::Command;
use crate::effect::{CancelKey, ComputeJob, Effect, IoReply, Job, Owner, Reply, Slot};
use crate::item::{format, Culture, Entry, Flags, FolderChange, RowTexts, TimeZone, UtcTicks};
use crate::location::Location;
use crate::msg::{Input, Msg, Target, TimerId};
use crate::persist::FolderView;
use crate::settings::Settings;
use crate::state::{App, Tab, TabId};
use crate::text::{Name, WStr};
use crate::update::{self, io, listing, nav, watch, Env, Out};
use crate::view::{self, AppView, CellKind, CellView};
use crate::viewmode::Viewport;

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
    pub fn timer(&self) -> Option<(TimerId, Duration)> {
        self.0.iter().rev().find_map(|e| match e {
            Effect::Timer { id, after } => Some((*id, *after)),
            _ => None,
        })
    }
}

pub struct Harness {
    app: App,
    now: UtcTicks,
    mono_ms: u64,
    culture: Culture,
    effects: Vec<Effect>,
    /// Latest compute job per key, as the executor's "latest wins" keeps it.
    computes: HashMap<CancelKey, ComputeJob>,
    /// Latest request per tab and slot, with its position in the order of all requests.
    latest: HashMap<(Owner, Slot), (u64, CancelKey)>,
    /// Names the latest `Stat` job asked for.
    stat_names: Vec<WStr>,
    requests: u64,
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
            computes: HashMap::new(),
            latest: HashMap::new(),
            stat_names: Vec::new(),
            requests: 0,
        };
        let tab = h.active_tab();
        h.input(Input::Viewport {
            tab,
            viewport: Viewport {
                size: (800.0, 9_600.0),
                offset: (0.0, 0.0),
            },
        });
        h
    }

    pub fn active_tab(&self) -> TabId {
        self.app.ws.active_pane().active
    }

    fn act(&mut self, f: impl FnOnce(&mut App, &Env, &mut Out)) {
        let env = Env {
            now: self.now,
            mono_ms: self.mono_ms,
            tz: &Utc,
            culture: &self.culture,
            double_click_ms: 500,
            drag_threshold: (4.0, 4.0),
            profile_folder: None,
            state_folder: None,
            version: "0.0.0-test",
        };
        let mut out = Out::default();
        f(&mut self.app, &env, &mut out);
        for e in &out.0 {
            let Effect::Io(r) = e else { continue };
            self.requests += 1;
            self.latest
                .insert((r.key.owner, r.key.slot), (self.requests, r.key));
            match &r.job {
                Job::Compute(job) => {
                    self.computes.insert(r.key, job.clone());
                }
                Job::Stat { names, .. } => self.stat_names = names.clone(),
                _ => {}
            }
        }
        self.effects.append(&mut out.0);
    }

    fn step(&mut self, msg: Msg) {
        self.act(|app, env, out| out.0 = update::step(app, msg, env));
    }

    fn on_tab(&mut self, f: impl FnOnce(&mut Tab, &Env, &mut Out)) {
        let active = self.active_tab();
        self.act(|app, env, out| {
            let (tab, _) = io::tab_mut(app, active).expect("the active tab exists");
            f(tab, env, out)
        });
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

    pub fn take_effects(&mut self) -> Effects {
        Effects(std::mem::take(&mut self.effects))
    }

    pub fn view(&self) -> AppView {
        view::project(&self.app)
    }

    // What the user sees in the active tab, read through `view()` only.

    fn cells(&self) -> Vec<CellView> {
        let view = self.view();
        let pane = view.panes.into_iter().find(|p| p.active);
        pane.expect("one pane is active").area.cells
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

    /// Left text of the status bar.
    pub fn status(&self) -> String {
        self.view().status.left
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

    // Stand-ins for input and tab handling that other update modules own. Each does what
    // that module will do to this tab's state, through the same area functions.

    /// Selects exactly `names`; the last one is the anchor.
    pub fn select(&mut self, names: &[&str]) {
        self.on_tab(|tab, env, _| {
            tab.inter.selection.clear();
            for (i, n) in names.iter().enumerate() {
                let name = Name::new(WStr::from(*n));
                if i == 0 {
                    tab.inter.selection.select_single(&name);
                } else {
                    tab.inter.selection.toggle(&name);
                }
            }
            nav::refresh_status(tab, env.culture);
        });
    }

    pub fn focus(&mut self, name: &str) {
        self.on_tab(|tab, _, _| tab.inter.focus = Some(Name::new(WStr::from(name))));
    }

    /// A restored background tab: a folder to open on first activation, not listed yet.
    pub fn set_pending(&mut self, folder: Location) {
        self.on_tab(|tab, _, _| tab.nav.pending = Some(folder));
    }

    /// Click on a group header.
    pub fn toggle_group(&mut self, label: &str) {
        self.on_tab(|tab, env, out| listing::toggle_group(tab, &WStr::from(label), env, out));
    }

    /// The tab leaves the screen. Returns the watch it let go of, if it held one.
    pub fn pause(&mut self) -> Option<CancelKey> {
        let mut released = None;
        self.on_tab(|tab, _, out| released = watch::pause(tab, out));
        released
    }

    /// The tab comes back on screen once `release` (a leaving tab's watch) has ended.
    pub fn resume_after(&mut self, release: Option<CancelKey>) {
        self.on_tab(|tab, _, out| nav::open_after(tab, release, out));
    }

    /// The tab is closed (spec 03 §27); the tab list itself is left alone.
    pub fn close(&mut self) {
        self.on_tab(|tab, _, out| nav::dispose(tab, out));
    }

    /// The "show hidden items" setting changed.
    pub fn set_show_hidden(&mut self, show: bool) {
        self.act(|app, _, out| nav::show_hidden_changed(&mut app.ws, show, out));
    }
}
