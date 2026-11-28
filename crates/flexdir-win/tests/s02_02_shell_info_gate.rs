//! Spec 02 §2: one process-wide gate in front of every `SHGetFileInfoW` path.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use flexdir_win::shell_info::gated;
use flexdir_win::{Cancel, Halt};
use limit::within;

const LIMIT: Duration = Duration::from_secs(20);

#[test]
fn s02_2_sixty_four_parallel_callers_never_overlap() {
    let (inside, most) = within(LIMIT, || {
        let inside = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let start = Arc::new(Barrier::new(64));
        let threads: Vec<_> = (0..64)
            .map(|_| {
                let (inside, most, start) = (inside.clone(), most.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    gated(&Cancel::new(), || {
                        let now = inside.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        std::thread::sleep(Duration::from_millis(1));
                        inside.fetch_sub(1, Ordering::SeqCst);
                    })
                    .unwrap();
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        (inside.load(Ordering::SeqCst), most.load(Ordering::SeqCst))
    });
    assert_eq!(inside, 0);
    assert_eq!(most, 1);
}

#[test]
fn s02_2_the_value_comes_back_as_is() {
    assert_eq!(gated(&Cancel::new(), || 42), Ok(42));
}

#[test]
fn s02_2_a_panic_inside_still_lets_the_next_caller_in() {
    let next = within(LIMIT, || {
        let thrown = catch_unwind(AssertUnwindSafe(|| {
            let _ = gated(&Cancel::new(), || panic!("inside the gate"));
        }));
        assert!(thrown.is_err());
        gated(&Cancel::new(), || "next")
    });
    assert_eq!(next, Ok("next"));
}

#[test]
fn s02_2_a_cancelled_token_does_not_enter() {
    let cancel = Cancel::new();
    cancel.cancel();
    let mut ran = false;
    assert_eq!(gated(&cancel, || ran = true), Err(Halt::Cancelled));
    assert!(!ran);
}

#[test]
fn s02_2_a_cancel_while_waiting_is_seen_at_once() {
    let waited = within(LIMIT, || {
        let holding = Arc::new(Barrier::new(2));
        let held = holding.clone();
        let holder = std::thread::spawn(move || {
            gated(&Cancel::new(), || {
                held.wait();
                std::thread::sleep(Duration::from_millis(1500));
            })
            .unwrap();
        });
        holding.wait();
        let cancel = Cancel::new();
        let trip = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            trip.cancel();
        });
        let started = Instant::now();
        let r = gated(&cancel, || ());
        let waited = started.elapsed();
        holder.join().unwrap();
        assert_eq!(r, Err(Halt::Cancelled));
        waited
    });
    assert!(waited < Duration::from_millis(1000), "{waited:?}");
}
