//! Measurement, not a pass/fail test: what the UI thread pays while a folder of 100,000
//! entries opens, flat and grouped. Run in release and read the table:
//!
//!   cargo test --release -p flexdir --test perf_100k -- --ignored --nocapture
//!
//! Timed on the UI thread's side of the open, per message: one reducer step, one projection,
//! one `Bridge::sync` (Slint property and model writes; drawing is not included). The
//! executor's part (reading the folder) and the worker's sort are outside; the sort is timed
//! separately for scale.
use std::sync::Arc;
use std::time::{Duration, Instant};

use flexdir::bridge::Bridge;
use flexdir::ui::Main;
use flexdir_core::effect::{CancelKey, Effect, IoReply, Job, Reply, Slot};
use flexdir_core::item::{
    group_label, with_group_key, Culture, Entry, Flags, RowTexts, TimeZone, UtcTicks,
};
use flexdir_core::msg::{Input, Msg};
use flexdir_core::persist::FolderView;
use flexdir_core::settings::Settings;
use flexdir_core::sort::{ItemOrder, SortKey, SortSpec};
use flexdir_core::state::{App, TabId};
use flexdir_core::text::WStr;
use flexdir_core::update::{self, Env};
use flexdir_core::view;
use flexdir_core::viewmode::{self, ViewMode, Viewport};
use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use slint::{ComponentHandle, LogicalSize};

const ENTRIES: usize = 100_000;
const RUNS: usize = 5;
const TAB: TabId = TabId(2);
const NOW: UtcTicks = UtcTicks(639_028_224_000_000_000);
const TICKS_PER_HOUR: i64 = 36_000_000_000;
const EXTENSIONS: [&str; 12] = [
    "csv", "txt", "md", "png", "pdf", "zip", "rs", "toml", "json", "log", "xlsx", "bin",
];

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

/// Rows as an executor hands them over: names of mixed first letters and types, sizes from
/// bytes to gigabytes, times spread over the last two years.
fn entries() -> Vec<Arc<Entry>> {
    let text: Arc<str> = Arc::from("12 KB");
    (0..ENTRIES)
        .map(|i| {
            let letter = (b'a' + (i % 26) as u8) as char;
            let name = format!("{letter}-file-{i:06}.{}", EXTENSIONS[i % EXTENSIONS.len()]);
            let size = ((i as i64 * 7919) % 30) * 150_000_000 + i as i64;
            let modified = UtcTicks(NOW.0 - (i as i64 % 17_000) * TICKS_PER_HOUR);
            let texts = RowTexts {
                size: text.clone(),
                modified: text.clone(),
                type_name: text.clone(),
            };
            Arc::new(Entry::new(
                WStr::from(name.as_str()),
                size,
                Some(modified),
                Flags::NONE,
                texts,
            ))
        })
        .collect()
}

#[derive(Default)]
struct Timed {
    /// (what, entries listed when it ran, time)
    steps: Vec<(&'static str, usize, Duration)>,
    projects: Vec<Duration>,
    syncs: Vec<Duration>,
    worker_sort: Duration,
}

impl Timed {
    fn max_step(&self) -> (&'static str, usize, Duration) {
        *self.steps.iter().max_by_key(|s| s.2).expect("steps ran")
    }
    fn total_steps(&self) -> Duration {
        self.steps.iter().map(|s| s.2).sum()
    }
    /// Longest step among the batches that arrived with about `listed` entries in.
    fn batch_near(&self, listed: usize) -> Duration {
        let near = self
            .steps
            .iter()
            .filter(|s| s.0 == "batch" && s.1.abs_diff(listed) <= 256 * 5);
        near.map(|s| s.2).max().unwrap_or_default()
    }
}

struct Open<'a> {
    app: App,
    bridge: &'a Bridge,
    culture: Culture,
    timed: Timed,
    listed: usize,
}

impl Open<'_> {
    fn step(&mut self, what: &'static str, msg: Msg) -> Vec<Effect> {
        let env = Env {
            now: NOW,
            mono_ms: 1,
            tz: &Utc,
            culture: &self.culture,
            double_click_ms: 500,
            drag_threshold: (4.0, 4.0),
            profile_folder: None,
            state_folder: None,
            version: "0.0.0-perf",
        };
        let started = Instant::now();
        let effects = update::step(&mut self.app, msg, &env);
        self.timed
            .steps
            .push((what, self.listed, started.elapsed()));

        let started = Instant::now();
        let projected = view::project(&self.app);
        self.timed.projects.push(started.elapsed());
        let started = Instant::now();
        self.bridge.sync(&projected);
        self.timed.syncs.push(started.elapsed());
        effects
    }

    fn reply(&mut self, what: &'static str, key: CancelKey, body: Reply) -> Vec<Effect> {
        self.step(what, Msg::Io(IoReply { key, body }))
    }
}

fn request(effects: Vec<Effect>, slot: Slot) -> (CancelKey, Job) {
    let io = effects.into_iter().find_map(|e| match e {
        Effect::Io(r) if r.key.slot == slot => Some((r.key, r.job)),
        _ => None,
    });
    io.unwrap_or_else(|| panic!("the core asked for no {slot:?}"))
}

