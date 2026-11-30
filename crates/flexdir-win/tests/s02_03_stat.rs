//! Spec 02 §3.2 single lookup (`TryGetItem`), used to reread names after watch changes.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/temp.rs"]
mod temp;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use flexdir_core::error::ErrorKind;
use flexdir_core::item::{Entry, Flags, RowTexts, UtcTicks};
use flexdir_core::location::Location;
use flexdir_core::sort::{ItemOrder, SortSpec};
use flexdir_core::text::WStr;
use flexdir_win::source::RowPrep;
use flexdir_win::stat::stat;
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use temp::{location, TempDir};

type Looked = Result<Vec<(WStr, Option<Arc<Entry>>)>, Halt>;

fn texts(e: &Entry) -> RowTexts {
    RowTexts {
        size: Arc::from(e.size.to_string()),
        modified: Arc::from(""),
        type_name: Arc::from(""),
    }
}

fn look_with(folder: Location, names: &[&str], show_hidden: bool, cancel: Cancel) -> Looked {
    let names: Vec<WStr> = names.iter().map(|&n| WStr::from(n)).collect();
    within(Duration::from_secs(20), move || {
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
        stat(&folder, &names, &prep, &cancel)
    })
}

fn look(folder: Location, names: &[&str]) -> Looked {
    look_with(folder, names, true, Cancel::new())
}

fn one(r: Looked) -> Option<Arc<Entry>> {
    let mut v = r.expect("lookup");
    assert_eq!(v.len(), 1);
    v.pop().unwrap().1
}

#[test]
fn s02_3_2_a_folder_comes_back_as_a_directory_named_as_asked() {
    let dir = TempDir::new("stat-dir");
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    let e = one(look(dir.location(), &["sub"])).expect("found");
    assert!(e.is_dir());
    assert_eq!(e.name.raw().to_display(), "sub");
    assert_eq!(e.size, 0);
}

#[test]
fn s02_3_2_a_file_comes_back_with_size_time_and_row_texts() {
    let dir = TempDir::new("stat-file");
    let file = dir.path().join("a.bin");
    std::fs::write(&file, vec![0u8; 77]).unwrap();
    let at = UNIX_EPOCH + Duration::from_secs(1_772_600_767);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(at)
        .unwrap();
    let e = one(look(dir.location(), &["a.bin"])).expect("found");
    assert_eq!(e.size, 77);
    assert_eq!(
        e.modified,
        Some(UtcTicks(
            621_355_968_000_000_000 + 1_772_600_767 * 10_000_000
        ))
    );
    assert_eq!(&*e.texts.size, "77");
}

#[test]
fn s02_3_2_names_keep_their_order_and_spelling() {
    let dir = TempDir::new("stat-order");
    std::fs::write(dir.path().join("B.txt"), b"").unwrap();
    let got = look(dir.location(), &["b.txt", "gone.txt"]).expect("lookup");
    let names: Vec<String> = got.iter().map(|(n, _)| n.to_display()).collect();
    assert_eq!(names, vec!["b.txt", "gone.txt"]);
    // Named by the asked location's last component, as C# built it.
    assert_eq!(
        got[0].1.as_ref().expect("found").name.raw().to_display(),
        "b.txt"
    );
    assert!(got[1].1.is_none());
}

#[test]
fn s02_3_2_an_item_in_a_missing_folder_is_none() {
    let dir = TempDir::new("stat-missing");
    let missing = location(&dir.path().join("nowhere"));
    assert!(one(look(missing, &["a.txt"])).is_none());
}

#[test]
fn s02_3_2_a_hidden_item_reads_as_none_when_hidden_are_not_shown() {
    let dir = TempDir::new("stat-hidden");
    let file = dir.path().join("h.txt");
    std::fs::write(&file, b"").unwrap();
    assert!(Command::new("attrib")
        .arg("+h")
        .arg(&file)
        .status()
        .unwrap()
        .success());
    assert!(one(look_with(dir.location(), &["h.txt"], false, Cancel::new())).is_none());
    let shown = one(look(dir.location(), &["h.txt"])).expect("shown");
    assert!(shown.flags.contains(Flags::HIDDEN));
}

#[test]
fn s02_3_2_a_cancelled_token_makes_no_os_call() {
    let dir = TempDir::new("stat-precancel");
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        look_with(dir.location(), &["a"], true, cancel).err(),
        Some(Halt::Cancelled)
    );
}

#[test]
fn s02_3_2_access_denied_is_a_failure_not_none() {
    let dir = TempDir::new("stat-denied");
    let locked = dir.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    let file = locked.join("a.txt");
    std::fs::write(&file, b"").unwrap();
    let icacls = |at: &Path, args: [&str; 2]| {
        assert!(Command::new("icacls")
            .arg(at)
            .args(args)
            .output()
            .unwrap()
            .status
            .success());
    };
    // Either the file's own read-attributes right or the parent's list right lets it through.
    icacls(&file, ["/deny", "*S-1-1-0:(RA)"]);
    icacls(&locked, ["/deny", "*S-1-1-0:(RD)"]);
    let r = look(location(&locked), &["a.txt"]);
    icacls(&locked, ["/remove:d", "*S-1-1-0"]);
    icacls(&file, ["/remove:d", "*S-1-1-0"]);
    assert_eq!(
        r.err(),
        Some(Halt::Failed(Failure::Location {
            kind: ErrorKind::AccessDenied,
            at: location(&locked.join("a.txt")),
            code: 5
        }))
    );
}

/// Win32 path parsing drops a trailing dot; only the verbatim form creates such a name.
fn verbatim(p: &Path) -> PathBuf {
    let mut v = OsString::from(r"\\?\");
    v.push(p);
    PathBuf::from(v)
}

#[test]
fn s02_3_2_a_trailing_dot_name_reads_its_trimmed_twin_as_dotnet_does() {
    // Measured with pwsh (.NET 10) on the same two files: `FileInfo("…\a.").Length` is 1.
    let dir = TempDir::new("stat-dot");
    std::fs::write(verbatim(&dir.path().join("a")), b"1").unwrap();
    std::fs::write(verbatim(&dir.path().join("a.")), b"22").unwrap();
    let e = one(look(dir.location(), &["a."])).expect("found");
    assert_eq!(e.size, 1);
}

#[test]
fn s02_3_2_a_name_past_max_path_is_still_found() {
    let dir = TempDir::new("stat-long");
    let name = "y".repeat(255);
    std::fs::write(dir.path().join(&name), b"").unwrap();
    assert!(dir.path().join(&name).as_os_str().len() > 260);
    assert!(one(look(dir.location(), &[name.as_str()])).is_some());
}
