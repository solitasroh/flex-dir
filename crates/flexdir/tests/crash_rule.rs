//! A panic's way out of the runtime: the core's crash rule decides, a survived one asks for
//! an `error.log` entry, and the one too many reaches the window's host as the entry it must
//! write before the process ends. The windowless backend stands in for the screen.
use std::cell::RefCell;
use std::rc::Rc;

use flexdir::runtime::{Machine, Now};
use flexdir::ui::Main;
use flexdir_core::effect::{Effect, IoRequest, Job, UiAction};
use flexdir_core::item::{Culture, TimeZone, UtcTicks};
use flexdir_core::msg::{Life, Msg};

struct Utc;
impl TimeZone for Utc {
    fn offset_minutes_at(&self, _utc: UtcTicks) -> i32 {
        0
    }
}

/// A clock that stands still: every panic falls in the same minute.
fn machine() -> Machine {
    Machine {
        culture: Culture {
            group_separator: ",".into(),
            decimal_separator: ".".into(),
            date_separator: "-".into(),
            time_separator: ":".into(),
            short_date: "yyyy-MM-dd".into(),
            short_time: "tt h:mm".into(),
            am: "오전".into(),
            pm: "오후".into(),
        },
        tz: Box::new(Utc),
        clock: Box::new(|| Now {
            utc: UtcTicks(639_028_224_000_000_000),
            mono_ms: 0,
        }),
        double_click_ms: 500,
        drag_threshold: (4.0, 4.0),
        profile_folder: None,
        state_folder: None,
    }
}

#[test]
fn five_panics_in_a_minute_are_logged_and_the_sixth_goes_to_the_host_as_fatal() {
    i_slint_backend_testing::init_no_event_loop();
    let ui = Main::new().expect("the window builds");
    let recorded = Rc::new(RefCell::new(Vec::new()));
    let asked = recorded.clone();
    let rt = flexdir::start(&ui, machine(), move |effect| {
        if let Effect::Io(IoRequest {
            job: Job::ErrorRecord(entry),
            ..
        }) = effect
        {
            asked.borrow_mut().push(entry);
        }
    });
    let fatal = Rc::new(RefCell::new(Vec::new()));
    let reached = fatal.clone();
    rt.set_host(move |action, _| match action {
        UiAction::Fatal { entry } => {
            reached.borrow_mut().push(entry);
            None
        }
        other => Some(other),
    });

    for n in 1..=6 {
        rt.dispatch(Msg::Life(Life::Panicked {
            what: format!("boom {n}\r\n   at src\\somewhere.rs:{n}"),
        }));
    }

    let recorded = recorded.borrow();
    assert_eq!(recorded.len(), 5);
    for (n, entry) in recorded.iter().enumerate() {
        let n = n + 1;
        let wanted = format!("\trecovered\tboom {n}\r\n   at src\\somewhere.rs:{n}\r\n\r\n");
        assert!(entry.ends_with(&wanted), "{entry:?}");
    }
    let fatal = fatal.borrow();
    assert_eq!(fatal.len(), 1, "the host gets the one entry it must write");
    assert!(
        fatal[0].ends_with("\tfatal\tboom 6\r\n   at src\\somewhere.rs:6\r\n\r\n"),
        "{:?}",
        fatal[0]
    );
    assert!(fatal[0].starts_with("2026-"), "{:?}", fatal[0]);
}
