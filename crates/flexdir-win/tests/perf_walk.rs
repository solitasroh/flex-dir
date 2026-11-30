//! Measurement, not a pass/fail test: the walk of spec 07 §8 against `fd` on the same tree.
//! Run in release and read the table:
//!
//!   cargo test --release -p flexdir-win --test perf_walk -- --ignored --nocapture
//!
//! The tree (20,001 folders, ten files each, at most eight deep) is made under the temp
//! directory and removed at the end. Each figure is the middle of five runs after one warm-up
//! run, so the folder records are in the system's cache for both tools.
#![cfg(windows)]

#[path = "common/temp.rs"]
mod temp;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use flexdir_core::location::Location;
use flexdir_core::search::Query;
use flexdir_win::source::walk::{walk, Walk};
use flexdir_win::Cancel;
use temp::TempDir;

const FOLDERS: usize = 20_000;
const FILES_PER_FOLDER: usize = 10;
const BRANCHES: usize = 4;
const RUNS: usize = 5;

/// Folder `i` hangs under folder `(i - 1) / BRANCHES`; 0 is the start folder. Every folder,
/// the start folder first.
fn make_tree(root: &Path) -> Vec<PathBuf> {
    let mut paths = vec![root.to_path_buf()];
    for i in 1..=FOLDERS {
        let parent = paths[(i - 1) / BRANCHES].clone();
        let path = parent.join(format!("d{i}"));
        std::fs::create_dir(&path).expect("folder");
        paths.push(path);
    }
    for (i, folder) in paths.iter().enumerate() {
        for j in 0..FILES_PER_FOLDER {
            let name = match j {
                // One in a hundred files is a "needle"; one in ten folders has a `.rs`.
                0 if i % 10 == 0 => format!("needle-{i}.txt"),
                1 if i % 10 == 0 => format!("main-{i}.rs"),
                _ => format!("f{j}-{i}.dat"),
            };
            std::fs::write(folder.join(name), b"").expect("file");
        }
    }
    paths
}

/// Time spent in each call of one folder read the way the walk reads it, summed over every
/// folder on one thread: open, the reads to the end, close.
fn phases(folders: &[PathBuf]) -> (Duration, Duration, Duration) {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FileFullDirectoryInfo, GetFileInformationByHandleEx,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    let (mut open, mut read, mut close) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    let mut buf = vec![0u64; 64 * 1024 / 8];
    for folder in folders {
        let wide: Vec<u16> = "\\\\?\\"
            .encode_utf16()
            .chain(folder.as_os_str().encode_wide())
            .chain([0])
            .collect();
        let t = Instant::now();
        // SAFETY: `wide` is NUL-terminated; the handle is closed below.
        let h = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                None,
            )
        }
        .expect("open");
        open += t.elapsed();
        let t = Instant::now();
        // SAFETY: `buf` is 8-aligned and as long as told.
        while unsafe {
            GetFileInformationByHandleEx(
                h,
                FileFullDirectoryInfo,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
            )
        }
        .is_ok()
        {}
        read += t.elapsed();
        let t = Instant::now();
        // SAFETY: opened above, closed once.
        let _ = unsafe { CloseHandle(h) };
        close += t.elapsed();
    }
    (open, read, close)
}

/// The same folders through `std::fs::read_dir`, as `fd` reads them, on one thread.
fn std_reads(folders: &[PathBuf]) -> Duration {
    let t = Instant::now();
    for folder in folders {
        for entry in std::fs::read_dir(folder).expect("read_dir") {
            let _ = entry.expect("entry").file_type();
        }
    }
    t.elapsed()
}

/// How deep the last folder is: the deepest one.
fn depth() -> usize {
    let mut i = FOLDERS;
    let mut d = 0;
    while i > 0 {
        i = (i - 1) / BRANCHES;
        d += 1;
    }
    d
}

