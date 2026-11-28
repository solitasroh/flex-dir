//! Spec 03 §6 and §2.9: sort, grouping and view mode commands, and the per-folder view state
//! they save and an open restores.
use flexdir_core::command::Command;
use flexdir_core::effect::{Job, Reply, Slot};
use flexdir_core::msg::{Input, Target};
use flexdir_core::persist::FolderView;
use flexdir_core::sort::{Criterion, SortKey, SortSpec};
use flexdir_core::testing::{dir, file, loc, Harness};
use flexdir_core::text::WStr;
use flexdir_core::viewmode::ViewMode;

fn sort_by(h: &mut Harness, key: SortKey) {
    h.command(Command::SortBy(key), Target::Active);
    h.settle();
}

fn spec(key: SortKey, descending: bool) -> SortSpec {
    SortSpec::new(vec![Criterion { key, descending }]).expect("one criterion")
}

/// The view the latest save carried, and the folder it was saved for.
fn saved(h: &mut Harness) -> Option<(FolderView, String)> {
    let tab = h.active_tab();
    let fx = h.take_effects();
    (fx.count(tab, Slot::Store) > 0).then(|| match fx.job(tab, Slot::Store) {
        Job::SaveFolderView(folder, view) => (view.clone(), folder.display().to_display()),
        _ => panic!("a tab's store request is a view-state save"),
    })
}

/// §6.1 example: folders first whatever the direction, names in natural order.
#[test]
fn s03_6_1_folders_first_and_natural_names() {
    let mut h = Harness::new();
    h.open(
        "C:\\a",
        vec![
            file("b.txt", 1),
            file("a10.txt", 1),
            file("a2.txt", 1),
            dir("Zip"),
            dir("Alpha"),
        ],
    );
    assert_eq!(h.names(), ["Alpha", "Zip", "a2.txt", "a10.txt", "b.txt"]);
}

/// §6.1 table: the same key flips the direction, another key starts ascending.
#[test]
fn s03_6_1_sort_command() {
    use SortKey::{Name, Size};
    #[rustfmt::skip]
    const CASES: &[(&[SortKey], SortKey, bool, [&str; 3])] = &[
        (&[Size],             Size, false, ["b", "c", "a"]),
        (&[Size, Size],       Size, true,  ["a", "c", "b"]),
        (&[Size, Size, Size], Size, false, ["b", "c", "a"]),
        (&[Size, Size, Name], Name, false, ["a", "b", "c"]),
    ];
    for &(keys, key, descending, list) in CASES {
        let mut h = Harness::new();
        h.open(
            "C:\\a",
            vec![file("a", 300), file("b", 100), file("c", 200)],
        );
        h.select(&["c"]);
        h.take_effects();
        for &k in keys {
            sort_by(&mut h, k);
        }
        assert_eq!(h.names(), list, "{keys:?}");
        assert_eq!(h.selected(), ["c"], "{keys:?}: sorting keeps the selection");
        let column = [
            SortKey::Name,
            SortKey::Size,
            SortKey::Type,
            SortKey::Modified,
        ]
        .iter()
        .position(|&k| k == key)
        .expect("a column per key") as u8;
        assert_eq!(
            h.view().panes[0].sort_indicator,
            Some((column, descending)),
            "{keys:?}"
        );
        let (view, folder) = saved(&mut h).expect("a sort change is saved");
        assert_eq!(
            (view.sort, folder.as_str()),
            (spec(key, descending), "C:\\a"),
            "{keys:?}"
        );
    }
}

/// §6.1: a sort change never rereads; changed while reading, the list ends fully sorted in
/// the new order.
#[test]
fn s03_6_1_sorting_while_reading_ends_in_the_new_order() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\a".into(),
    });
    let en = h.answer_view(None);
    h.reply(en, Reply::Batch(vec![file("a", 300)]));
    h.take_effects();
    h.command(Command::SortBy(SortKey::Size), Target::Active);
    let fx = h.take_effects();
    assert_eq!(
        fx.count(tab, Slot::Enumerate) + fx.count(tab, Slot::ViewState),
        0
    );
    h.reply(en, Reply::Batch(vec![file("b", 100), file("c", 200)]));
    h.reply(en, Reply::End(Ok(())));
    h.settle();
    assert_eq!(h.names(), ["b", "c", "a"]);
    assert_eq!(h.status(), "항목 3개");
}

/// §2.9: with no folder there is nothing to save, but the value still changes.
#[test]
fn s03_2_9_no_folder_no_save() {
    let mut h = Harness::new();
    h.take_effects();
    h.command(Command::SortBy(SortKey::Size), Target::Active);
    h.command(Command::ViewAs(ViewMode::Tiles), Target::Active);
    h.command(Command::GroupBy(Some(SortKey::Type)), Target::Active);
    assert_eq!(saved(&mut h), None);
    assert_eq!(h.view().panes[0].area.mode, ViewMode::Tiles);
}

