//! The executor with the real reducer against real folders under the temp directory. No
//! window: the test is the UI thread, woken through the executor's mailbox like the app is.
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flexdir::exec::Exec;
use flexdir_core::command::{Command, Mods};
use flexdir_core::effect::{
    CancelKey, Effect, Failure, FileOp, IoReply, IoRequest, Job, LaunchOutcome, Owner, Reply, Slot,
};
use flexdir_core::error::ErrorKind;
use flexdir_core::item::{Culture, TimeZone, UtcTicks};
use flexdir_core::location::Location;
use flexdir_core::msg::{Button, DropEffect, DropPoint, Input, Msg, PointerEv, Target, TimerId};
use flexdir_core::settings::{Settings, TerminalChoice};
use flexdir_core::sort::SortKey;
use flexdir_core::state::{App, TabId};
use flexdir_core::text::WStr;
use flexdir_core::update::{self, Env};
use flexdir_core::view::{self, AppView, CellKind, CellView};
use flexdir_core::viewmode::{Point, Viewport};

const LIMIT: Duration = Duration::from_secs(20);
const TAB: TabId = TabId(2);

struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!("flexdir-{}-{n}-{test}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        TempDir(path)
    }

    fn with_files(test: &str, prefix: &str, n: usize) -> TempDir {
        let dir = TempDir::new(test);
        for i in 0..n {
            std::fs::write(dir.0.join(format!("{prefix}{i:04}.txt")), b"x").expect("write");
        }
        dir
    }

    fn text(&self) -> String {
        self.0.display().to_string()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn location(p: &Path) -> Location {
    use std::os::windows::ffi::OsStrExt;
    let units: Vec<u16> = p.as_os_str().encode_wide().collect();
    Location::parse(&units).expect("temp paths parse")
}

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

/// The reducer with the executor behind it. `pump` is the UI thread's wake.
struct Rig {
    app: App,
    exec: Exec,
    woke: Receiver<()>,
    wakes: Arc<AtomicUsize>,
    culture: Culture,
    started: Instant,
    /// Sizes of the listing batches that arrived, with the generation that asked.
    batches: Vec<(u32, usize)>,
    /// Everything that arrived and was not a listing batch.
    others: Vec<IoReply>,
    timers: Vec<TimerId>,
}

impl Rig {
    fn new(state: Option<&TempDir>) -> Rig {
        let (tx, woke) = mpsc::channel();
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        let exec = Exec::new(state.map(|d| location(&d.0)), move || {
            count.fetch_add(1, Ordering::SeqCst);
            let _ = tx.send(());
        });
        let mut rig = Rig {
            app: App::new(Settings::default()),
            exec,
            woke,
            wakes,
            culture: culture(),
            started: Instant::now(),
            batches: Vec::new(),
            others: Vec::new(),
            timers: Vec::new(),
        };
        rig.send(Msg::Input(Input::Viewport {
            tab: TAB,
            viewport: Viewport {
                size: (800.0, 480.0),
                offset: (0.0, 0.0),
            },
        }));
        rig
    }

    fn send(&mut self, msg: Msg) {
        let env = Env {
            now: UtcTicks(639_028_224_000_000_000),
            mono_ms: self.started.elapsed().as_millis() as u64,
            tz: &Utc,
            culture: &self.culture,
            double_click_ms: 500,
            drag_threshold: (4.0, 4.0),
            profile_folder: None,
            state_folder: None,
            version: "0.0.0-test",
        };
        for effect in update::step(&mut self.app, msg, &env) {
            self.exec.submit(effect);
        }
    }

    fn open(&mut self, path: &str) {
        self.send(Msg::Input(Input::AddressSubmit {
            tab: TAB,
            text: path.into(),
        }));
    }

    fn view(&self) -> AppView {
        view::project(&self.app)
    }

    fn status(&self) -> String {
        self.view().panes.remove(0).status.left
    }

    fn names(&self) -> Vec<String> {
        let cells = self.view().panes.remove(0).area.cells;
        cells
            .into_iter()
            .filter(|c| c.kind == CellKind::Entry)
            .map(|c| c.name)
            .collect()
    }

    /// One wake: everything in the mailbox goes through the reducer.
    fn pump(&mut self, wait: Duration) {
        if self.woke.recv_timeout(wait).is_err() {
            return;
        }
        for msg in self.exec.take_mail() {
            match &msg {
                Msg::Io(IoReply {
                    key,
                    body: Reply::Batch(b),
                }) => self.batches.push((key.gen, b.len())),
                Msg::Io(r) => self.others.push(IoReply {
                    key: r.key,
                    body: copy(&r.body),
                }),
                Msg::Timer(id) => self.timers.push(*id),
                _ => {}
            }
            self.send(msg);
        }
    }

    fn pump_until(&mut self, what: &str, done: impl Fn(&Rig) -> bool) {
        let deadline = Instant::now() + LIMIT;
        while !done(self) {
            assert!(
                Instant::now() < deadline,
                "{what}: not within {LIMIT:?}; status {:?}",
                self.status()
            );
            self.pump(Duration::from_millis(50));
        }
    }

    fn pump_for(&mut self, time: Duration) {
        let deadline = Instant::now() + time;
        while Instant::now() < deadline {
            self.pump(Duration::from_millis(20));
        }
    }

    fn close(self) {
        assert!(
            self.exec.shutdown(Duration::from_secs(5)),
            "every executor thread ends within the limit"
        );
    }
}

/// The replies the tests look at, without the listings they carry.
fn copy(body: &Reply) -> Reply {
    match body {
        Reply::Released => Reply::Released,
        Reply::End(r) => Reply::End(r.clone()),
        Reply::FreeSpace(s) => Reply::FreeSpace(*s),
        Reply::FolderView(v) => Reply::FolderView(v.clone()),
        _ => Reply::Bool(true),
    }
}

fn key(slot: Slot, gen: u32) -> CancelKey {
    CancelKey {
        owner: Owner::Tab(TAB),
        slot,
        gen,
    }
}

/// Spec 07 §8 첫 결과, measured: from Enter in the box to the first row on the results list,
/// through the executor, the shell's type names and the reducer. Run in release:
///
///   cargo test --release -p flexdir --test exec first_search_row -- --ignored --nocapture
#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn first_search_row_from_enter_to_the_list() {
    let dir = TempDir::new("first-row");
    for i in 0..2_000 {
        let at = dir.0.join(format!("d{:02}", i % 50)).join(format!("e{i}"));
        std::fs::create_dir_all(&at).expect("create");
        let name = if i % 10 == 0 {
            "needle.txt"
        } else {
            "other.dat"
        };
        std::fs::write(at.join(name), b"x").expect("write");
    }
    let mut times = Vec::new();
    for _ in 0..6 {
        let mut rig = Rig::new(None);
        rig.open(&dir.text());
        rig.pump_until("the listing completes", |r| r.status() == "항목 50개");
        rig.send(Msg::Input(Input::SearchEdit {
            tab: TAB,
            text: "needle".into(),
        }));
        let asked = Instant::now();
        rig.send(Msg::Input(Input::SearchSubmit { tab: TAB }));
        let deadline = asked + LIMIT;
        while rig.names().is_empty() {
            assert!(Instant::now() < deadline, "no first row within {LIMIT:?}");
            rig.pump(Duration::from_millis(1));
        }
        times.push(asked.elapsed());
        rig.pump_until("the search ends", |r| r.status().contains("찾음"));
        rig.close();
    }
    // The first run warms the shell's type-name cache; the middle of the rest is the figure.
    let mut warm = times[1..].to_vec();
    warm.sort();
    println!(
        "first row: cold {:.1} ms, warm middle {:.1} ms (of {:?})",
        times[0].as_secs_f64() * 1000.0,
        warm[warm.len() / 2].as_secs_f64() * 1000.0,
        warm.iter().map(|d| d.as_millis()).collect::<Vec<_>>()
    );
}

