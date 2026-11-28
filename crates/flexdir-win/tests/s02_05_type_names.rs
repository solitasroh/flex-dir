//! Spec 02 §5: the "type" column text, one shell lookup per (extension, folder) per process.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;
#[path = "common/sta.rs"]
mod sta;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use flexdir_win::shell_info::{query_type_name, sentinel, type_name, TypeNames};
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use sta::on_sta;

const LIMIT: Duration = Duration::from_secs(30);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[rustfmt::skip]
const SENTINELS: &[(&str, bool, &str, u32)] = &[
    ("txt", false, "x.txt", 0x80),
    ("", false, "x", 0x80),
    ("", true, "x", 0x10),
    // A folder never takes its extension: "My.Folder" is still a folder.
    ("folder", true, "x", 0x10),
];

#[test]
fn s02_5_a_sentinel_name_that_does_not_exist() {
    for &(ext, dir, name, attrs) in SENTINELS {
        let (path, attributes) = sentinel(&wide(ext), dir);
        assert_eq!(path, wide(name), "{ext} {dir}");
        assert_eq!(attributes, attrs, "{ext} {dir}");
    }
}

type Lookup = Box<dyn Fn(&[u16], bool) -> Option<String> + Send + Sync>;

/// A cache over a fake shell that counts its calls and names each key, or fails for `fail`.
fn counted(fail: &'static str) -> (Arc<TypeNames<Lookup>>, Arc<AtomicU32>) {
    let calls = Arc::new(AtomicU32::new(0));
    let seen = calls.clone();
    let lookup: Lookup = Box::new(move |ext, dir| {
        seen.fetch_add(1, Ordering::SeqCst);
        let ext = String::from_utf16(ext).unwrap();
        (ext != fail).then(|| format!("{ext}:{dir}"))
    });
    (Arc::new(TypeNames::new(lookup)), calls)
}

fn ask(names: &Arc<TypeNames<Lookup>>, ext: &str, dir: bool) -> Result<String, Halt> {
    let (names, ext) = (names.clone(), wide(ext));
    on_sta(LIMIT, move || {
        names.get(&ext, dir, &Cancel::new()).map(|n| n.to_string())
    })
}

#[test]
fn s02_5_the_same_extension_ten_times_is_one_lookup() {
    let (names, calls) = counted("");
    for _ in 0..10 {
        assert_eq!(ask(&names, "txt", false), Ok("txt:false".into()));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn s02_5_folder_and_file_without_extension_are_two_keys() {
    let (names, calls) = counted("never");
    assert_eq!(ask(&names, "", true), Ok(":true".into()));
    assert_eq!(ask(&names, "", false), Ok(":false".into()));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn s02_5_a_failure_is_empty_and_cached_too() {
    let (names, calls) = counted("bad");
    assert_eq!(ask(&names, "bad", false), Ok(String::new()));
    assert_eq!(ask(&names, "bad", false), Ok(String::new()));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[rustfmt::skip]
const SAME_KEY: &[(&str, &str)] = &[
    ("txt", "TXT"),
    ("Jpg", "jPG"),
    // .NET ToLowerInvariant folds non-ASCII letters too.
    ("ÄBC", "äbc"),
];

#[test]
fn s02_5_extensions_are_lowercased_into_one_key() {
    for &(a, b) in SAME_KEY {
        let (names, calls) = counted("never");
        assert_eq!(ask(&names, a, false), ask(&names, b, false), "{a} {b}");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "{a} {b}");
    }
}

#[test]
fn s02_5_a_hit_is_readable_from_any_thread() {
    let (names, _) = counted("never");
    assert_eq!(names.cached(&wide("md"), false), None);
    ask(&names, "MD", false).unwrap();
    let hit = within(LIMIT, move || names.cached(&wide("md"), false));
    assert_eq!(hit.as_deref(), Some("md:false"));
}

#[test]
fn s02_5_a_cancelled_token_is_cancelled_not_empty() {
    let (names, calls) = counted("never");
    let r = on_sta(LIMIT, move || {
        let cancel = Cancel::new();
        cancel.cancel();
        names.get(&wide("txt"), false, &cancel)
    });
    assert_eq!(r, Err(Halt::Cancelled));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn s02_5_off_an_sta_a_miss_fails_without_asking() {
    let (names, calls) = counted("never");
    let r = within(LIMIT, move || {
        names.get(&wide("txt"), false, &Cancel::new())
    });
    assert!(matches!(r, Err(Halt::Failed(Failure::Other(_)))), "{r:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

fn real(ext: &str, dir: bool) -> String {
    let ext = wide(ext);
    on_sta(LIMIT, move || {
        type_name(&ext, dir, &Cancel::new()).unwrap().to_string()
    })
}

#[test]
fn s02_5_the_shell_names_real_types() {
    assert_eq!(real("txt", false), real("TXT", false));
    assert_ne!(real("txt", false), real("exe", false));
    let (folder, file) = (real("", true), real("", false));
    assert!(!folder.is_empty() && !file.is_empty());
    assert_ne!(folder, file);
    // Windows makes up "ZZZZZ 파일" for an unregistered extension.
    for ext in ["zzzzz", "존재하지않는확장자", "txt"] {
        assert!(!real(ext, false).is_empty(), "{ext}");
    }
}

#[test]
fn s02_5_the_real_lookup_is_asked_once() {
    let calls = Arc::new(AtomicU32::new(0));
    let seen = calls.clone();
    let lookup: Lookup = Box::new(move |ext, dir| {
        seen.fetch_add(1, Ordering::SeqCst);
        query_type_name(ext, dir)
    });
    let names = Arc::new(TypeNames::new(lookup));
    let first = ask(&names, "png", false).unwrap();
    let second = ask(&names, "png", false).unwrap();
    assert!(!first.is_empty());
    assert_eq!(first, second);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}