fn typed() -> Vec<std::sync::Arc<flexdir_core::item::Entry>> {
    vec![
        dir("sub"),
        file("a.md", 1),
        file("b.png", 1),
        file("c.png", 1),
        file("d.txt", 1),
        file("e.txt", 1),
        file("f.txt", 1),
    ]
}

/// §6.2 example: one folder, one md, two png, three txt grouped by type.
#[test]
fn s03_6_2_grouping_by_type_draws_one_header_per_label() {
    let mut h = Harness::new();
    h.open("C:\\a", typed());
    h.select(&["c.png"]);
    assert!(h.headers().is_empty());
    h.take_effects();

    h.command(Command::GroupBy(Some(SortKey::Type)), Target::Active);
    h.settle();
    let headers = h.headers();
    let shown: Vec<(&str, usize, bool)> = headers
        .iter()
        .map(|(l, n, c)| (l.as_str(), *n, *c))
        .collect();
    assert_eq!(
        shown,
        [
            ("폴더", 1, false),
            ("MD", 1, false),
            ("PNG", 2, false),
            ("TXT", 3, false)
        ]
    );
    assert_eq!(h.names().len(), 7);
    assert_eq!(h.selected(), ["c.png"]);
    assert_eq!(h.status(), "7개 중 1개 선택 · 1 KB");
    let (view, _) = saved(&mut h).expect("a group change is saved");
    assert_eq!(view.group, Some(SortKey::Type));

    // Headers are a Details thing; the group order stays in the other modes.
    h.command(Command::ViewAs(ViewMode::List), Target::Active);
    assert!(h.headers().is_empty());
    assert_eq!(h.names()[..3], ["sub", "a.md", "b.png"]);
    assert_eq!(
        saved(&mut h).expect("a view change is saved").0.mode,
        ViewMode::List
    );
    h.command(Command::ViewAs(ViewMode::Details), Target::Active);
    assert_eq!(h.headers().len(), 4);

    h.command(Command::GroupBy(None), Target::Active);
    h.settle();
    assert!(h.headers().is_empty());
    assert_eq!(h.names().len(), 7);
}

/// §6.2: the group key leads the sort in the direction the sort already has for that key.
#[test]
fn s03_6_2_the_group_key_leads_the_sort() {
    let mut h = Harness::new();
    h.open(
        "C:\\a",
        vec![file("a.txt", 1), file("b.md", 1), file("c.txt", 1)],
    );
    h.command(Command::GroupBy(Some(SortKey::Type)), Target::Active);
    h.settle();
    assert_eq!(h.names(), ["b.md", "a.txt", "c.txt"]);
    sort_by(&mut h, SortKey::Type);
    sort_by(&mut h, SortKey::Type);
    assert_eq!(h.names(), ["a.txt", "c.txt", "b.md"]);
}

/// §6.2: collapsing is by label, hides the group's rows, keeps its count, and is saved.
#[test]
fn s03_6_2_collapsing_a_group_hides_its_rows() {
    let mut h = Harness::new();
    h.open("C:\\a", typed());
    h.take_effects();
    h.toggle_group("PNG");
    assert!(
        saved(&mut h).is_none(),
        "without a group key a header click does nothing"
    );

    h.command(Command::GroupBy(Some(SortKey::Type)), Target::Active);
    h.settle();
    h.take_effects();
    h.toggle_group("PNG");
    assert_eq!(h.headers()[2], ("PNG".to_string(), 2, true));
    assert_eq!(h.names(), ["sub", "a.md", "d.txt", "e.txt", "f.txt"]);
    assert_eq!(h.status(), "항목 7개", "collapsed rows still count");
    let (view, _) = saved(&mut h).expect("a collapse is saved");
    assert_eq!(view.collapsed(), [WStr::from("PNG")]);

    // A refresh that adds a group does not move the collapse to another group.
    h.command(Command::Refresh, Target::Active);
    let en = h.answer_view(Some(view));
    let mut reread = typed();
    reread.push(file("0.gif", 1));
    h.list(en, reread);
    h.settle();
    let labels: Vec<String> = h.headers().into_iter().map(|(l, _, _)| l).collect();
    assert_eq!(labels, ["폴더", "GIF", "MD", "PNG", "TXT"]);
    assert_eq!(h.headers()[3], ("PNG".to_string(), 2, true));

    h.toggle_group("PNG");
    assert!(!h.headers()[3].2);
    assert_eq!(h.names().len(), 8);
    assert!(saved(&mut h)
        .expect("an expand is saved")
        .0
        .collapsed()
        .is_empty());

    // Changing the key expands everything, even a label both keys have.
    h.toggle_group("폴더");
    assert!(h.headers()[0].2);
    h.command(Command::GroupBy(Some(SortKey::Name)), Target::Active);
    h.settle();
    assert_eq!(h.headers()[0], ("폴더".to_string(), 1, false));
    assert!(h.headers().iter().all(|(_, _, collapsed)| !collapsed));
}