/// Spec 07 §4-§5: Enter in the box walks the tree, and each row is keyed by its path below
/// the start folder, shows its own name and folder, and carries the shell's type name.
#[test]
fn a_search_walks_the_tree_and_builds_rows_keyed_by_their_path() {
    let dir = TempDir::new("search");
    for sub in ["", "one", "two\\deep"] {
        let at = dir.0.join(sub);
        std::fs::create_dir_all(&at).expect("create");
        std::fs::write(at.join("same.txt"), b"x").expect("write");
    }
    std::fs::write(dir.0.join("other.md"), b"x").expect("write");
    let mut rig = Rig::new(None);
    rig.open(&dir.text());
    rig.pump_until("the listing completes", |r| r.status() == "항목 4개");
    rig.send(Msg::Input(Input::SearchEdit {
        tab: TAB,
        text: "same".into(),
    }));
    rig.send(Msg::Input(Input::SearchSubmit { tab: TAB }));
    rig.pump_until("the search ends", |r| r.status().contains("찾음"));

    assert_eq!(rig.status(), "3개 찾음 · 폴더 4개 훑음");
    let rows: Vec<(String, String)> = rig
        .cells()
        .into_iter()
        .filter(|c| c.kind == CellKind::Entry)
        .map(|c| (c.name, c.location))
        .collect();
    let mut sorted = rows.clone();
    sorted.sort();
    assert_eq!(
        sorted,
        [
            ("same.txt".to_string(), String::new()),
            ("same.txt".to_string(), "one".to_string()),
            ("same.txt".to_string(), "two\\deep".to_string()),
        ]
    );
    assert!(rig.cells().iter().all(|c| !c.type_name.trim().is_empty()));
    rig.close();
}

