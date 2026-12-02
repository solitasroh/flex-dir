//! Measurement, not a pass/fail test: what the reducer pays per message while a folder of
//! 100,000 entries opens, flat and grouped by each key. Run in release and read the table:
//!
//!   cargo test --release -p flexdir-core --test s03_06_grouped_open_perf -- --ignored --nocapture
//!
//! Timed: `update::step` alone, per message. The executor's listing and the worker's sort are
//! outside; the sort is timed separately for scale. The last block times, on the full sorted
//! list, the two things a grouped rebuild is made of (one label per entry, the header and slot
//! lists), which is what a step is bounded by when it rebuilds them all.
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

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
use flexdir_core::view::{self, CellKind};
use flexdir_core::viewmode::{self, ViewMode, Viewport};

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

struct Timed {
    /// (what, entries listed when it ran, time)
    steps: Vec<(&'static str, usize, Duration)>,
    worker: Duration,
    /// Drawn group headers after the open: (label, count).
    headers: Vec<(String, usize)>,
}

impl Timed {
    fn max_step(&self) -> (&'static str, usize, Duration) {
        *self.steps.iter().max_by_key(|s| s.2).expect("steps ran")
    }
    fn total(&self) -> Duration {
        self.steps.iter().map(|s| s.2).sum()
    }
    fn over(&self, limit: Duration) -> usize {
        self.steps.iter().filter(|s| s.2 > limit).count()
    }
}

fn request(effects: Vec<Effect>, slot: Slot) -> (CancelKey, Job) {
    let io = effects.into_iter().find_map(|e| match e {
        Effect::Io(r) if r.key.slot == slot => Some((r.key, r.job)),
        _ => None,
    });
    io.unwrap_or_else(|| panic!("the core asked for no {slot:?}"))
}

/// One open of the 100,000-entry folder, grouped by `group`, with every step timed.
fn open(all: &[Arc<Entry>], group: Option<SortKey>) -> Timed {
    let culture = culture();
    let mut app = App::new(Settings::default());
    let mut steps = Vec::new();
    let mut step = |app: &mut App, what: &'static str, listed: usize, msg: Msg| {
        let env = Env {
            now: NOW,
            mono_ms: 1,
            tz: &Utc,
            culture: &culture,
            double_click_ms: 500,
            drag_threshold: (4.0, 4.0),
            profile_folder: None,
            state_folder: None,
            version: "0.0.0-perf",
        };
        let started = Instant::now();
        let effects = update::step(app, msg, &env);
        steps.push((what, listed, started.elapsed()));
        effects
    };
    let reply = |key, body| Msg::Io(IoReply { key, body });

    let viewport = Viewport {
        size: (1000.0, 600.0),
        offset: (0.0, 0.0),
    };
    step(
        &mut app,
        "viewport",
        0,
        Msg::Input(Input::Viewport { tab: TAB, viewport }),
    );
    let asked = step(
        &mut app,
        "submit",
        0,
        Msg::Input(Input::AddressSubmit {
            tab: TAB,
            text: "C:\\big".into(),
        }),
    );
    let (view_key, _) = request(asked, Slot::ViewState);
    let remembered = FolderView::new(
        ViewMode::Details,
        SortSpec::name_ascending(),
        group,
        Vec::new(),
    );
    let asked = step(
        &mut app,
        "view",
        0,
        reply(view_key, Reply::FolderView(Some(remembered))),
    );
    let (listing, job) = request(asked, Slot::Enumerate);
    let Job::Enumerate { prep, .. } = job else {
        panic!("the enumerate slot carries a listing job");
    };

    // The executor's batching: 1, then 256 each, each sorted within itself.
    let (mut rest, mut size, mut listed) = (all, 1, 0);
    while !rest.is_empty() {
        let (batch, tail) = rest.split_at(size.min(rest.len()));
        let mut batch = batch.to_vec();
        prep.order.sort(&mut batch);
        listed += batch.len();
        step(
            &mut app,
            "batch",
            listed,
            reply(listing, Reply::Batch(batch)),
        );
        rest = tail;
        size = 256;
    }
    let asked = step(&mut app, "end", listed, reply(listing, Reply::End(Ok(()))));
    let (sort_key, job) = request(asked, Slot::Compute);
    let Job::Compute(job) = job else {
        panic!("the compute slot carries a compute job");
    };
    let started = Instant::now();
    let sorted = job.run();
    let worker = started.elapsed();
    step(&mut app, "sorted", listed, reply(sort_key, sorted));

    // The work happened: every entry is listed, and the screen shows the groups of it.
    let projected = view::project(&app);
    assert_eq!(projected.panes[0].status.left, "항목 100,000개");
    let cells = &projected.panes[0].area.cells;
    assert!(cells.len() > 10, "rows are drawn");
    let headers = cells
        .iter()
        .filter_map(|c| match &c.kind {
            CellKind::GroupHeader { label, count, .. } => Some((label.clone(), *count)),
            CellKind::Entry => None,
        })
        .collect();
    Timed {
        steps,
        worker,
        headers,
    }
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
fn s03_06_opening_100k_entries_flat_and_grouped() {
    let all = entries();
    let groups = [
        ("none", None),
        ("name", Some(SortKey::Name)),
        ("size", Some(SortKey::Size)),
        ("type", Some(SortKey::Type)),
        ("modified", Some(SortKey::Modified)),
    ];
    // Interleaved, so warm-up and drift fall on every group alike.
    let mut runs: Vec<Vec<Timed>> = groups.iter().map(|_| Vec::new()).collect();
    for _ in 0..RUNS {
        for (i, (_, group)) in groups.iter().enumerate() {
            runs[i].push(open(&all, *group));
        }
    }

    let build = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    println!("build: {build}; entries {ENTRIES}; runs {RUNS}; ms as median (min..max)");
    println!(
        "{:<9} {:>26} {:>30} {:>11} {:>26}",
        "group", "max step", "sum of steps", "steps >4ms", "worker job"
    );
    for ((label, _), runs) in groups.iter().zip(&runs) {
        let col =
            |pick: &dyn Fn(&Timed) -> Duration| spread(runs.iter().map(|t| ms(pick(t))).collect());
        let over = runs.iter().map(|t| t.over(Duration::from_millis(4))).max();
        println!(
            "{:<9} {:>26} {:>30} {:>11} {:>26}",
            label,
            col(&|t| t.max_step().2),
            col(&|t| t.total()),
            over.unwrap_or(0),
            col(&|t| t.worker),
        );
        let (what, listed, _) = runs[0].max_step();
        let shown: Vec<String> = runs[0]
            .headers
            .iter()
            .take(3)
            .map(|(l, n)| format!("{l} ({n})"))
            .collect();
        println!(
            "          slowest step: {what} with {listed} listed; first headers drawn: {}",
            shown.join(", ")
        );
    }

    println!("one full grouped rebuild on the sorted list, ms:");
    for (label, key) in &groups[1..] {
        let key = key.expect("a group key");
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
        let (headers, slots) = viewmode::group_slots(&labels, &HashSet::new());
        let slotting = started.elapsed();
        println!(
            "  {label:<9} labels {:7.3}  headers+slots {:7.3}  ({} groups, {} slots)",
            ms(labelling),
            ms(slotting),
            headers.len(),
            slots.len()
        );
    }
}
