//! Spec 02 §1: the STA work queue.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Barrier};
use std::time::{Duration, Instant};

use flexdir_win::sta::{Closed, StaPool};
use flexdir_win::{Cancel, Failure, Halt};
use limit::within;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoGetApartmentType, APTTYPE, APTTYPEQUALIFIER, APTTYPE_MAINSTA, APTTYPE_STA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SendMessageTimeoutW, HWND_MESSAGE, SMTO_NORMAL,
    WINDOW_EX_STYLE, WINDOW_STYLE, WM_NULL,
};

const SHORT: Duration = Duration::from_secs(10);

fn pool(n: usize, tag: &str) -> StaPool {
    StaPool::new(NonZeroUsize::new(n).unwrap(), tag)
}

fn apartment() -> APTTYPE {
    let (mut kind, mut qualifier) = (APTTYPE::default(), APTTYPEQUALIFIER::default());
    // SAFETY: both out-pointers are valid locals.
    unsafe { CoGetApartmentType(&mut kind, &mut qualifier) }.expect("COM is initialized");
    kind
}

#[test]
fn s02_1_job_runs_on_an_sta_thread() {
    within(SHORT, || {
        let p = pool(1, "sta-check");
        // The first STA in a process is the main STA; either is single-threaded.
        let kind = p.run(Cancel::new(), apartment).unwrap().wait().unwrap();
        assert!(kind == APTTYPE_STA || kind == APTTYPE_MAINSTA, "{kind:?}");
    });
}

#[test]
fn s02_1_job_runs_off_the_calling_thread_on_a_named_worker() {
    within(SHORT, || {
        let p = pool(2, "names");
        let caller = std::thread::current().id();
        let (id, name) = p
            .run(Cancel::new(), || {
                let t = std::thread::current();
                (t.id(), t.name().map(str::to_owned))
            })
            .unwrap()
            .wait()
            .unwrap();
        assert_ne!(id, caller);
        let name = name.expect("workers are named");
        assert!(
            name == "flex-dir shell names 0" || name == "flex-dir shell names 1",
            "{name}"
        );
    });
}

#[test]
fn s02_1_result_is_handed_back_as_is() {
    within(SHORT, || {
        let p = pool(1, "result");
        let r: Result<u32, String> = p
            .run(Cancel::new(), || Err("own error".to_string()))
            .unwrap()
            .wait()
            .unwrap();
        assert_eq!(r, Err("own error".to_string()));
    });
}

#[test]
fn s02_1_a_panicking_job_fails_and_the_queue_keeps_draining() {
    within(SHORT, || {
        let p = pool(1, "panic");
        let failed = p
            .run(Cancel::new(), || -> u32 { panic!("boom") })
            .unwrap()
            .wait();
        assert!(
            matches!(failed, Err(Halt::Failed(Failure::Other(ref m))) if m.contains("boom")),
            "{failed:?}"
        );
        assert_eq!(p.run(Cancel::new(), || 7).unwrap().wait(), Ok(7));
    });
}

#[test]
fn s02_1_a_job_cancelled_before_it_starts_never_runs() {
    within(SHORT, || {
        let p = pool(1, "precancel");
        let ran = Arc::new(AtomicBool::new(false));
        let token = Cancel::new();
        token.cancel();
        let seen = ran.clone();
        let r = p
            .run(token, move || seen.store(true, Ordering::SeqCst))
            .unwrap()
            .wait();
        assert_eq!(r, Err(Halt::Cancelled));
        // A later job on the only worker proves the cancelled one was passed over, not pending.
        p.run(Cancel::new(), || ()).unwrap().wait().unwrap();
        assert!(!ran.load(Ordering::SeqCst));
    });
}

#[test]
fn s02_1_cancel_releases_a_waiter_queued_behind_a_blocked_job() {
    within(SHORT, || {
        let p = pool(1, "queued");
        let (release, blocked) = mpsc::channel::<()>();
        let first = p
            .run(Cancel::new(), move || blocked.recv().is_ok())
            .unwrap();
        let token = Cancel::new();
        let second = p.run(token.clone(), || 2).unwrap();
        token.cancel();
        let start = Instant::now();
        assert_eq!(second.wait(), Err(Halt::Cancelled));
        assert!(start.elapsed() < Duration::from_secs(1));
        release.send(()).unwrap();
        assert_eq!(first.wait(), Ok(true));
    });
}