#[test]
fn a_folder_of_300_arrives_as_1_256_43_and_ends_sorted_with_free_space() {
    let dir = TempDir::with_files("fill", "f", 300);
    let mut rig = Rig::new(None);
    rig.open(&dir.text());
    rig.pump_until("the listing completes", |r| r.status() == "항목 300개");
    rig.pump_until("free space answers", |r| {
        !r.view().panes[0].status.right.is_empty()
    });

    let sizes: Vec<usize> = rig.batches.iter().map(|(_, n)| *n).collect();
    assert_eq!(sizes, [1, 256, 43]);
    assert_eq!(rig.names()[..3], ["f0000.txt", "f0001.txt", "f0002.txt"]);
    assert!(rig.view().panes[0].status.right.starts_with("여유 공간 "));
    let first = rig.view().panes.remove(0).area.cells.remove(0);
    assert_eq!(first.size, "1 KB");
    assert!(first.modified.starts_with("20"), "{:?}", first.modified);
    rig.close();
}

#[test]
fn opening_another_folder_mid_listing_shows_only_the_second() {
    let big = TempDir::with_files("first", "a", 3000);
    let small = TempDir::with_files("second", "b", 5);
    let mut rig = Rig::new(None);
    // The small folder first, so that `뒤로` can open it again while the big one is being
    // listed: an address is not taken while the open it started still runs.
    rig.open(&small.text());
    rig.pump_until("the small folder completes", |r| r.status() == "항목 5개");
    rig.batches.clear();
    rig.open(&big.text());
    rig.pump_until("the first batch of the big folder", |r| {
        !r.batches.is_empty()
    });
    rig.send(Msg::Command {
        cmd: Command::GoBack,
        target: Target::Active,
    });
    rig.pump_until("the second folder completes", |r| r.status() == "항목 5개");
    rig.pump_for(Duration::from_millis(300));

    assert_eq!(rig.status(), "항목 5개");
    assert!(
        rig.names().iter().all(|n| n.starts_with('b')),
        "{:?}",
        rig.names()
    );
    let from_first: usize = rig
        .batches
        .iter()
        .filter(|(gen, _)| *gen == 2)
        .map(|(_, n)| n)
        .sum();
    assert!(
        from_first < 3000,
        "the first listing was cut short, {from_first} rows came"
    );
    rig.close();
}

