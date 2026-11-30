//! Spec 02 §3 (folder enumeration) with spec 01 §10.2 batching and §3.3 attribute flags,
//! against real folders under the temp directory.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/temp.rs"]
mod temp;

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use flexdir_core::error::ErrorKind;
use flexdir_core::item::{Entry, Flags, RowTexts, UtcTicks};
use flexdir_core::location::Location;
use flexdir_core::sort::{ItemOrder, SortSpec};
use flexdir_win::source::{self, fs::retries_open, shares::share_name, RowPrep};
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use temp::{location, TempDir};

const LIMIT: Duration = Duration::from_secs(20);

fn texts(_: &Entry) -> RowTexts {
    RowTexts {
        size: Arc::from(""),
        modified: Arc::from(""),
        type_name: Arc::from(""),
    }
}

struct Listing {
    batches: Vec<Vec<Arc<Entry>>>,
    end: Result<(), Halt>,
}

impl Listing {
    fn sizes(&self) -> Vec<usize> {
        self.batches.iter().map(Vec::len).collect()
    }
    fn entries(&self) -> Vec<Arc<Entry>> {
        self.batches.iter().flatten().cloned().collect()
    }
    fn named(&self, name: &[u16]) -> Arc<Entry> {
        self.entries()
            .into_iter()
            .find(|e| e.name.raw().units() == name)
            .unwrap_or_else(|| panic!("{} listed", String::from_utf16_lossy(name)))
    }
}

fn list_with(
    folder: Location,
    show_hidden: bool,
    cancel: Cancel,
    mut during: impl FnMut(usize) + Send + 'static,
) -> Listing {
    within(LIMIT, move || {
        let order = ItemOrder {
            sort: SortSpec::name_ascending(),
            folders_first: true,
            by_location: None,
        };
        let prep = RowPrep {
            show_hidden,
            order: &order,
            texts: &texts,
        };
        let mut batches = Vec::new();
        let end = source::enumerate(&folder, &prep, &cancel, &mut |b| {
            batches.push(b);
            during(batches.len());
        });
        Listing { batches, end }
    })
}

