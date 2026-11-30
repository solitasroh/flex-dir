//! Measurement, not a pass/fail test: the cost of one streamed batch once a results list is
//! huge, without and with a group key (spec 07 §8). Run in release and read the table:
//!
//!   cargo test --release -p flexdir-core --test s07_08_results_perf -- --ignored --nocapture
use std::time::{Duration, Instant};

use flexdir_core::command::Command;
use flexdir_core::effect::{Reply, Slot};
use flexdir_core::msg::{Input, Target};
use flexdir_core::search::Counts;
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{below, dir, Harness};

const BATCH: usize = 256;
const TOTAL: usize = 500_000;
const FOLDERS: usize = 2_000;

#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn one_batch_into_half_a_million_rows() {
    measure(None);
}

#[test]
#[ignore = "measurement: run in release with --ignored --nocapture"]
fn one_batch_into_half_a_million_grouped_rows() {
    measure(Some(SortKey::Name));
}

fn measure(group: Option<SortKey>) {
    let mut h = Harness::new();
    h.open("C:\\a", vec![dir("one")]);
    let origin = h.active_tab();
    h.input(Input::SearchEdit {
        tab: origin,
        text: "f".into(),
    });
    h.input(Input::SearchSubmit { tab: origin });
    let results = h.active_tab();
    let key = h.take_effects().io(results, Slot::Search);
    h.command(Command::GroupBy(group), Target::Active);
    h.take_effects();

    // Rows arrive in walk order: folder by folder, so a batch lands all over the sorted list.
    let mut rows: Vec<_> = (0..TOTAL)
        .map(|i| below(&format!("d{}\\f{}.txt", i % FOLDERS, i), i as i64))
        .collect();
    let mut sent = 0u64;
    let mut slowest = Duration::ZERO;
    let mut marks = Vec::new();
    let begun = Instant::now();
    while !rows.is_empty() {
        let batch: Vec<_> = rows.drain(..BATCH.min(rows.len())).collect();
        sent += batch.len() as u64;
        let t = Instant::now();
        h.reply(
            key,
            Reply::Found {
                rows: batch,
                counts: Counts {
                    found: sent,
                    folders: 0,
                    skipped: 0,
                },
            },
        );
        let took = t.elapsed();
        slowest = slowest.max(took);
        if sent as usize % 100_000 < BATCH {
            let t = Instant::now();
            let _ = h.view();
            marks.push((sent, took, t.elapsed()));
        }
    }
    let whole = begun.elapsed();
    println!("rows     batch ms   view ms");
    for (n, batch, view) in marks {
        println!(
            "{n:>7} {:>9.2} {:>9.2}",
            batch.as_secs_f64() * 1e3,
            view.as_secs_f64() * 1e3
        );
    }
    println!("grouped by {group:?}");
    println!(
        "all {TOTAL} rows in {:.2} s, slowest batch {:.2} ms",
        whole.as_secs_f64(),
        slowest.as_secs_f64() * 1e3
    );
}