#[test]
fn files_created_and_deleted_outside_show_up_through_the_watch() {
    let dir = TempDir::with_files("watch", "w", 2);
    let mut rig = Rig::new(None);
    rig.open(&dir.text());
    rig.pump_until("the listing completes", |r| r.status() == "항목 2개");

    std::fs::write(dir.0.join("new.txt"), b"hello").expect("write");
    rig.pump_until("the new file appears", |r| r.status() == "항목 3개");
    assert_eq!(rig.names(), ["new.txt", "w0000.txt", "w0001.txt"]);

    std::fs::remove_file(dir.0.join("w0000.txt")).expect("remove");
    rig.pump_until("the deleted file goes", |r| r.status() == "항목 2개");
    assert_eq!(rig.names(), ["new.txt", "w0001.txt"]);
    rig.close();
}

#[test]
fn a_folder_that_is_not_there_fails_the_open_instead_of_reading_forever() {
    let dir = TempDir::new("gone");
    let mut rig = Rig::new(None);
    rig.open(&format!("{}\\nope\\deeper", dir.text()));
    rig.pump_until("the open gives up", |r| {
        let v = r.view();
        v.panes[0].status.error && !v.panes[0].status.left.contains("읽는 중")
    });
    rig.close();
}

#[test]
fn a_cancelled_watch_answers_released_and_nothing_else() {
    let dir = TempDir::new("released");
    let mut rig = Rig::new(None);
    let watch = key(Slot::Watch, 7);
    rig.exec.submit(Effect::Io(IoRequest {
        key: watch,
        job: Job::Watch(location(&dir.0)),
    }));
    rig.pump_for(Duration::from_millis(200));
    rig.exec.submit(Effect::Cancel(watch));
    rig.pump_until("the watch lets go", |r| !r.others.is_empty());
    rig.pump_for(Duration::from_millis(200));

    assert_eq!(rig.others.len(), 1);
    assert_eq!(rig.others[0].key, watch);
    assert!(matches!(rig.others[0].body, Reply::Released));
    rig.close();
}

#[test]
fn a_view_saved_for_a_folder_is_read_back_by_the_next_open() {
    let state = TempDir::new("state");
    let dir = TempDir::with_files("view", "v", 3);
    let mut rig = Rig::new(Some(&state));
    rig.open(&dir.text());
    rig.pump_until("the listing completes", |r| r.status() == "항목 3개");
    assert_eq!(rig.view().panes[0].sort_indicator, Some((0, false)));
    rig.send(Msg::Command {
        cmd: Command::SortBy(SortKey::Size),
        target: Target::Tab(TAB),
    });
    rig.pump_until("the save answers", |r| {
        r.others.iter().any(|o| o.key.slot == Slot::Store)
    });
    rig.close();
    assert!(state.0.join("view-state.json").exists());

    let mut again = Rig::new(Some(&state));
    again.open(&dir.text());
    again.pump_until("the listing completes", |r| r.status() == "항목 3개");
    assert_eq!(again.view().panes[0].sort_indicator, Some((1, false)));
    again.close();
}

#[test]
fn a_timer_comes_back_after_its_delay() {
    let mut rig = Rig::new(None);
    let id = TimerId::Backoff(TAB, 0);
    let asked = Instant::now();
    rig.exec.submit(Effect::Timer {
        id,
        after: Duration::from_millis(80),
    });
    rig.pump_until("the timer fires", |r| !r.timers.is_empty());
    assert_eq!(rig.timers, [id]);
    assert!(asked.elapsed() >= Duration::from_millis(80));
    rig.close();
}

#[test]
fn shutdown_ends_listings_watches_and_long_timers_within_the_limit() {
    let big = TempDir::with_files("shutdown", "s", 2000);
    let mut rig = Rig::new(None);
    rig.open(&big.text());
    rig.exec.submit(Effect::Timer {
        id: TimerId::Backoff(TAB, 0),
        after: Duration::from_secs(600),
    });
    rig.pump_until("the listing is under way", |r| !r.batches.is_empty());

    let asked = Instant::now();
    assert!(rig.exec.shutdown(Duration::from_secs(5)));
    assert!(asked.elapsed() < Duration::from_secs(5));
}

