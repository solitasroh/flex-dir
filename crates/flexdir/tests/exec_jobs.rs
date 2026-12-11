//! The executor's one-shot jobs against a state folder and folders under the temp directory:
//! the tree's reads, the state files, the logs, the update on a run that is not installed,
//! and the order things end in. No window, no network, and never the user's own state folder.
#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use flexdir::exec::Exec;
use flexdir_core::command::Command;
use flexdir_core::effect::{CancelKey, Effect, IoRequest, Job, Owner, Reply, Slot, StoreRead};
use flexdir_core::location::Location;
use flexdir_core::msg::Msg;
use flexdir_core::persist::{
    FolderView, GlobalViewState, PaneRecord, TabRecord, WindowPlacement, DEFAULT_COLUMNS,
};
use flexdir_core::settings::Settings;
use flexdir_core::sort::{Criterion, SortKey, SortSpec};
use flexdir_core::viewmode::ViewMode;

const LIMIT: Duration = Duration::from_secs(20);

struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("flexdir-jobs-{}-{n}-{test}", std::process::id()));
        std::fs::create_dir_all(&path).expect("create temp dir");
        TempDir(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn read(&self, name: &str) -> String {
        String::from_utf8(std::fs::read(self.file(name)).expect("the file is there"))
            .expect("UTF-8")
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

fn units(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().collect()
}

struct Rig {
    exec: Exec,
    woke: Receiver<()>,
}

fn rig(state: Option<&Path>) -> Rig {
    let (tx, woke) = mpsc::channel();
    let exec = Exec::new(state.map(location), move || {
        let _ = tx.send(());
    });
    Rig { exec, woke }
}

fn key(slot: Slot) -> CancelKey {
    CancelKey {
        owner: Owner::Workspace,
        slot,
        gen: 7,
    }
}

impl Rig {
    fn submit(&self, slot: Slot, job: Job) {
        self.exec.submit(Effect::Io(IoRequest {
            key: key(slot),
            job,
        }));
    }

    /// Everything that arrives until a reply does.
    fn mail_with_a_reply(&self) -> Vec<Msg> {
        let deadline = Instant::now() + LIMIT;
        loop {
            assert!(Instant::now() < deadline, "no answer within {LIMIT:?}");
            let _ = self.woke.recv_timeout(Duration::from_millis(50));
            let mail = self.exec.take_mail();
            if mail.iter().any(|m| matches!(m, Msg::Io(_))) {
                return mail;
            }
        }
    }

    /// Sends one job on its own and waits for its one answer.
    fn ask(&self, slot: Slot, job: Job) -> Reply {
        self.submit(slot, job);
        let mut mail = self.mail_with_a_reply();
        assert_eq!(mail.len(), 1, "one request, one answer");
        let Some(Msg::Io(reply)) = mail.pop() else {
            panic!("a reply");
        };
        assert_eq!(reply.key, key(slot));
        reply.body
    }

    fn close(self) {
        assert!(
            self.exec.shutdown(Duration::from_secs(5)),
            "every executor thread ends within the limit"
        );
    }
}

fn hide(path: &Path) {
    let status = std::process::Command::new("attrib")
        .arg("+h")
        .arg(path)
        .status()
        .expect("attrib runs");
    assert!(status.success());
}

fn labels(reply: Reply) -> Vec<String> {
    let Reply::Places(found) = reply else {
        panic!("places");
    };
    let mut names: Vec<String> = found.into_iter().map(|(label, _)| label).collect();
    names.sort();
    names
}

#[test]
fn the_drives_come_with_their_roots_and_labels() {
    let rig = rig(None);
    let Reply::Drives(drives) = rig.ask(Slot::TreeChildren, Job::Drives) else {
        panic!("drives");
    };
    let system = std::env::var("SystemDrive").expect("a system drive");
    let root = location(Path::new(&format!("{system}\\")));
    let found = drives.iter().find(|d| d.root == root);
    let found = found.expect("the system drive is listed");
    assert!(
        found.label.ends_with(&format!("({system})")),
        "{:?}",
        found.label
    );
    rig.close();
}

#[test]
fn the_known_folders_this_machine_has_come_in_menu_order() {
    let rig = rig(None);
    let Reply::Places(found) = rig.ask(Slot::KnownFolders, Job::KnownFolders) else {
        panic!("places");
    };
    const ORDER: [&str; 5] = ["홈", "바탕화면", "문서", "다운로드", "사진"];
    let at: Vec<usize> = found
        .iter()
        .map(|(label, _)| {
            ORDER
                .iter()
                .position(|o| o == label)
                .expect("a known label")
        })
        .collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{at:?}");
    let home = location(Path::new(&std::env::var("USERPROFILE").expect("a profile")));
    assert_eq!(found[0], ("홈".to_string(), home));
    rig.close();
}

#[test]
fn the_network_places_answer_as_places() {
    let rig = rig(None);
    assert!(matches!(
        rig.ask(Slot::TreeChildren, Job::NetworkPlaces),
        Reply::Places(_)
    ));
    rig.close();
}

/// Only the registry is read; no path under `\\wsl.localhost` is listed.
#[test]
fn the_wsl_distributions_answer_as_shares_of_wsl_localhost() {
    let rig = rig(None);
    let Reply::Places(found) = rig.ask(Slot::TreeChildren, Job::WslDistros) else {
        panic!("places");
    };
    for (label, at) in &found {
        assert_eq!(
            at.display().to_display(),
            format!(r"\\wsl.localhost\{label}")
        );
    }
    rig.close();
}

#[test]
fn a_tree_node_gets_its_folders_only_and_hidden_ones_by_the_policy() {
    let dir = TempDir::new("tree");
    for sub in ["b", "a", "secret"] {
        std::fs::create_dir(dir.file(sub)).expect("create");
    }
    std::fs::write(dir.file("file.txt"), b"x").expect("write");
    hide(&dir.file("secret"));
    let rig = rig(None);
    let children = |show_hidden| Job::TreeChildren {
        folder: location(&dir.0),
        show_hidden,
    };

    let Reply::Places(found) = rig.ask(Slot::TreeChildren, children(false)) else {
        panic!("places");
    };
    let b = found.iter().find(|(label, _)| label == "b").expect("b");
    assert_eq!(b.1, location(&dir.file("b")));
    assert_eq!(labels(Reply::Places(found)), ["a", "b"]);
    assert_eq!(
        labels(rig.ask(Slot::TreeChildren, children(true))),
        ["a", "b", "secret"]
    );

    let missing = Job::TreeChildren {
        folder: location(&dir.file("not-there")),
        show_hidden: false,
    };
    assert!(matches!(
        rig.ask(Slot::TreeChildren, missing),
        Reply::End(Err(_))
    ));
    rig.close();
}

#[test]
fn only_an_existing_folder_is_a_folder() {
    let dir = TempDir::new("is-folder");
    std::fs::create_dir(dir.file("sub")).expect("create");
    std::fs::write(dir.file("file.txt"), b"x").expect("write");
    let rig = rig(None);
    let asked = vec![
        units(&dir.file("sub")),
        units(&dir.file("file.txt")),
        units(&dir.file("not-there")),
    ];
    let Reply::Bools(found) = rig.ask(Slot::Store, Job::IsFolder(asked)) else {
        panic!("bools");
    };
    assert_eq!(found, [true, false, false]);
    rig.close();
}

#[test]
fn settings_are_defaults_without_a_file_and_come_back_as_saved() {
    let state = TempDir::new("settings");
    let rig = rig(Some(&state.0));
    let Reply::Settings(StoreRead::Ok(first)) = rig.ask(Slot::Store, Job::LoadSettings) else {
        panic!("no file is a first run, not a failure");
    };
    assert_eq!(first, Settings::default());
    assert!(
        !state.file("settings.json").exists(),
        "reading writes nothing"
    );

    let changed = Settings {
        show_hidden: !first.show_hidden,
        ..first
    };
    let saved = rig.ask(Slot::Store, Job::SaveSettings(changed.clone()));
    assert!(matches!(saved, Reply::End(Ok(()))));
    assert!(!state.file("settings.json.tmp").exists());
    let Reply::Settings(StoreRead::Ok(again)) = rig.ask(Slot::Store, Job::LoadSettings) else {
        panic!("the saved file reads");
    };
    assert_eq!(again, changed);
    rig.close();
}

#[test]
fn a_corrupt_settings_or_favorites_file_is_moved_aside() {
    let state = TempDir::new("corrupt");
    for name in ["settings.json", "favorites.json"] {
        std::fs::write(state.file(name), b"{ not json").expect("write");
    }
    let rig = rig(Some(&state.0));
    assert!(matches!(
        rig.ask(Slot::Store, Job::LoadSettings),
        Reply::Settings(StoreRead::Corrupt)
    ));
    assert!(matches!(
        rig.ask(Slot::Store, Job::LoadFavorites),
        Reply::Favorites(StoreRead::Corrupt)
    ));
    for name in ["settings.json", "favorites.json"] {
        assert!(!state.file(name).exists(), "{name} was moved");
        assert_eq!(state.read(&format!("{name}.bak")), "{ not json");
    }
    rig.close();
}

#[test]
fn a_state_file_that_cannot_be_read_is_left_alone() {
    let state = TempDir::new("unreadable");
    // A folder where the file should be: reading it fails with something other than "missing".
    for name in ["settings.json", "favorites.json"] {
        std::fs::create_dir(state.file(name)).expect("create");
    }
    let rig = rig(Some(&state.0));
    assert!(matches!(
        rig.ask(Slot::Store, Job::LoadSettings),
        Reply::Settings(StoreRead::Unreadable)
    ));
    assert!(matches!(
        rig.ask(Slot::Store, Job::LoadFavorites),
        Reply::Favorites(StoreRead::Unreadable)
    ));
    assert!(state.file("settings.json").is_dir());
    assert!(!state.file("settings.json.bak").exists());
    rig.close();
}

#[test]
fn favorites_are_empty_without_a_file_and_come_back_as_saved() {
    let state = TempDir::new("favorites");
    let rig = rig(Some(&state.0));
    let Reply::Favorites(StoreRead::Ok(first)) = rig.ask(Slot::Store, Job::LoadFavorites) else {
        panic!("no file is a first run");
    };
    assert!(first.is_empty());

    let list = vec![
        (location(&state.0), "상태".to_string()),
        (location(Path::new("C:\\")), "C".to_string()),
    ];
    let saved = rig.ask(Slot::Store, Job::SaveFavorites(list.clone()));
    assert!(matches!(saved, Reply::End(Ok(()))));
    let Reply::Favorites(StoreRead::Ok(again)) = rig.ask(Slot::Store, Job::LoadFavorites) else {
        panic!("the saved file reads");
    };
    assert_eq!(again, list);
    assert!(!state.file("view-state.json").exists());
    rig.close();
}

fn global(folder: &Path) -> GlobalViewState {
    GlobalViewState {
        splitter_ratio: 0.25,
        window: Some(WindowPlacement {
            x: 10.0,
            y: 20.0,
            w: 900.0,
            h: 600.0,
            maximized: true,
        }),
        panes: Some(vec![PaneRecord {
            tabs: vec![TabRecord {
                folder: location(folder),
                pinned: true,
                title: Some("작업".into()),
            }],
            active: 0,
            columns: DEFAULT_COLUMNS,
        }]),
        pane_count: 1,
        ..GlobalViewState::default()
    }
}

#[test]
fn the_global_state_is_the_default_without_a_file_and_comes_back_as_saved() {
    let state = TempDir::new("global");
    let rig = rig(Some(&state.0));
    let Reply::Global(first) = rig.ask(Slot::Store, Job::LoadGlobal) else {
        panic!("no file is the default state");
    };
    assert_eq!(first, GlobalViewState::default());

    // A folder's own view must survive the save of the global state beside it.
    let view = FolderView::new(
        ViewMode::List,
        SortSpec::new(vec![Criterion {
            key: SortKey::Size,
            descending: true,
        }])
        .expect("one criterion"),
        None,
        Vec::new(),
    );
    let folder = location(&state.0);
    let kept = rig.ask(
        Slot::Store,
        Job::SaveFolderView(folder.clone(), view.clone()),
    );
    assert!(matches!(kept, Reply::End(Ok(()))));

    let wanted = global(&state.0);
    let saved = rig.ask(Slot::Store, Job::SaveGlobal(wanted.clone()));
    assert!(matches!(saved, Reply::End(Ok(()))));
    let Reply::Global(again) = rig.ask(Slot::Store, Job::LoadGlobal) else {
        panic!("the saved state reads");
    };
    assert_eq!(again, wanted);
    let Reply::FolderView(Some(still)) = rig.ask(Slot::Store, Job::LoadFolderView(folder)) else {
        panic!("the folder's view is still there");
    };
    assert_eq!(still, view);
    rig.close();
}

#[test]
fn a_global_save_that_wrote_nothing_does_not_say_ok() {
    let nowhere = rig(None);
    assert!(matches!(
        nowhere.ask(Slot::Store, Job::SaveGlobal(GlobalViewState::default())),
        Reply::End(Err(_))
    ));
    nowhere.close();

    // The state folder's place is taken by a file, so the folder cannot be made.
    let dir = TempDir::new("no-state");
    std::fs::write(dir.file("state"), b"in the way").expect("write");
    let blocked = rig(Some(&dir.file("state")));
    assert!(matches!(
        blocked.ask(Slot::Store, Job::SaveGlobal(GlobalViewState::default())),
        Reply::End(Err(_))
    ));
    blocked.close();
}

fn fixture(kind: &str, name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../flexdir-core/tests/fixtures/persist/golden")
        .join(kind)
        .join(name)
}

#[test]
fn the_files_the_csharp_app_wrote_read_as_they_are() {
    let state = TempDir::new("csharp");
    std::fs::copy(
        fixture("view-state", "example.json"),
        state.file("view-state.json"),
    )
    .expect("the view-state fixture");
    std::fs::copy(
        fixture("settings", "custom.json"),
        state.file("settings.json"),
    )
    .expect("the settings fixture");
    let rig = rig(Some(&state.0));
    let Reply::Global(global) = rig.ask(Slot::Store, Job::LoadGlobal) else {
        panic!("the C# view state reads");
    };
    assert_eq!(global.pane_count, 2);
    assert_eq!(global.window.as_ref().map(|w| w.x), Some(100.0));
    assert!(global.panes.is_some_and(|p| !p.is_empty()));
    let Reply::Settings(StoreRead::Ok(settings)) = rig.ask(Slot::Store, Job::LoadSettings) else {
        panic!("the C# settings read");
    };
    assert_ne!(settings, Settings::default());
    rig.close();
}

fn usage_lines(state: &TempDir) -> Vec<String> {
    state
        .read("usage.log")
        .split("\r\n")
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
}

#[test]
fn a_day_gets_one_usage_line_however_often_it_is_recorded() {
    let state = TempDir::new("usage");
    let first = rig(Some(&state.0));
    for _ in 0..3 {
        assert!(matches!(
            first.ask(Slot::Store, Job::UsageRecord),
            Reply::End(Ok(()))
        ));
    }
    first.close();
    let lines = usage_lines(&state);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let today = lines[0][..10].to_string();
    assert_eq!(lines[0].len(), "2026-08-05T09:00:00+09:00".len());

    // A new process reads the day from the file.
    let second = rig(Some(&state.0));
    second.ask(Slot::Store, Job::UsageRecord);
    second.close();
    assert_eq!(usage_lines(&state).len(), 1);

    std::fs::write(
        state.file("usage.log"),
        "쓰레기\n2000-01-01T09:00:00+09:00\r\n",
    )
    .expect("write");
    let third = rig(Some(&state.0));
    third.ask(Slot::Store, Job::UsageRecord);
    third.close();
    let text = state.read("usage.log");
    assert!(
        text.starts_with("쓰레기\n2000-01-01T09:00:00+09:00\r\n"),
        "{text:?}"
    );
    let last = text.trim_end().rsplit("\r\n").next().unwrap_or_default();
    assert_eq!(&last[..10], today);
}

/// Spec 06 §11.2: a survived panic's entry is written before its handler returns, because
/// the process may not live to write it later.
#[test]
fn an_error_entry_is_on_the_disk_when_the_request_returns() {
    let state = TempDir::new("error-now");
    let rig = rig(Some(&state.0));
    // The state files' queue is busy for a while.
    let line = "2026-08-05T09:00:00+09:00\tFirstItem\t1\t150\tok\r\n";
    for _ in 0..400 {
        rig.submit(Slot::Store, Job::PerfRecord(line.into()));
    }
    let entry = "2026-08-11T14:23:11+09:00\trecovered\tboom\r\n\r\n";
    rig.submit(Slot::Store, Job::ErrorRecord(entry.into()));
    let at_return = std::fs::read_to_string(state.0.join("error.log")).unwrap_or_default();
    assert_eq!(at_return, entry);
    rig.close();
}

#[test]
fn log_entries_are_appended_as_given_and_in_the_order_asked() {
    let state = TempDir::new("logs");
    let rig = rig(Some(&state.0));
    let entry = "2026-08-11T14:23:11+09:00\trecovered\tboom\r\n\r\n";
    let fatal = "2026-08-11T14:23:12+09:00\tfatal\tboom\r\n\r\n";
    rig.submit(Slot::Store, Job::ErrorRecord(entry.into()));
    rig.submit(Slot::Store, Job::ErrorRecord(fatal.into()));
    let line = "2026-08-05T09:00:00+09:00\tColdStart\t812\t1500\tok\r\n";
    for _ in 0..20 {
        rig.submit(Slot::Store, Job::PerfRecord(line.into()));
    }
    assert!(rig.exec.wait_saved(LIMIT), "the log writes end");
    assert_eq!(state.read("error.log"), format!("{entry}{fatal}"));
    assert_eq!(state.read("perf.log"), line.repeat(20));
    rig.close();
}

#[test]
fn a_run_that_is_not_installed_has_no_update_and_touches_no_network() {
    let rig = rig(None);
    let asked = Instant::now();
    assert!(matches!(
        rig.ask(Slot::Update, Job::UpdateCheck),
        Reply::Text(None)
    ));
    assert!(asked.elapsed() < Duration::from_secs(2));
    assert!(matches!(
        rig.ask(Slot::Update, Job::UpdateDownload("9.9.9".into())),
        Reply::End(Err(_))
    ));

    // Applying ends the app through its own quit; with nothing to apply nobody is told to.
    rig.submit(Slot::Update, Job::UpdateApply("9.9.9".into()));
    let mail = rig.mail_with_a_reply();
    assert_eq!(mail.len(), 1);
    assert!(mail.iter().all(|m| !matches!(
        m,
        Msg::Command {
            cmd: Command::Quit,
            ..
        }
    )));
    rig.close();
}

#[test]
fn a_save_asked_before_shutdown_is_on_disk_when_shutdown_returns() {
    let state = TempDir::new("last-save");
    let rig = rig(Some(&state.0));
    let wanted = global(&state.0);
    rig.submit(Slot::Store, Job::SaveGlobal(wanted.clone()));
    let asked = Instant::now();
    assert!(rig.exec.shutdown(Duration::from_secs(5)));
    assert!(asked.elapsed() < Duration::from_secs(5));

    let again = self::rig(Some(&state.0));
    let Reply::Global(read) = again.ask(Slot::Store, Job::LoadGlobal) else {
        panic!("the state reads");
    };
    assert_eq!(read, wanted);
    again.close();
}

#[test]
fn waiting_for_saves_does_not_wait_for_a_watch_or_a_listing() {
    let state = TempDir::new("session-end");
    let rig = rig(Some(&state.0));
    rig.submit(Slot::Watch, Job::Watch(location(&state.0)));
    rig.submit(Slot::Store, Job::SaveGlobal(global(&state.0)));
    let asked = Instant::now();
    assert!(rig.exec.wait_saved(Duration::from_secs(5)));
    assert!(asked.elapsed() < Duration::from_secs(5));
    assert!(state.file("view-state.json").exists());
    rig.close();
}

#[test]
fn nothing_is_taken_after_shutdown() {
    let state = TempDir::new("closed");
    let rig = rig(Some(&state.0));
    assert!(rig.exec.shutdown(Duration::from_secs(5)));
    rig.submit(Slot::Store, Job::SaveGlobal(global(&state.0)));
    rig.submit(Slot::TreeChildren, Job::Drives);
    assert!(rig.exec.wait_saved(Duration::from_millis(200)));
    assert!(!state.file("view-state.json").exists());
    assert!(rig.exec.shutdown(Duration::from_secs(5)), "twice is safe");
}