/// One open of the 100,000-entry folder, grouped by `group`, with every message timed.
fn open(bridge: &Bridge, ui: &Main, all: &[Arc<Entry>], group: Option<SortKey>) -> Timed {
    let mut o = Open {
        app: App::new(Settings::default()),
        bridge,
        culture: culture(),
        timed: Timed::default(),
        listed: 0,
    };
    o.step(
        "viewport",
        Msg::Input(Input::Viewport {
            tab: TAB,
            viewport: Viewport {
                size: (1000.0, 600.0),
                offset: (0.0, 0.0),
            },
        }),
    );
    let asked = o.step(
        "submit",
        Msg::Input(Input::AddressSubmit {
            tab: TAB,
            text: "C:\\big".into(),
        }),
    );
    let (view_key, _) = request(asked, Slot::ViewState);
    let view = FolderView::new(
        ViewMode::Details,
        SortSpec::name_ascending(),
        group,
        Vec::new(),
    );
    let asked = o.reply("view", view_key, Reply::FolderView(Some(view)));
    let (listing, job) = request(asked, Slot::Enumerate);
    let Job::Enumerate { prep, .. } = job else {
        panic!("the enumerate slot carries a listing job");
    };
    assert_eq!(
        prep.order.sort,
        with_group_key(&SortSpec::name_ascending(), group)
    );

    // The executor's batching: 1, then 256 each, each sorted within itself.
    let mut rest = all;
    let mut size = 1;
    while !rest.is_empty() {
        let (batch, tail) = rest.split_at(size.min(rest.len()));
        let mut batch = batch.to_vec();
        prep.order.sort(&mut batch);
        o.listed += batch.len();
        o.reply("batch", listing, Reply::Batch(batch));
        rest = tail;
        size = 256;
    }
    let asked = o.reply("end", listing, Reply::End(Ok(())));
    let (sort_key, job) = request(asked, Slot::Compute);
    let Job::Compute(job) = job else {
        panic!("the compute slot carries a compute job");
    };
    let started = Instant::now();
    let sorted = job.run();
    o.timed.worker_sort = started.elapsed();
    o.reply("sorted", sort_key, sorted);

    // The work happened: every entry is listed and the screen shows rows of it.
    let projected = view::project(&o.app);
    assert_eq!(projected.panes[0].status.left, "항목 100,000개");
    assert!(projected.panes[0].area.cells.len() > 10);
    assert_eq!(ui.get_pane0().status_left, "항목 100,000개");
    assert_eq!(
        ui.get_pane0().content_height,
        projected.panes[0].area.content_size.1
    );
    o.timed
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// Median and range over the runs.
fn spread(mut values: Vec<f64>) -> String {
    values.sort_by(f64::total_cmp);
    format!(
        "{:8.3} ({:.3}..{:.3})",
        values[values.len() / 2],
        values[0],
        values[values.len() - 1]
    )
}

#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn opening_100k_entries_flat_and_grouped() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .expect("one backend per test thread");
    let ui = Main::new().expect("the window builds");
    let bridge = Bridge::new(&ui);
    ui.window().set_size(LogicalSize::new(1300.0, 760.0));
    ui.show().expect("the window shows");
    let all = entries();

    println!(
        "build: {}",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    println!("entries {ENTRIES}, runs {RUNS}; ms as median (min..max) over the runs");
    println!(
        "{:<10} {:>28} {:>28} {:>28} {:>28} {:>28}",
        "group", "max step", "sum of steps", "max project", "max sync", "worker sort"
    );
    let groups = [
        ("none", None),
        ("name", Some(SortKey::Name)),
        ("size", Some(SortKey::Size)),
        ("type", Some(SortKey::Type)),
        ("modified", Some(SortKey::Modified)),
    ];
    for (label, group) in groups {
        let runs: Vec<Timed> = (0..RUNS).map(|_| open(&bridge, &ui, &all, group)).collect();
        let col =
            |pick: &dyn Fn(&Timed) -> Duration| spread(runs.iter().map(|t| ms(pick(t))).collect());
        println!(
            "{:<10} {:>28} {:>28} {:>28} {:>28} {:>28}",
            label,
            col(&|t| t.max_step().2),
            col(&|t| t.total_steps()),
            col(&|t| t.projects.iter().copied().max().unwrap_or_default()),
            col(&|t| t.syncs.iter().copied().max().unwrap_or_default()),
            col(&|t| t.worker_sort),
        );
        let (what, listed, _) = runs[0].max_step();
        println!(
            "           slowest step: {what} with {listed} listed; batch step near 25k/50k/100k listed: {:.3} / {:.3} / {:.3} ms",
            ms(runs[0].batch_near(25_000)),
            ms(runs[0].batch_near(50_000)),
            ms(runs[0].batch_near(ENTRIES)),
        );
    }

    // What a grouped batch step is made of, on the full list: one label per entry, then the
    // header and slot lists from those labels.
    for (label, key) in [
        ("name", SortKey::Name),
        ("size", SortKey::Size),
        ("type", SortKey::Type),
        ("modified", SortKey::Modified),
    ] {
        let mut sorted = all.clone();
        let order = ItemOrder {
            sort: with_group_key(&SortSpec::name_ascending(), Some(key)),
            folders_first: true,
            by_location: None,
        };
        order.sort(&mut sorted);
        let started = Instant::now();
        let labels: Vec<WStr> = sorted
            .iter()
            .map(|e| group_label(e, key, NOW, &Utc))
            .collect();
        let labelling = started.elapsed();
        let started = Instant::now();
        let (headers, slots) = viewmode::group_slots(&labels, &Default::default());
        let slotting = started.elapsed();
        println!(
            "parts, group by {label:<8}: {ENTRIES} labels {:.3} ms, slots {:.3} ms ({} headers, {} slots)",
            ms(labelling),
            ms(slotting),
            headers.len(),
            slots.len()
        );
    }
}