#[test]
fn the_ui_thread_is_woken_once_per_emptied_mailbox() {
    let dir = TempDir::with_files("wake", "k", 1500);
    let rig = Rig::new(None);
    let listing = key(Slot::Enumerate, 3);
    let prep = flexdir_core::effect::RowPrep {
        show_hidden: false,
        order: flexdir_core::sort::ItemOrder {
            sort: flexdir_core::sort::SortSpec::name_ascending(),
            folders_first: true,
            by_location: None,
        },
        culture: Arc::new(culture()),
    };
    rig.exec.submit(Effect::Io(IoRequest {
        key: listing,
        job: Job::Enumerate {
            folder: location(&dir.0),
            prep,
        },
    }));
    // 7 batches and the end: each wake is one emptied mailbox filling again, never more.
    let (mut rounds, mut arrived) = (0, 0);
    while arrived < 8 {
        rig.woke
            .recv_timeout(LIMIT)
            .expect("a wake while replies are due");
        rounds += 1;
        arrived += rig.exec.take_mail().len();
    }
    assert_eq!(arrived, 8);
    assert_eq!(rig.wakes.load(Ordering::SeqCst), rounds);
    rig.close();
}

impl Rig {
    fn click(&mut self, x: f32, y: f32) {
        let at = Point { x, y };
        let mods = Mods::default();
        for ev in [
            PointerEv::Down {
                at,
                button: Button::Left,
                mods,
                list_had_focus: true,
            },
            PointerEv::Up {
                at,
                button: Button::Left,
                mods,
                screen: (0, 0),
            },
        ] {
            self.send(Msg::Input(Input::Pointer { tab: TAB, ev }));
        }
    }

    fn drop_files(&mut self, files: &[&Path], effect: DropEffect) {
        use std::os::windows::ffi::OsStrExt;
        let paths = files.iter().map(|p| p.as_os_str().encode_wide().collect());
        // Below the last row: the folder itself is the target.
        let at = DropPoint::Item {
            tab: TAB,
            at: Point { x: 400.0, y: 400.0 },
        };
        self.send(Msg::Input(Input::FilesDropped {
            paths: paths.collect(),
            at,
            effect,
        }));
    }

    fn cells(&self) -> Vec<CellView> {
        self.view().panes.remove(0).area.cells
    }
}

#[test]
fn rename_new_folder_copy_and_move_happen_on_disk_and_the_watch_lists_them() {
    let dir = TempDir::new("ops");
    std::fs::write(dir.0.join("old.txt"), b"x").expect("write");
    let other = TempDir::new("ops-source");
    std::fs::write(other.0.join("copied.txt"), b"c").expect("write");
    std::fs::write(other.0.join("moved.txt"), b"m").expect("write");
    let mut rig = Rig::new(None);
    rig.open(&dir.text());
    rig.pump_until("the listing completes", |r| r.status() == "항목 1개");

    rig.click(10.0, 10.0);
    rig.send(Msg::Command {
        cmd: Command::BeginRename,
        target: Target::Tab(TAB),
    });
    assert!(rig.view().panes[0].area.rename.is_some());
    rig.send(Msg::Input(Input::RenameCommit {
        tab: TAB,
        text: "new.txt".into(),
    }));
    rig.pump_until("the renamed file is listed", |r| r.names() == ["new.txt"]);
    assert!(dir.0.join("new.txt").exists() && !dir.0.join("old.txt").exists());

    rig.send(Msg::Command {
        cmd: Command::NewFolder,
        target: Target::Tab(TAB),
    });
    rig.pump_until("the new folder is listed", |r| r.names().len() == 2);
    assert_eq!(rig.names(), ["새 폴더", "new.txt"]);
    assert!(dir.0.join("새 폴더").is_dir());
    rig.pump_until("its rename editor opens", |r| {
        r.view().panes[0].area.rename.is_some()
    });
    rig.send(Msg::Input(Input::RenameFocusLost { tab: TAB }));

    rig.drop_files(&[&other.0.join("copied.txt")], DropEffect::Copy);
    rig.pump_until("the copy is listed", |r| r.names().len() == 3);
    assert!(dir.0.join("copied.txt").exists() && other.0.join("copied.txt").exists());

    rig.drop_files(&[&other.0.join("moved.txt")], DropEffect::Move);
    rig.pump_until("the moved file is listed", |r| r.names().len() == 4);
    assert!(dir.0.join("moved.txt").exists() && !other.0.join("moved.txt").exists());
    assert_eq!(
        rig.names(),
        ["새 폴더", "copied.txt", "moved.txt", "new.txt"]
    );
    rig.close();
}

