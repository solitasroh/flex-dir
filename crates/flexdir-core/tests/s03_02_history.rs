//! Spec 03 §2.2: pane history.
use flexdir_core::history::History;
use flexdir_core::location::Location;
use flexdir_core::text::WStr;

#[derive(Clone, Copy, Debug)]
enum Step {
    Go(&'static str),
    /// Expected destination; `None` = nothing to go to.
    Back(Option<&'static str>),
    Forward(Option<&'static str>),
}
use Step::{Back, Forward, Go};

fn loc(path: &str) -> Location {
    Location::parse(WStr::from(path).units()).expect("valid path")
}

/// (steps, current after them, can go back, can go forward)
#[rustfmt::skip]
const CASES: &[(&[Step], Option<&str>, bool, bool)] = &[
    (&[], None, false, false),
    (&[Back(None), Forward(None)], None, false, false),
    (&[Go(r"C:\a")], Some(r"C:\a"), false, false),
    (&[Go(r"C:\a"), Go(r"C:\b"), Back(Some(r"C:\a"))], Some(r"C:\a"), false, true),
    (&[Go(r"C:\a"), Go(r"C:\b"), Back(Some(r"C:\a")), Forward(Some(r"C:\b"))], Some(r"C:\b"), true, false),
    (&[Go(r"C:\a"), Go(r"C:\b"), Back(Some(r"C:\a")), Go(r"C:\c")], Some(r"C:\c"), true, false),
    (&[Go(r"C:\a"), Go(r"C:\b"), Back(Some(r"C:\a")), Go(r"C:\c"), Back(Some(r"C:\a"))], Some(r"C:\a"), false, true),
    (&[Go(r"C:\a"), Go(r"C:\b"), Go(r"C:\b"), Back(Some(r"C:\a"))], Some(r"C:\a"), false, true),
    (&[Go(r"C:\a"), Go(r"C:\b"), Back(Some(r"C:\a")), Go(r"C:\a"), Forward(Some(r"C:\b"))], Some(r"C:\b"), true, false),
    (&[Go(r"C:\a"), Go(r"C:\b"), Back(Some(r"C:\a")), Go(r"c:\A")], Some(r"C:\a"), false, true),
    (&[Go(r"C:\Temp"), Go(r"c:\temp")], Some(r"C:\Temp"), false, false),
    (&[Go(r"C:\a"), Back(None)], Some(r"C:\a"), false, false),
    (&[Go(r"C:\a"), Go(r"C:\b"), Forward(None)], Some(r"C:\b"), true, false),
    (&[Go(r"C:\a\b"), Go(r"C:\a"), Back(Some(r"C:\a\b"))], Some(r"C:\a\b"), false, true),
];

#[test]
fn s03_2_2_history() {
    for &(steps, current, back, forward) in CASES {
        let mut h = History::default();
        for &step in steps {
            match step {
                Go(path) => h.navigate(loc(path)),
                Back(to) => assert_eq!(h.back().cloned(), to.map(loc), "{steps:?}: {step:?}"),
                Forward(to) => {
                    assert_eq!(h.forward().cloned(), to.map(loc), "{steps:?}: {step:?}")
                }
            }
        }
        assert_eq!(h.current().cloned(), current.map(loc), "{steps:?}");
        assert_eq!(h.can_go_back(), back, "{steps:?} back");
        assert_eq!(h.can_go_forward(), forward, "{steps:?} forward");
    }
}

#[test]
fn s03_2_2_keeps_the_newest_hundred() {
    let mut h = History::default();
    for i in 0..110 {
        h.navigate(loc(&format!(r"C:\f{i}")));
    }
    let mut steps = 0;
    while h.back().is_some() {
        steps += 1;
        assert!(steps <= History::MAX, "back ran past the cap");
    }
    assert_eq!(steps, 99);
    assert_eq!(h.current(), Some(&loc(r"C:\f10")));
    while h.forward().is_some() {}
    assert_eq!(h.current(), Some(&loc(r"C:\f109")));
    assert!(!h.can_go_forward());
}
