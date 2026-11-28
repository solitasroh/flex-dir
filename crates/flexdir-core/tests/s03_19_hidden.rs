//! Spec 03 §19: hidden and system items in the list, in watch updates, and what a change of
//! the setting does.
use flexdir_core::effect::{Job, Slot};
use flexdir_core::item::{Flags, FolderChange};
use flexdir_core::settings::Settings;
use flexdir_core::testing::{entry, file, loc, Harness};
use flexdir_core::text::WStr;

fn asked_show_hidden(h: &mut Harness) -> bool {
    let tab = h.active_tab();
    match h.take_effects().job(tab, Slot::Enumerate) {
        Job::Enumerate { prep, .. } => prep.show_hidden,
        _ => panic!("the enumerate slot carries an enumeration"),
    }
}

/// The executor filters with the policy the enumeration carries: off by default.
#[test]
fn s03_19_the_listing_is_asked_with_the_panes_policy() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    assert!(!asked_show_hidden(&mut h));
    // A folder with nothing but hidden items arrives as no batch at all.
    assert_eq!(h.status(), "빈 폴더");

    let mut h = Harness::with_settings(Settings {
        show_hidden: true,
        ..Settings::default()
    });
    h.open("C:\\a", vec![]);
    assert!(asked_show_hidden(&mut h));
}

/// A reread entry that is hidden or system counts as gone, unless hidden items are shown.
#[test]
fn s03_19_a_watch_update_passes_the_same_policy() {
    #[rustfmt::skip]
    const CASES: &[(bool, Flags, &[&str])] = &[
        (false, Flags::HIDDEN, &["a"]),
        (false, Flags::SYSTEM, &["a"]),
        (false, Flags::NONE,   &["a", "b"]),
        (true,  Flags::HIDDEN, &["a", "b"]),
        (true,  Flags::SYSTEM, &["a", "b"]),
    ];
    for &(show_hidden, flags, list) in CASES {
        let settings = Settings {
            show_hidden,
            ..Settings::default()
        };
        // `b` appears with the flags: it must not show up when hidden.
        let mut h = Harness::with_settings(settings.clone());
        h.open("C:\\a", vec![file("a", 1)]);
        let b = WStr::from("b");
        h.change(
            vec![FolderChange::Added(b.clone())],
            vec![entry("b", 1, flags)],
        );
        assert_eq!(h.names(), list, "added, show {show_hidden} {flags:?}");

        // `b` gains the flags: it must leave the list when hidden.
        let mut h = Harness::with_settings(settings);
        h.open("C:\\a", vec![file("a", 1), file("b", 1)]);
        h.change(vec![FolderChange::Changed(b)], vec![entry("b", 1, flags)]);
        assert_eq!(h.names(), list, "changed, show {show_hidden} {flags:?}");
        assert_eq!(h.status(), format!("항목 {}개", list.len()));
    }
}

/// Changing the setting rereads the visible pane's active tab with the new policy.
#[test]
fn s03_19_changing_the_setting_rereads_with_the_new_policy() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![file("a", 1)]);
    h.take_effects();

    h.set_show_hidden(true);
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\a")));
    h.answer_view(None);
    assert!(asked_show_hidden(&mut h));

    // A tab that has opened nothing only takes the value: the setting is saved, no more.
    let mut h = Harness::new();
    h.take_effects();
    h.set_show_hidden(true);
    let fx = h.take_effects();
    assert!(matches!(fx.jobs()[..], [(_, Job::SaveSettings(_))]));
    h.open("C:\\a", vec![]);
    assert!(asked_show_hidden(&mut h));
}