#[test]
fn every_row_carries_the_shells_type_name() {
    let dir = TempDir::new("types");
    std::fs::create_dir(dir.0.join("sub")).expect("create");
    std::fs::write(dir.0.join("a.txt"), b"x").expect("write");
    std::fs::write(dir.0.join("b.flexdir-no-such-type"), b"x").expect("write");
    let mut rig = Rig::new(None);
    rig.open(&dir.text());
    rig.pump_until("the listing completes", |r| r.status() == "항목 3개");

    let types: Vec<(String, String)> = rig
        .cells()
        .into_iter()
        .map(|c| (c.name, c.type_name))
        .collect();
    assert!(
        types.iter().all(|(_, kind)| !kind.trim().is_empty()),
        "{types:?}"
    );
    let kind = |name: &str| {
        types
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, k)| k.clone())
    };
    assert_ne!(kind("sub"), kind("a.txt"), "a folder is not a text file");

    // A file made later gets its type on the watch's own read.
    std::fs::write(dir.0.join("later.txt"), b"x").expect("write");
    rig.pump_until("the new file appears", |r| r.status() == "항목 4개");
    let later = rig.cells().into_iter().find(|c| c.name == "later.txt");
    assert_eq!(later.map(|c| c.type_name), kind("a.txt"));
    rig.close();
}

/// Sends one job on its own and waits for its one answer.
fn ask(rig: &Rig, slot: Slot, job: Job) -> Reply {
    let asked = key(slot, 7);
    rig.exec.submit(Effect::Io(IoRequest { key: asked, job }));
    let deadline = Instant::now() + LIMIT;
    loop {
        assert!(Instant::now() < deadline, "no answer within {LIMIT:?}");
        let _ = rig.woke.recv_timeout(Duration::from_millis(50));
        let mut mail = rig.exec.take_mail();
        if let Some(Msg::Io(reply)) = mail.pop() {
            assert_eq!(reply.key, asked);
            assert!(mail.is_empty(), "one request, one answer");
            return reply.body;
        }
    }
}

#[test]
fn a_type_icon_comes_back_as_premultiplied_pixels_the_screen_takes() {
    let rig = Rig::new(None);
    let job = Job::TypeIcon {
        ext: WStr::from("txt"),
        dir: false,
        px: 16,
    };
    let Reply::Image(Some(pixels)) = ask(&rig, Slot::Visuals, job) else {
        panic!("the shell has an icon for text files");
    };
    assert_eq!((pixels.w, pixels.h), (16, 16));
    assert_eq!(pixels.rgba.len(), 16 * 16 * 4);
    assert!(
        pixels.rgba.chunks(4).any(|p| p[3] != 0),
        "something is drawn"
    );
    assert!(
        pixels
            .rgba
            .chunks(4)
            .all(|p| p[..3].iter().all(|c| *c <= p[3])),
        "colour never exceeds alpha in premultiplied pixels"
    );

    let mut images = flexdir::bridge::images::Images::default();
    let image = images.of(&pixels).expect("the screen takes these pixels");
    assert_eq!((image.size().width, image.size().height), (16, 16));
    rig.close();
}