fn list(folder: Location, show_hidden: bool) -> Listing {
    list_with(folder, show_hidden, Cancel::new(), |_| {})
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn touch(dir: &Path, n: usize) {
    for i in 0..n {
        std::fs::write(dir.join(format!("file{i:04}.txt")), b"").unwrap();
    }
}

fn set_attributes(path: &Path, attrs: &str) {
    let ok = Command::new("attrib")
        .arg(attrs)
        .arg(path)
        .status()
        .unwrap()
        .success();
    assert!(ok, "attrib {attrs}");
}

#[test]
fn s02_3_2_three_hundred_files_come_in_batches_of_1_256_43() {
    let dir = TempDir::new("batches300");
    touch(dir.path(), 300);
    let l = list(dir.location(), true);
    assert_eq!(l.end, Ok(()));
    assert_eq!(l.sizes(), vec![1, 256, 43]);
}

#[test]
fn s02_3_2_three_files_come_in_batches_of_1_2() {
    let dir = TempDir::new("batches3");
    touch(dir.path(), 3);
    let l = list(dir.location(), true);
    assert_eq!(l.sizes(), vec![1, 2]);
}

#[test]
fn s02_3_2_an_empty_folder_has_no_batch() {
    let dir = TempDir::new("empty");
    let l = list(dir.location(), true);
    assert_eq!(l.end, Ok(()));
    assert!(l.batches.is_empty());
}

#[test]
fn s02_3_2_each_batch_is_sorted_within_itself() {
    let dir = TempDir::new("sorted");
    touch(dir.path(), 300);
    let l = list(dir.location(), true);
    let second: Vec<String> = l.batches[1]
        .iter()
        .map(|e| e.name.raw().to_display())
        .collect();
    let mut sorted = second.clone();
    sorted.sort();
    assert_eq!(second, sorted);
}

#[test]
fn s02_3_2_hidden_and_system_entries_are_listed_with_their_flags() {
    let dir = TempDir::new("hidden");
    std::fs::write(dir.path().join("h.txt"), b"").unwrap();
    std::fs::write(dir.path().join("s.txt"), b"").unwrap();
    set_attributes(&dir.path().join("h.txt"), "+h");
    set_attributes(&dir.path().join("s.txt"), "+s");
    let l = list(dir.location(), true);
    let h = l.named(&wide("h.txt"));
    let s = l.named(&wide("s.txt"));
    assert!(h.flags.contains(Flags::HIDDEN) && !h.flags.contains(Flags::SYSTEM));
    assert!(s.flags.contains(Flags::SYSTEM) && !s.flags.contains(Flags::HIDDEN));
}

#[test]
fn s02_3_2_hidden_entries_count_toward_batches_and_filter_out_after() {
    // The first raw entry is hidden: its batch still comes, empty, so the old list is replaced.
    let dir = TempDir::new("hidden-batch");
    std::fs::write(dir.path().join("a.txt"), b"").unwrap();
    std::fs::write(dir.path().join("b.txt"), b"").unwrap();
    set_attributes(&dir.path().join("a.txt"), "+h");
    set_attributes(&dir.path().join("b.txt"), "+h");
    let l = list(dir.location(), false);
    assert_eq!(l.sizes(), vec![0, 0]);
}

#[test]
fn s02_3_2_folders_and_files_carry_size_time_and_extension() {
    let dir = TempDir::new("values");
    std::fs::create_dir(dir.path().join("My.Folder")).unwrap();
    let file = dir.path().join("report.TXT");
    std::fs::write(&file, vec![b'x'; 1234]).unwrap();
    // 2026-03-04 05:06:07 UTC (spec test fixed value).
    let at = UNIX_EPOCH + Duration::from_secs(1_772_600_767);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(at)
        .unwrap();
    let l = list(dir.location(), true);

    let f = l.named(&wide("report.TXT"));
    assert_eq!(f.size, 1234);
    assert_eq!(
        f.modified,
        Some(UtcTicks(
            621_355_968_000_000_000 + 1_772_600_767 * 10_000_000
        ))
    );
    assert_eq!(f.ext.raw().units(), wide("txt"));
    assert!(!f.is_dir());

    let d = l.named(&wide("My.Folder"));
    assert!(d.is_dir());
    assert_eq!(d.size, 0);
    assert!(d.ext.raw().units().is_empty());
    assert!(d.modified.is_some());
}

#[test]
fn s02_3_2_names_come_back_as_exact_utf16_units() {
    let dir = TempDir::new("names");
    let names: Vec<Vec<u16>> = vec![
        wide("한글 이름.txt"),
        wide("😀 emoji.txt"),
        vec![u16::from(b'x'); 255],
        // Unpaired high surrogate: a String round trip would rename this file.
        vec![u16::from(b'a'), 0xD800, u16::from(b'b')],
    ];
    for n in &names {
        std::fs::write(dir.path().join(OsString::from_wide(n)), b"").unwrap();
    }
    let l = list(dir.location(), true);
    assert_eq!(l.end, Ok(()));
    for n in &names {
        l.named(n);
    }
    assert_eq!(l.entries().len(), names.len());
}

#[test]
fn s02_3_2_a_folder_past_max_path_is_listed() {
    // .NET adds the `\\?\` prefix for such paths inside its file API (spec 02 uncertain 16).
    let dir = TempDir::new("long-folder");
    let deep = dir.path().join("d".repeat(200)).join("e".repeat(100));
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("inside.txt"), b"").unwrap();
    assert!(deep.as_os_str().len() > 260);
    let l = list(location(&deep), true);
    assert_eq!(l.end, Ok(()));
    l.named(&wide("inside.txt"));
}

#[test]
fn s02_3_2_a_missing_folder_is_not_found_at_that_folder() {
    let dir = TempDir::new("missing");
    let missing = location(&dir.path().join("__flex-dir-missing__"));
    let l = list(missing.clone(), true);
    assert!(l.batches.is_empty());
    assert_eq!(
        l.end,
        Err(Halt::Failed(Failure::Location {
            kind: ErrorKind::NotFound,
            at: missing,
            code: 3
        }))
    );
}

#[test]
fn s02_3_2_a_folder_without_list_permission_is_access_denied() {
    let dir = TempDir::new("denied");
    let locked = dir.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    let deny = |op: &str| {
        let ok = Command::new("icacls")
            .arg(&locked)
            .args(if op == "deny" {
                ["/deny", "*S-1-1-0:(RD)"]
            } else {
                ["/remove:d", "*S-1-1-0"]
            })
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "icacls {op}");
    };
    deny("deny");
    let l = list(location(&locked), true);
    deny("remove");
    assert_eq!(
        l.end,
        Err(Halt::Failed(Failure::Location {
            kind: ErrorKind::AccessDenied,
            at: location(&locked),
            code: 5
        }))
    );
}

#[test]
fn s02_3_2_a_file_listed_as_a_folder_keeps_its_win32_code() {
    let dir = TempDir::new("file-as-folder");
    let file = dir.path().join("not-a-folder.txt");
    std::fs::write(&file, b"").unwrap();
    let l = list(location(&file), true);
    // The C# test fixes a nonzero code and a real kind; .NET's code is 267, this path's is 87.
    assert!(
        matches!(l.end, Err(Halt::Failed(Failure::Location { kind: ErrorKind::Unknown, code, .. })) if code != 0),
        "{:?}",
        l.end
    );
}

