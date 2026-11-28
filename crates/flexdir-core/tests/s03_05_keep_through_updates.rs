//! Spec 03 §5 table, through the reducer: what each kind of update does to the selection and
//! the focus name the user sees. The selection-level rules are in `s03_05_keep.rs`.
use flexdir_core::command::Command;
use flexdir_core::item::FolderChange;
use std::sync::Arc;

use flexdir_core::effect::Reply;
use flexdir_core::item::Entry;
use flexdir_core::msg::{Input, Target};
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{file, Harness};
use flexdir_core::text::WStr;
use flexdir_core::viewmode::{ViewMode, Viewport};

fn list() -> Vec<Arc<Entry>> {
    vec![file("a", 300), file("b", 100), file("c", 200)]
}

type Event = fn(&mut Harness);

/// (event, selected names in screen order after it, focused name after it), starting from
/// a, b, c with b and c selected and the focus on b.
#[test]
fn s03_5_what_an_update_keeps() {
    #[rustfmt::skip]
    let cases: [(&str, Event, &[&str], Option<&str>); 9] = [
        ("move",        |h| h.open("C:\\other", list()),                                &[],         None),
        ("back",        |h| { h.command(Command::GoBack, Target::Active); h.serve(list()) }, &[],    None),
        ("up",          |h| { h.command(Command::GoUp, Target::Active); h.serve(list()) }, &[],      None),
        ("refresh",     |h| { h.command(Command::Refresh, Target::Active); h.serve(vec![file("a", 1), file("c", 1)]) },
                                                                                        &["c"],      None),
        ("watch",       |h| h.change(vec![FolderChange::Renamed { old: WStr::from("b"), new: WStr::from("b2") }], vec![file("b2", 100)]),
                                                                                        &["b2", "c"], None),
        ("sort",        |h| { h.command(Command::SortBy(SortKey::Size), Target::Active); h.settle() },
                                                                                        &["b", "c"], Some("b")),
        ("group",       |h| { h.command(Command::GroupBy(Some(SortKey::Size)), Target::Active); h.settle() },
                                                                                        &["b", "c"], Some("b")),
        ("view mode",   |h| h.command(Command::ViewAs(ViewMode::Tiles), Target::Active), &["b", "c"], Some("b")),
        ("pause",       |h| { h.pause(); },                                            &["b", "c"], Some("b")),
    ];
    for (what, event, selected, focused) in cases {
        let mut h = Harness::new();
        h.open("C:\\start", vec![]);
        h.open("C:\\start\\here", list());
        h.select(&["b", "c"]);
        h.focus("b");
        event(&mut h);
        assert_eq!(h.selected(), selected, "{what}");
        assert_eq!(h.focused().as_deref(), focused, "{what}");
    }
}

/// The focus name survives a refresh in which its row vanished and reappears with the row;
/// a move forgets it for good.
#[test]
fn s03_5_the_focus_name_outlives_a_vanished_row() {
    let mut h = Harness::new();
    h.open("C:\\a", list());
    h.focus("b");
    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("a", 1)]);
    assert_eq!(h.focused(), None);
    h.command(Command::Refresh, Target::Active);
    h.serve(list());
    assert_eq!(h.focused().as_deref(), Some("b"));

    h.open("C:\\b", vec![]);
    h.command(Command::GoBack, Target::Active);
    h.serve(list());
    assert_eq!(h.focused(), None);
}

/// A same-folder update leaves the scrolled-to rows where they are; a move starts at the top.
#[test]
fn s03_5_scroll_stays_through_a_reread_and_resets_on_a_move() {
    let rows = |prefix: &str| -> Vec<_> {
        (0..300)
            .map(|i| file(&format!("{prefix}{i:03}"), 1))
            .collect()
    };
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", rows("f"));
    // Ten Details rows tall, scrolled to row 100; one row of overscan is drawn above.
    h.input(Input::Viewport {
        tab,
        viewport: Viewport {
            size: (800.0, 240.0),
            offset: (0.0, 2_400.0),
        },
    });
    assert_eq!(h.names()[0], "f099");

    h.command(Command::Refresh, Target::Active);
    let mut reread = rows("f");
    reread.push(file("z", 1));
    h.serve(reread);
    assert_eq!(h.names()[0], "f099");
    h.change(vec![FolderChange::Removed(WStr::from("f299"))], vec![]);
    assert_eq!(h.names()[0], "f099");

    // The first batch alone is long enough to keep the old offset valid.
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\b".into(),
    });
    let en = h.answer_view(None);
    h.reply(en, Reply::Batch(rows("g")));
    assert_eq!(h.names()[0], "g000");
}
