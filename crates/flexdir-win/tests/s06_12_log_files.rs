//! Spec 06 §11.5 `error.log` and §12.1 `perf.log`: where they go and how they are written.
//! Line formats are `flexdir_core::persist::logs`; these tests only check the writing.
#![cfg(windows)]

#[path = "common/temp.rs"]
mod temp;

use std::time::Duration;

use flexdir_core::item::UtcTicks;
use flexdir_core::persist::{error_entry, iso_local, perf_line, PerfPoint};
use flexdir_win::logs;
use temp::{location, TempDir};

/// 2026-08-11T05:23:11Z, shown at +09:00 as 14:23:11.
const AT: UtcTicks = UtcTicks(639_220_225_910_000_000);

#[test]
fn s06_11_5_file_names() {
    assert_eq!(logs::ERROR_LOG, "error.log");
    assert_eq!(logs::PERF_LOG, "perf.log");
}

#[test]
fn s06_11_5_error_entries_append_and_create_the_folder() {
    let dir = TempDir::new("error-log");
    let state = dir.path().join("flex-dir");
    let at = iso_local(AT, 540);
    logs::error(
        &location(&state),
        &error_entry(&at, true, "패닉: 우클릭 한 번에 죽었다"),
    );
    logs::error(&location(&state), &error_entry(&at, false, "two\nlines"));
    let text = String::from_utf8(std::fs::read(state.join("error.log")).unwrap()).unwrap();
    assert!(
        text.starts_with("2026-08-11T14:23:11+09:00\trecovered\t패닉"),
        "{text:?}"
    );
    assert_eq!(text.matches("\r\n\r\n").count(), 2, "{text:?}");
    assert!(text.contains("\r\n\r\n2026-08-11T14:23:11+09:00\tfatal\ttwo\nlines\r\n\r\n"));
}

#[test]
fn s06_11_5_error_log_is_utf8_without_bom() {
    let dir = TempDir::new("error-bom");
    logs::error(&dir.location(), "가\r\n\r\n");
    assert_eq!(
        std::fs::read(dir.path().join("error.log")).unwrap(),
        "가\r\n\r\n".as_bytes()
    );
}

#[test]
fn s06_11_5_a_failed_write_is_swallowed() {
    let dir = TempDir::new("error-blocked");
    std::fs::create_dir(dir.path().join("error.log")).unwrap();
    logs::error(&dir.location(), "lost\r\n\r\n");
    assert!(dir.path().join("error.log").is_dir());
}

#[test]
fn s06_12_1_perf_lines_append() {
    let dir = TempDir::new("perf-log");
    let at = iso_local(AT, 540);
    logs::perf(
        &dir.location(),
        &perf_line(&at, PerfPoint::ColdStart, Duration::from_millis(812)),
    );
    logs::perf(
        &dir.location(),
        &perf_line(&at, PerfPoint::FirstItem, Duration::from_millis(400)),
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("perf.log")).unwrap(),
        "2026-08-11T14:23:11+09:00\tColdStart\t812\t1500\tok\r\n\
         2026-08-11T14:23:11+09:00\tFirstItem\t400\t150\tover\r\n"
    );
}

#[test]
fn s06_12_1_twenty_at_once_all_land_whole() {
    let dir = TempDir::new("perf-twenty");
    let state = dir.location();
    let at = iso_local(AT, 540);
    let writers: Vec<_> = (0..20u64)
        .map(|i| {
            let state = state.clone();
            let line = perf_line(&at, PerfPoint::FirstItem, Duration::from_millis(i));
            std::thread::spawn(move || logs::perf(&state, &line))
        })
        .collect();
    for w in writers {
        w.join().unwrap();
    }
    let text = std::fs::read_to_string(dir.path().join("perf.log")).unwrap();
    let mut ms: Vec<u64> = text
        .split_terminator("\r\n")
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            assert_eq!(fields.len(), 5, "{line:?}");
            fields[2].parse().unwrap()
        })
        .collect();
    ms.sort_unstable();
    assert_eq!(ms, (0..20).collect::<Vec<_>>());
}

#[test]
fn s06_12_1_a_failed_write_is_swallowed() {
    let dir = TempDir::new("perf-blocked");
    std::fs::create_dir(dir.path().join("perf.log")).unwrap();
    logs::perf(&dir.location(), "lost\r\n");
    assert!(dir.path().join("perf.log").is_dir());
}