#[test]
fn s02_1_a_running_job_cancelled_resolves_cancelled_at_once() {
    within(SHORT, || {
        let p = pool(1, "running");
        let (release, blocked) = mpsc::channel::<()>();
        let (started_tx, started) = mpsc::channel::<()>();
        let token = Cancel::new();
        let t = p
            .run(token.clone(), move || {
                started_tx.send(()).unwrap();
                blocked.recv().is_ok()
            })
            .unwrap();
        started.recv().unwrap();
        token.cancel();
        assert_eq!(t.wait(), Err(Halt::Cancelled));
        release.send(()).unwrap();
    });
}

/// What a worker that put files on the clipboard owes afterwards: OLE renders them on
/// request, and the request is a message sent to a window of that thread. So is a call into
/// the apartment from another one.
#[test]
fn s02_1_an_idle_worker_answers_messages_sent_to_its_windows() {
    within(SHORT, || {
        let p = pool(1, "idle");
        let made = p.run(Cancel::new(), || {
            // SAFETY: a message-only window of a system class, made on the worker.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("STATIC"),
                    PCWSTR::null(),
                    WINDOW_STYLE(0),
                    0,
                    0,
                    0,
                    0,
                    Some(HWND_MESSAGE),
                    None,
                    None,
                    None,
                )
            };
            window.map(|w| w.0 as isize)
        });
        let window = made
            .unwrap()
            .wait()
            .unwrap()
            .expect("a window on the worker");

        // The worker is waiting for its next job now.
        let mut result = 0usize;
        // SAFETY: a message with no pointers; the result is a local.
        let answered = unsafe {
            SendMessageTimeoutW(
                HWND(window as *mut _),
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_NORMAL,
                3_000,
                Some(&mut result),
            )
        };

        let closing = p.run(Cancel::new(), move || {
            // SAFETY: the window is destroyed on the thread that made it.
            unsafe { DestroyWindow(HWND(window as *mut _)) }.is_ok()
        });
        assert_eq!(closing.unwrap().wait(), Ok(true));
        assert_ne!(
            answered.0, 0,
            "a message sent to the idle worker's window timed out"
        );
    });
}

#[test]
fn s02_1_n_workers_run_n_jobs_at_once() {
    within(SHORT, || {
        let p = pool(2, "overlap");
        let both = Arc::new(Barrier::new(2));
        let tickets: Vec<_> = (0..2)
            .map(|_| {
                let b = both.clone();
                p.run(Cancel::new(), move || {
                    b.wait();
                })
                .unwrap()
            })
            .collect();
        for t in tickets {
            t.wait().unwrap();
        }
    });
}

#[test]
fn s02_1_shutdown_twice_is_quiet_and_later_runs_are_refused() {
    within(SHORT, || {
        let p = pool(1, "twice");
        p.shutdown();
        p.shutdown();
        assert!(matches!(p.run(Cancel::new(), || ()), Err(Closed)));
    });
}

#[test]
fn s02_1_shutdown_lets_queued_jobs_drain() {
    within(SHORT, || {
        let p = pool(1, "drain");
        let tickets: Vec<_> = (0..3)
            .map(|i| p.run(Cancel::new(), move || i).unwrap())
            .collect();
        p.shutdown();
        let done: Vec<_> = tickets.into_iter().map(|t| t.wait().unwrap()).collect();
        assert_eq!(done, vec![0, 1, 2]);
    });
}

#[test]
fn s02_1_shutdown_waits_at_most_two_seconds_per_worker() {
    within(SHORT, || {
        let p = pool(1, "stuck");
        let _stuck = p
            .run(Cancel::new(), || std::thread::sleep(Duration::from_secs(6)))
            .unwrap();
        // Let the worker pick the job up so shutdown has something to wait for.
        std::thread::sleep(Duration::from_millis(100));
        let start = Instant::now();
        p.shutdown();
        let took = start.elapsed();
        assert!(
            took >= Duration::from_millis(1900) && took < Duration::from_secs(3),
            "{took:?}"
        );
    });
}

#[test]
#[should_panic]
fn s02_1_a_blank_tag_is_refused() {
    pool(1, " ");
}