/// Uncertain 14: a remembered view with another group key re-sorts the previous folder's
/// rows, still on screen, before the first batch replaces them.
#[test]
fn s03_2_3_a_restored_group_key_resorts_the_rows_still_shown() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![file("a.txt", 1), file("b.md", 1)]);
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\b".into(),
    });
    let by_type = FolderView::new(
        ViewMode::List,
        SortSpec::name_ascending(),
        Some(SortKey::Type),
        Vec::new(),
    );
    let en = h.answer_view(Some(by_type));
    h.settle();
    assert_eq!(h.names(), ["b.md", "a.txt"]);
    h.list(en, vec![file("x", 1)]);
    assert_eq!(h.names(), ["x"]);
}

/// §2.9, §2.3-3: an open restores the folder's remembered view before listing, so the first
/// batch is already asked for in that order; a folder with no memory gets the defaults, not
/// the previous folder's view.
#[test]
fn s03_2_9_an_open_restores_the_folders_view() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    let remembered = FolderView::new(
        ViewMode::Details,
        spec(SortKey::Size, true),
        Some(SortKey::Type),
        vec![WStr::from("TXT")],
    );
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\photos".into(),
    });
    h.take_effects();
    let en = h.answer_view(Some(remembered));
    let fx = h.take_effects();
    let Job::Enumerate { folder, prep } = fx.job(tab, Slot::Enumerate) else {
        panic!("the enumerate slot carries an enumeration")
    };
    assert_eq!(*folder, loc("C:\\photos"));
    let asked: Vec<(SortKey, bool)> = prep
        .order
        .sort
        .criteria()
        .iter()
        .map(|c| (c.key, c.descending))
        .collect();
    assert_eq!(asked, [(SortKey::Type, false), (SortKey::Size, true)]);
    assert!(prep.order.folders_first);

    h.list(en, typed());
    h.settle();
    assert_eq!(h.view().panes[0].sort_indicator, Some((1, true)));
    assert_eq!(h.headers()[3], ("TXT".to_string(), 3, true));

    h.open("C:\\plain", typed());
    assert!(h.headers().is_empty());
    assert_eq!(h.view().panes[0].sort_indicator, Some((0, false)));
    assert_eq!(h.view().panes[0].area.mode, ViewMode::Details);

    // A failed read of the view state is the default view, not an error.
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\photos".into(),
    });
    let view = h.take_effects().io(tab, Slot::ViewState);
    h.reply(
        view,
        Reply::End(Err(flexdir_core::effect::Failure::Other("locked".into()))),
    );
    assert_eq!(h.take_effects().count(tab, Slot::Enumerate), 1);
    assert_eq!(h.status(), "항목 0개 읽는 중…");
}

/// §6.3: a view mode change rereads nothing and keeps selection and status.
#[test]
fn s03_6_3_view_mode_change_keeps_selection_and_status() {
    for mode in [
        ViewMode::List,
        ViewMode::Tiles,
        ViewMode::LargeIcons,
        ViewMode::Details,
    ] {
        let mut h = Harness::new();
        let tab = h.active_tab();
        h.open("C:\\a", vec![file("a", 1024), file("b", 1024)]);
        h.select(&["b"]);
        h.focus("b");
        h.take_effects();
        h.command(Command::ViewAs(mode), Target::Active);
        let view = h.view();
        assert_eq!(view.panes[0].area.mode, mode);
        assert_eq!(
            view.panes[0].columns.is_some(),
            mode == ViewMode::Details,
            "{mode:?}"
        );
        assert_eq!(h.names(), ["a", "b"], "{mode:?}");
        assert_eq!(h.selected(), ["b"], "{mode:?}");
        assert_eq!(h.focused().as_deref(), Some("b"), "{mode:?}");
        assert_eq!(h.status(), "2개 중 1개 선택 · 1 KB", "{mode:?}");
        let fx = h.take_effects();
        assert_eq!(
            fx.count(tab, Slot::Enumerate) + fx.count(tab, Slot::ViewState),
            0
        );
        assert_eq!(fx.count(tab, Slot::Store), 1, "{mode:?}");
    }
}