#[test]
fn s02_3_2_a_cancelled_token_makes_no_os_call() {
    // A missing folder would be NotFound; Cancelled proves nothing was asked.
    let dir = TempDir::new("precancel");
    let cancel = Cancel::new();
    cancel.cancel();
    let l = list_with(location(&dir.path().join("missing")), true, cancel, |_| {});
    assert_eq!(l.end, Err(Halt::Cancelled));
    assert!(l.batches.is_empty());
}

#[test]
fn s02_3_2_cancel_after_the_first_batch_stops_the_stream() {
    let dir = TempDir::new("cancel-first");
    touch(dir.path(), 300);
    let cancel = Cancel::new();
    let trip = cancel.clone();
    let l = list_with(dir.location(), true, cancel, move |n| {
        if n == 1 {
            trip.cancel();
        }
    });
    assert_eq!(l.sizes(), vec![1]);
    assert_eq!(l.end, Err(Halt::Cancelled));
}

#[test]
fn s02_3_2_cancel_while_rows_are_built_sends_nothing() {
    // The caller's texts include the STA type-name lookup, so cancels land mid-build.
    let dir = TempDir::new("cancel-build");
    touch(dir.path(), 3);
    let folder = dir.location();
    let (batches, end) = within(LIMIT, move || {
        let cancel = Cancel::new();
        let order = ItemOrder {
            sort: SortSpec::name_ascending(),
            folders_first: true,
            by_location: None,
        };
        let trip = cancel.clone();
        let cancelling = move |e: &Entry| {
            trip.cancel();
            texts(e)
        };
        let prep = RowPrep {
            show_hidden: true,
            order: &order,
            texts: &cancelling,
        };
        let mut batches = 0;
        let end = source::enumerate(&folder, &prep, &cancel, &mut |_| batches += 1);
        (batches, end)
    });
    assert_eq!(batches, 0);
    assert_eq!(end, Err(Halt::Cancelled));
}

#[test]
fn s02_3_2_a_folder_deleted_mid_listing_ends_without_hanging() {
    let dir = TempDir::new("vanish");
    let target = dir.path().join("target");
    std::fs::create_dir(&target).unwrap();
    // Long names so the listing spans several 64 KiB reads.
    for i in 0..3000 {
        std::fs::write(target.join(format!("{i:05}-{}", "n".repeat(120))), b"").unwrap();
    }
    let gone = target.clone();
    let l = list_with(location(&target), true, Cancel::new(), move |n| {
        if n == 1 {
            std::fs::remove_dir_all(&gone).unwrap();
        }
    });
    let listed = l.entries().len();
    assert!(listed <= 3000, "{listed}");
    match &l.end {
        Ok(()) => {}
        Err(Halt::Failed(Failure::Location { at, code, .. })) => {
            assert_eq!(at, &location(&target));
            assert_ne!(*code, 0);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn s02_3_3_an_unreachable_server_is_a_location_failure_with_a_code() {
    let server = Location::parse(&wide(r"\\flex-dir-nowhere.invalid")).unwrap();
    let l = list_with(server.clone(), true, Cancel::new(), |_| {});
    match l.end {
        Err(Halt::Failed(Failure::Location { at, code, .. })) => {
            assert_eq!(at, server);
            assert_ne!(code, 0);
        }
        other => panic!("{other:?}"),
    }
}

#[rustfmt::skip]
const RETRY: &[(&str, u32, bool)] = &[
    (r"\\10.10.10.23\home\gone", 5, true),
    (r"C:\Windows\System32\config", 5, false),
    (r"\\10.10.10.23\home\gone", 3, false),
    (r"\\10.10.10.23\home\gone", 2, false),
    // IOException in the C# test: any other code.
    (r"\\10.10.10.23\home\gone", 32, false),
];

#[test]
fn s02_3_2_only_a_network_access_denial_is_asked_again() {
    for &(path, code, retry) in RETRY {
        let at = Location::parse(&wide(path)).unwrap();
        assert_eq!(retries_open(&at, code), retry, "{path} {code}");
    }
}

#[rustfmt::skip]
const SHARES: &[(&str, Option<&str>)] = &[
    (r"\\server\공유", Some("공유")),
    (r"\\10.10.10.23\home", Some("home")),
    (r"\\server\C$", None),
    (r"\\server\IPC$", None),
    (r"\\server\", None),
    ("", None),
    // Derived from code: a `$` inside the name is not an admin share.
    (r"\\server\a$b", Some("a$b")),
];

#[test]
fn s02_3_3_share_names_from_remote_names() {
    for &(remote, name) in SHARES {
        assert_eq!(
            share_name(&wide(remote)).map(|w| w.to_display()),
            name.map(str::to_owned),
            "{remote}"
        );
    }
}

#[test]
fn s02_3_3_shares_are_directories_without_size_or_time() {
    let e = source::shares::share_entry(&wide("공유"));
    assert_eq!(e.name.units(), wide("공유"));
    assert!(e.flags.contains(Flags::DIRECTORY));
    assert_eq!(e.size, 0);
    assert_eq!(e.modified, None);
}