#[test]
fn a_thumbnail_of_a_file_without_one_is_no_picture_and_not_a_failure() {
    let dir = TempDir::new("thumb");
    let file = dir.0.join("plain.flexdir-no-such-type");
    std::fs::write(&file, b"x").expect("write");
    let rig = Rig::new(None);
    let at = location(&file);
    let job = Job::Thumbnail {
        at: at.clone(),
        px: 96,
    };
    // The requests of one generation share a key, so the answer names its item.
    let Reply::Thumbnail { at: named, image } = ask(&rig, Slot::Visuals, job) else {
        panic!("a thumbnail answer");
    };
    assert_eq!(named, at);
    assert!(image.is_none());
    rig.close();
}

#[test]
fn the_os_theme_the_tools_and_a_launch_answer_in_their_own_shapes() {
    let rig = Rig::new(None);
    assert!(matches!(
        ask(&rig, Slot::Store, Job::SystemTheme),
        Reply::Bool(_)
    ));
    let detect = Job::DetectTools {
        terminal: TerminalChoice::Custom {
            exe: Some("  ".into()),
            args: None,
        },
    };
    assert!(matches!(
        ask(&rig, Slot::Tools, detect),
        Reply::Tools { terminal: None, .. }
    ));
    // A blank executable is refused before anything starts.
    let launch = Job::Launch {
        exe: " ".into(),
        args: String::new(),
        cwd: location(&std::env::temp_dir()),
    };
    assert!(matches!(
        ask(&rig, Slot::Tools, launch),
        Reply::Launched(LaunchOutcome::Failed(ErrorKind::NotFound))
    ));
    rig.close();
}

#[test]
fn a_file_operation_that_cannot_run_answers_its_failure() {
    let dir = TempDir::new("op-fail");
    let rig = Rig::new(None);
    let job = Job::FileOp(FileOp::Rename {
        item: location(&dir.0.join("not-there.txt")),
        new_name: "x.txt".encode_utf16().collect(),
    });
    assert!(matches!(
        ask(&rig, Slot::FileOp, job),
        Reply::End(Err(Failure::Location { .. }))
    ));
    rig.close();
}

/// Spec 08: a real repository's folder, read by the executor, ends with its chip (the branch
/// and the count of changed files) and its rows' marks, and follows a commit made outside.
#[test]
fn a_folder_in_a_repository_shows_its_branch_and_changed_files() {
    let dir = TempDir::new("git");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&dir.0)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .expect("git runs");
        assert!(out.status.success(), "git {args:?}: {out:?}");
    };
    git(&["init", "-q"]);
    std::fs::create_dir_all(dir.0.join("src")).expect("mkdir");
    std::fs::write(dir.0.join("src").join("a.txt"), b"one").expect("write");
    git(&["add", "-A"]);
    git(&["commit", "-qm", "one"]);
    std::fs::write(dir.0.join("src").join("a.txt"), b"two").expect("write");
    std::fs::write(dir.0.join("new.txt"), b"new").expect("write");

    let mut rig = Rig::new(None);
    rig.open(&dir.0.join("src").display().to_string());
    rig.pump_until("the chip counts the changes", |r| {
        let git = r.view().panes.remove(0).status.git;
        git.is_some_and(|g| g.changes == "\u{00B7} 변경 2")
    });
    let chip = rig.view().panes.remove(0).status.git.expect("a chip");
    assert_eq!(chip.branch, "main");
    assert_eq!(chip.arrows, "");
    let mark = |r: &mut Rig| {
        let cells = r.view().panes.remove(0).area.cells;
        cells
            .into_iter()
            .find(|c| c.name == "a.txt")
            .and_then(|c| c.git)
    };
    assert_eq!(mark(&mut rig), Some(flexdir_core::git::RowMark::Modified));

    // Spec 08 §6.1: a commit made outside is seen through `.git`, with nothing pressed.
    git(&["add", "-A"]);
    git(&["commit", "-qm", "two"]);
    rig.pump_until("the commit clears the count", |r| {
        let git = r.view().panes.remove(0).status.git;
        git.is_some_and(|g| g.changes.is_empty())
    });
    assert_eq!(mark(&mut rig), None);
    rig.close();
}