/// (first hit, whole walk, hits) for one walk.
fn ours(start: &Location, text: &str, threads: usize) -> (Duration, Duration, u64) {
    let query = Query::parse(text, false).expect("query");
    let begun = Instant::now();
    let mut first = None;
    let counts = walk(
        &Walk {
            start,
            query: &query,
            show_hidden: true,
            threads,
        },
        &Cancel::new(),
        &mut |batch, _| {
            if first.is_none() && !batch.is_empty() {
                first = Some(begun.elapsed());
            }
        },
    )
    .expect("walks");
    (first.unwrap_or_default(), begun.elapsed(), counts.found)
}

/// (whole run, hits) of `fd` with the flags spec 07 §8 names.
fn fd(root: &Path, args: &[&str]) -> (Duration, u64) {
    let begun = Instant::now();
    let out = Command::new("fd")
        .args(["--hidden", "--no-ignore"])
        .args(args)
        .arg(root)
        .output()
        .expect("fd runs");
    let elapsed = begun.elapsed();
    assert!(out.status.success(), "{out:?}");
    let hits = out.stdout.iter().filter(|&&b| b == b'\n').count() as u64;
    (elapsed, hits)
}

fn middle(mut values: Vec<Duration>) -> Duration {
    values.sort();
    values[values.len() / 2]
}

fn ms(d: Duration) -> String {
    format!("{:8.1}", d.as_secs_f64() * 1000.0)
}

#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn walking_20k_folders_against_fd() {
    if Command::new("fd").arg("--version").output().is_err() {
        println!("fd is not installed: the comparison was not made");
        return;
    }
    let dir = TempDir::new("perf-walk");
    let made = Instant::now();
    let folders = make_tree(dir.path());
    println!(
        "tree: {} folders, {} files, depth {}, made in {:.1} s",
        FOLDERS + 1,
        (FOLDERS + 1) * FILES_PER_FOLDER,
        depth(),
        made.elapsed().as_secs_f64()
    );

    // One thread, per call, after a warm-up of each.
    let _ = (phases(&folders), std_reads(&folders));
    let (open, read, close) = phases(&folders);
    let calls = open + read + close;
    let std = std_reads(&folders);
    let per = |d: Duration| d.as_secs_f64() * 1e6 / folders.len() as f64;
    println!(
        "one thread, per folder: open {:.1} us, read {:.1} us, close {:.1} us = {:.1} us; read_dir {:.1} us",
        per(open),
        per(read),
        per(close),
        per(calls),
        per(std)
    );

    let cases: [(&str, &str, &[&str]); 2] = [
        ("needle", "needle", &["--fixed-strings", "needle"]),
        ("*.rs", "*.rs", &["--glob", "*.rs"]),
    ];
    println!(
        "{:<8} {:>7} {:>10} {:>10} {:>10} {:>8}",
        "query", "threads", "first ms", "whole ms", "fd ms", "ratio"
    );
    for (label, text, fd_args) in cases {
        // Warm-up: both tools once, so neither pays for a cold cache.
        let start = dir.location();
        let _ = ours(&start, text, 8);
        let (_, fd_hits) = fd(dir.path(), fd_args);
        let fd_ms = middle((0..RUNS).map(|_| fd(dir.path(), fd_args).0).collect());
        let j1 = [&["-j", "1"][..], fd_args].concat();
        let fd1_ms = middle((0..RUNS).map(|_| fd(dir.path(), &j1).0).collect());
        let one = middle((0..RUNS).map(|_| ours(&start, text, 1).1).collect());
        println!(
            "{label:<8} one thread: ours {} fd -j 1 {} ratio {:.2}",
            ms(one),
            ms(fd1_ms),
            one.as_secs_f64() / fd1_ms.as_secs_f64()
        );
        for threads in [4, 8, 16, 24, 28] {
            let runs: Vec<_> = (0..RUNS).map(|_| ours(&start, text, threads)).collect();
            let hits = runs[0].2;
            assert_eq!(hits, fd_hits, "{label}: the same hits as fd");
            let first = middle(runs.iter().map(|r| r.0).collect());
            let whole = middle(runs.iter().map(|r| r.1).collect());
            println!(
                "{:<8} {:>7} {} {} {} {:>8.2}",
                label,
                threads,
                ms(first),
                ms(whole),
                ms(fd_ms),
                whole.as_secs_f64() / fd_ms.as_secs_f64()
            );
        }
    }
}
