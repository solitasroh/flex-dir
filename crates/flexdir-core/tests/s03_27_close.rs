//! Spec 03 §27: closing a pane cancels everything it started, and nothing that answers
//! afterwards reaches it.
use flexdir_core::effect::{CancelKey, Owner, Reply, Slot};
use flexdir_core::msg::Input;
use flexdir_core::state::TabId;
use flexdir_core::testing::{file, Harness};

#[test]
fn s03_27_closing_cancels_and_ignores_late_replies() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![file("a", 1)]);
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\b".into(),
    });
    let en = h.answer_view(None);
    let watch = h.watch_key();
    h.take_effects();

    h.close();
    let fx = h.take_effects();
    #[rustfmt::skip]
    const CANCELLED: &[Slot] = &[
        Slot::Watch, Slot::Tools, Slot::Enumerate,
        Slot::ViewState, Slot::Stat, Slot::Compute, Slot::FreeSpace, Slot::KnownFolders,
    ];
    for &slot in CANCELLED {
        assert!(fx.cancels(tab, slot), "{slot:?}");
    }
    assert!(h.take_pictures().cancels(tab, Slot::Visuals));
    assert_eq!(
        h.view().panes[0].tabs.len(),
        1,
        "the tab is gone from the strip"
    );

    h.reply(en, Reply::Batch(vec![file("late", 1)]));
    h.reply(en, Reply::End(Ok(())));
    h.reply(watch, Reply::Changes(vec![]));
    let fx = h.take_effects();
    assert!(fx
        .jobs()
        .iter()
        .all(|(key, _)| key.owner != Owner::Tab(tab)));
    assert!(
        h.names().is_empty(),
        "the tab left in front lists nothing of it"
    );
}

/// A reply whose tab is gone finds nothing.
#[test]
fn s03_27_a_reply_for_a_gone_tab_is_dropped() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![file("a", 1)]);
    h.take_effects();
    for slot in [Slot::Enumerate, Slot::Watch, Slot::ViewState, Slot::Compute] {
        let gone = CancelKey {
            owner: Owner::Tab(TabId(9_999)),
            slot,
            gen: 1,
        };
        h.reply(gone, Reply::End(Ok(())));
        h.reply(gone, Reply::Released);
    }
    assert!(h.take_effects().is_empty());
    assert_eq!(h.names(), ["a"]);
}
