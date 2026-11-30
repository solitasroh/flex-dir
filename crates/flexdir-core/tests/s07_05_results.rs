//! Spec 07 §2.4, §5: Enter in the search box opens a results tab, rows stream in, and a row
//! is always the item it shows — two rows with one name are two different items.
use flexdir_core::command::{Command, Mods, Vk, Zone};
use flexdir_core::effect::CancelKey;
use flexdir_core::effect::{FileOp, Job, Reply, Slot};
use flexdir_core::location::Location;
use flexdir_core::msg::{Input, Target};
use flexdir_core::search::Counts;
use flexdir_core::sort::SortKey;
use flexdir_core::state::TabId;
use flexdir_core::testing::{below, dir, file, loc, Harness};
use flexdir_core::view::CellKind;

fn shown(paths: &[Location]) -> Vec<String> {
    paths.iter().map(|p| p.display().to_display()).collect()
}

fn counts(found: u64, folders: u64, skipped: u64) -> Counts {
    Counts {
        found,
        folders,
        skipped,
    }
}

/// `C:\a` listed, then `text` searched from it: the results tab and its search request.
fn searched(text: &str) -> (Harness, TabId, CancelKey) {
    let mut h = Harness::new();
    h.open("C:\\a", vec![dir("one"), dir("two"), file("top.txt", 1)]);
    let origin = h.active_tab();
    h.input(Input::SearchEdit {
        tab: origin,
        text: text.into(),
    });
    h.input(Input::SearchSubmit { tab: origin });
    let results = h.active_tab();
    assert_ne!(results, origin, "a new tab");
    let key = h.take_effects().io(results, Slot::Search);
    (h, results, key)
}

fn same_names() -> (Harness, TabId, CancelKey) {
    let (mut h, tab, key) = searched("same");
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("one\\same.txt", 10), below("two\\same.txt", 20)],
            counts: counts(2, 3, 0),
        },
    );
    h.reply(key, Reply::End(Ok(())));
    h.take_effects();
    (h, tab, key)
}

#[test]
fn s07_2_4_enter_opens_a_results_tab_right_of_the_folder_tab() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![file("x.txt", 1)]);
    let origin = h.active_tab();
    h.input(Input::SearchEdit {
        tab: origin,
        text: "x".into(),
    });
    h.input(Input::SearchSubmit { tab: origin });
    let results = h.active_tab();
    let fx = h.take_effects();
    match fx.job(results, Slot::Search) {
        Job::Search {
            start, show_hidden, ..
        } => {
            assert_eq!(start.display().to_display(), "C:\\a");
            assert!(!show_hidden);
        }
        _ => panic!("a search"),
    }
    let view = h.view();
    let tabs = &view.panes[0].tabs;
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0].id, origin);
    assert_eq!(tabs[1].id, results);
    assert_eq!(tabs[1].title, "검색: x");
    assert_eq!(tabs[1].tooltip.as_deref(), Some("C:\\a에서 x"));
    assert_eq!(
        view.panes[0].search.text, "x",
        "the results tab keeps the text"
    );
    assert_eq!(view.panes[0].address.text, "C:\\a");
}

#[test]
fn s07_2_4_the_folder_tab_keeps_its_list_and_its_box_is_cleared() {
    let (mut h, results, _) = searched("x");
    let origin = h.view().panes[0].tabs[0].id;
    h.command(Command::NextTab, Target::Active);
    h.settle();
    assert_eq!(h.active_tab(), origin);
    assert_ne!(origin, results);
    assert_eq!(h.names(), ["one", "two", "top.txt"]);
    assert_eq!(h.view().panes[0].search.text, "");
}

#[test]
fn s07_2_3_blank_text_does_nothing() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    let tab = h.active_tab();
    h.input(Input::SearchEdit {
        tab,
        text: "  \t ".into(),
    });
    h.input(Input::SearchSubmit { tab });
    assert_eq!(h.active_tab(), tab);
    assert_eq!(h.view().panes[0].tabs.len(), 1);
    assert_eq!(h.take_effects().count(tab, Slot::Search), 0);
}

#[test]
fn s07_3_3_a_bad_regex_starts_nothing_and_says_why() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    let tab = h.active_tab();
    h.input(Input::SearchRegex { tab, on: true });
    h.input(Input::SearchEdit {
        tab,
        text: "(abc".into(),
    });
    h.input(Input::SearchSubmit { tab });
    assert_eq!(h.view().panes[0].tabs.len(), 1);
    let search = h.view().panes[0].search.clone();
    assert!(search.regex);
    assert_eq!(search.error.as_deref(), Some("정규식 오류: unclosed group"));
    h.input(Input::SearchEdit {
        tab,
        text: "(abc)".into(),
    });
    assert_eq!(
        h.view().panes[0].search.error,
        None,
        "editing clears the mark"
    );
}

#[test]
fn s07_3_2_regex_mode_is_one_for_the_window() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    let tab = h.active_tab();
    h.input(Input::SearchRegex { tab, on: true });
    h.command(Command::NewTab, Target::Active);
    h.settle();
    assert!(h.view().panes[0].search.regex);
}

#[test]
fn s07_2_2_the_box_is_off_without_a_folder_and_on_a_server() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    assert!(h.view().panes[0].search.enabled);
    h.open("\\\\server", vec![]);
    assert!(!h.view().panes[0].search.enabled);
    let tab = h.active_tab();
    h.input(Input::SearchEdit {
        tab,
        text: "x".into(),
    });
    h.input(Input::SearchSubmit { tab });
    assert_eq!(h.view().panes[0].tabs.len(), 1, "nothing starts");
}

#[test]
fn s07_5_1_one_of_two_same_names_is_one_item() {
    let (mut h, tab, _) = same_names();
    assert_eq!(h.names(), ["same.txt", "same.txt"]);
    h.click("same.txt", Mods::default());
    assert_eq!(h.selected().len(), 1, "only the row clicked");
    h.take_effects();
    h.command(Command::Delete, Target::Active);
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Recycle(items)) => {
            assert_eq!(shown(items), ["C:\\a\\one\\same.txt"])
        }
        _ => panic!("delete recycles"),
    }
    h.command(Command::Copy, Target::Active);
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::ClipboardSet { paths, .. } => assert_eq!(shown(paths), ["C:\\a\\one\\same.txt"]),
        _ => panic!("copy sets the clipboard"),
    }
}

#[test]
fn s07_5_1_rename_renames_that_row_in_its_own_folder() {
    let (mut h, tab, _) = same_names();
    let second = h.area().cells[1].rect;
    h.click_at(
        flexdir_core::viewmode::Point {
            x: second.x + 2.0,
            y: second.y + second.h / 2.0,
        },
        Mods::default(),
    );
    h.command(Command::BeginRename, Target::Active);
    let rename = h.area().rename.expect("the editor is up");
    assert_eq!(
        rename.text, "same.txt",
        "the editor holds the name, not the path"
    );
    h.take_effects();
    h.input(Input::RenameCommit {
        tab,
        text: "other.txt".into(),
    });
    match h.take_effects().job(tab, Slot::FileOp) {
        Job::FileOp(FileOp::Rename { item, new_name }) => {
            assert_eq!(item.display().to_display(), "C:\\a\\two\\same.txt");
            assert_eq!(String::from_utf16_lossy(new_name), "other.txt");
        }
        _ => panic!("a rename"),
    }
}

#[test]
fn s07_5_3_the_location_column_is_the_folder_below_the_start() {
    let (mut h, _, key) = searched("x");
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("x.txt", 1), below("src\\deep\\x.rs", 1)],
            counts: counts(2, 3, 0),
        },
    );
    let cells = h.area().cells;
    let at: Vec<(&str, &str)> = cells
        .iter()
        .map(|c| (c.name.as_str(), c.location.as_str()))
        .collect();
    assert_eq!(at, [("x.rs", "src\\deep"), ("x.txt", "")]);
}

#[test]
fn s07_4_2_every_batch_lands_in_order_among_the_rows_before_it() {
    let (mut h, _, key) = searched("x");
    let batches = [
        vec!["p\\d.x", "p\\b.x", "p\\f.x"],
        vec!["q\\g.x", "q\\a.x", "q\\e.x", "q\\b.x"],
        vec!["r\\c.x", "a\\b.x", "r\\h.x"],
    ];
    let mut sent = 0;
    for rows in batches {
        sent += rows.len() as u64;
        h.reply(
            key,
            Reply::Found {
                rows: rows.into_iter().map(|p| below(p, 1)).collect(),
                counts: counts(sent, 1, 0),
            },
        );
    }
    let cells = h.area().cells;
    let at: Vec<(&str, &str)> = cells
        .iter()
        .map(|c| (c.name.as_str(), c.location.as_str()))
        .collect();
    assert_eq!(
        at,
        [
            ("a.x", "q"),
            ("b.x", "a"),
            ("b.x", "p"),
            ("b.x", "q"),
            ("c.x", "r"),
            ("d.x", "p"),
            ("e.x", "q"),
            ("f.x", "p"),
            ("g.x", "q"),
            ("h.x", "r"),
        ]
    );
}

#[test]
fn s07_4_2_grouped_results_keep_their_headers_as_batches_land() {
    let (mut h, _, key) = searched("x");
    h.command(Command::GroupBy(Some(SortKey::Name)), Target::Active);
    let batches = [
        vec!["p\\b1.x", "p\\d1.x"],
        vec!["q\\a1.x", "q\\b2.x"],
        vec!["r\\d2.x", "r\\c1.x"],
    ];
    let mut sent = 0;
    for rows in batches {
        sent += rows.len() as u64;
        h.reply(
            key,
            Reply::Found {
                rows: rows.into_iter().map(|p| below(p, 1)).collect(),
                counts: counts(sent, 1, 0),
            },
        );
    }
    let shown: Vec<String> = h
        .area()
        .cells
        .iter()
        .map(|c| match &c.kind {
            CellKind::GroupHeader { label, count, .. } => format!("[{label} {count}]"),
            CellKind::Entry => c.name.clone(),
        })
        .collect();
    assert_eq!(
        shown,
        ["[A 1]", "a1.x", "[B 2]", "b1.x", "b2.x", "[C 1]", "c1.x", "[D 2]", "d1.x", "d2.x"]
    );
}

#[test]
fn s07_5_3_name_order_and_type_ahead_use_the_name_not_the_path() {
    let (mut h, _, key) = searched("txt");
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("a\\zeta.txt", 1), below("z\\alpha.txt", 1)],
            counts: counts(2, 3, 0),
        },
    );
    h.reply(key, Reply::End(Ok(())));
    h.settle();
    assert_eq!(h.names(), ["alpha.txt", "zeta.txt"]);
    h.type_text("z");
    assert_eq!(h.focused().as_deref(), Some("zeta.txt"));
}

#[test]
fn s07_5_4_status_while_searching_and_after() {
    let (mut h, _, key) = searched("x");
    assert_eq!(h.status(), "찾는 중… 0개 · 폴더 0개");
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("x.txt", 1)],
            counts: counts(1, 1203, 0),
        },
    );
    assert_eq!(h.status(), "찾는 중… 1개 · 폴더 1,203개");
    h.reply(
        key,
        Reply::Found {
            rows: vec![],
            counts: counts(1, 18220, 12),
        },
    );
    h.reply(key, Reply::End(Ok(())));
    h.settle();
    assert_eq!(
        h.status(),
        "1개 찾음 · 폴더 18,220개 훑음 · 열지 못한 폴더 12개"
    );
}

#[test]
fn s07_5_4_nothing_found() {
    let (mut h, _, key) = searched("x");
    h.reply(key, Reply::End(Ok(())));
    h.settle();
    assert_eq!(h.view().panes[0].empty_text, Some("찾은 항목이 없습니다."));
}

#[test]
fn s07_4_1_a_start_folder_that_cannot_be_read_fails_the_search() {
    use flexdir_core::error::ErrorKind;
    let (mut h, _, key) = searched("x");
    h.reply(
        key,
        Reply::End(Err(flexdir_core::effect::Failure::Location {
            kind: ErrorKind::AccessDenied,
            at: loc("C:\\a"),
            code: 5,
        })),
    );
    h.settle();
    assert!(h.names().is_empty());
    assert!(h.status().contains("C:\\a"), "{}", h.status());
}

#[test]
fn s07_5_6_esc_stops_and_keeps_what_was_found() {
    let (mut h, tab, key) = searched("x");
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("x.txt", 1)],
            counts: counts(1, 7, 0),
        },
    );
    h.take_effects();
    h.key(Zone::List, Mods::default(), Vk::ESCAPE, None);
    assert!(h.take_effects().cancels(tab, Slot::Search));
    assert_eq!(h.status(), "멈춤 · 1개 찾음 · 폴더 7개 훑음");
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("late.x", 1)],
            counts: counts(2, 8, 0),
        },
    );
    assert_eq!(h.names(), ["x.txt"], "a batch after the stop is dropped");
}

#[test]
fn s07_5_5_f5_searches_again_and_drops_the_old_rows() {
    let (mut h, tab, key) = same_names();
    h.command(Command::Refresh, Target::Active);
    let again = h.take_effects().io(tab, Slot::Search);
    assert_ne!(again, key);
    assert!(h.names().is_empty());
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("old.txt", 1)],
            counts: counts(1, 1, 0),
        },
    );
    assert!(h.names().is_empty(), "the old generation is stale");
    h.reply(
        again,
        Reply::Found {
            rows: vec![below("one\\same.txt", 1)],
            counts: counts(1, 1, 0),
        },
    );
    assert_eq!(h.names(), ["same.txt"]);
}

#[test]
fn s07_2_4_enter_in_a_results_tab_searches_in_that_tab() {
    let (mut h, tab, key) = same_names();
    h.input(Input::SearchEdit {
        tab,
        text: "other".into(),
    });
    h.input(Input::SearchSubmit { tab });
    assert_eq!(h.active_tab(), tab);
    assert_eq!(h.view().panes[0].tabs.len(), 2);
    let fx = h.take_effects();
    let again = fx.io(tab, Slot::Search);
    assert_ne!(again, key);
    match fx.job(tab, Slot::Search) {
        Job::Search { start, .. } => assert_eq!(start.display().to_display(), "C:\\a"),
        _ => panic!("a search"),
    }
    assert_eq!(h.view().panes[0].tabs[1].title, "검색: other");
}

/// Spec 07 §2.3: the box is a text box only while edited, as the address box is.
#[test]
fn s07_2_3_ctrl_f_edits_the_box_and_blur_or_esc_ends_it() {
    use flexdir_core::effect::UiAction;
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    let tab = h.active_tab();
    assert!(!h.view().panes[0].search.editing);
    h.take_effects();
    h.key(
        Zone::Window,
        Mods {
            ctrl: true,
            ..Mods::default()
        },
        Vk::letter(b'F'),
        None,
    );
    assert!(h.view().panes[0].search.editing);
    assert!(h
        .take_effects()
        .ui()
        .iter()
        .any(|a| matches!(a, UiAction::FocusSearch(t) if *t == tab)));
    h.input(Input::SearchEdit {
        tab,
        text: "kept".into(),
    });
    h.input(Input::SearchBlur { tab });
    assert!(!h.view().panes[0].search.editing);
    assert_eq!(h.view().panes[0].search.text, "kept", "the text stays");

    h.command(Command::FocusSearch, Target::Active);
    h.key(Zone::Search, Mods::default(), Vk::ESCAPE, None);
    assert!(!h.view().panes[0].search.editing);
    assert!(h
        .take_effects()
        .ui()
        .iter()
        .any(|a| matches!(a, UiAction::FocusList(t) if *t == tab)));
}

/// Spec 07 §5.3: results sort by location, then by name in a location; again reverses.
#[test]
fn s07_5_3_location_sorts_by_folder_then_name() {
    let (mut h, _, key) = searched("x");
    h.reply(
        key,
        Reply::Found {
            rows: vec![
                below("b\\x1.txt", 1),
                below("a\\x2.txt", 1),
                below("x3.txt", 1),
                below("a\\x0.txt", 1),
            ],
            counts: counts(4, 3, 0),
        },
    );
    h.reply(key, Reply::End(Ok(())));
    h.settle();
    assert!(h.enabled(Command::SortByLocation, Target::Active));
    h.command(Command::SortByLocation, Target::Active);
    h.settle();
    let at = |h: &Harness| -> Vec<String> {
        h.area()
            .cells
            .iter()
            .map(|c| format!("{}|{}", c.location, c.name))
            .collect()
    };
    assert_eq!(at(&h), ["|x3.txt", "a|x0.txt", "a|x2.txt", "b|x1.txt"]);
    assert_eq!(h.view().panes[0].sort_indicator, Some((4, false)));
    h.command(Command::SortByLocation, Target::Active);
    h.settle();
    assert_eq!(at(&h), ["b|x1.txt", "a|x0.txt", "a|x2.txt", "|x3.txt"]);
    h.command(
        Command::SortBy(flexdir_core::sort::SortKey::Name),
        Target::Active,
    );
    h.settle();
    assert_eq!(h.view().panes[0].sort_indicator, Some((0, false)));
    assert_eq!(at(&h), ["a|x0.txt", "b|x1.txt", "a|x2.txt", "|x3.txt"]);
}

#[test]
fn s07_5_3_a_folder_tab_has_no_location_sort() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![file("x", 1)]);
    assert!(!h.enabled(Command::SortByLocation, Target::Active));
}

/// Spec 07 §5.3: the full folder over Details' location column, the full item elsewhere.
#[test]
fn s07_5_3_results_tell_their_full_path() {
    let (mut h, _, key) = searched("x");
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("src\\x.rs", 1)],
            counts: counts(1, 2, 0),
        },
    );
    assert_eq!(h.area().cells[0].tip, "C:\\a\\src");
    h.command(
        Command::ViewAs(flexdir_core::viewmode::ViewMode::List),
        Target::Active,
    );
    assert_eq!(h.area().cells[0].tip, "C:\\a\\src\\x.rs");
}

/// `rep` searched to the end over three rows.
fn finished_rep() -> (Harness, TabId) {
    let (mut h, tab, key) = searched("rep");
    h.reply(
        key,
        Reply::Found {
            rows: vec![
                below("a\\report.txt", 1),
                below("b\\rep.doc", 1),
                below("c\\Report2025.txt", 1),
            ],
            counts: counts(3, 4, 0),
        },
    );
    h.reply(key, Reply::End(Ok(())));
    h.take_effects();
    (h, tab)
}

fn submit(h: &mut Harness, tab: TabId, text: &str) -> usize {
    h.input(Input::SearchEdit {
        tab,
        text: text.into(),
    });
    h.input(Input::SearchSubmit { tab });
    h.take_effects().count(tab, Slot::Search)
}

#[test]
fn s07_5_5_a_narrower_text_filters_the_rows_without_reading() {
    let (mut h, tab) = finished_rep();
    assert_eq!(submit(&mut h, tab, "REPORT"), 0, "no search is asked");
    assert_eq!(h.names(), ["Report2025.txt", "report.txt"]);
    assert_eq!(
        h.status(),
        "2개 찾음 · 이전 결과에서 걸러냄 · F5로 다시 검색"
    );
    assert_eq!(h.view().panes[0].tabs[1].title, "검색: REPORT");
    assert_eq!(submit(&mut h, tab, "report 2025"), 0, "narrowed again");
    assert_eq!(h.names(), ["Report2025.txt"]);
}

#[test]
fn s07_5_5_f5_after_a_filter_reads_again_with_the_new_text() {
    let (mut h, tab) = finished_rep();
    submit(&mut h, tab, "report");
    h.command(Command::Refresh, Target::Active);
    match h.take_effects().job(tab, Slot::Search) {
        Job::Search { query, .. } => {
            assert!(query.matches(&"report.txt".encode_utf16().collect::<Vec<_>>()));
            assert!(!query.matches(&"rep.doc".encode_utf16().collect::<Vec<_>>()));
        }
        _ => panic!("a search"),
    }
}

#[test]
fn s07_5_5_a_wider_or_other_text_reads_again() {
    for text in ["re", "doc", "rep*"] {
        let (mut h, tab) = finished_rep();
        assert_eq!(submit(&mut h, tab, text), 1, "{text}");
    }
}

#[test]
fn s07_5_5_a_stopped_search_is_not_filtered() {
    let (mut h, tab, key) = searched("rep");
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("a\\report.txt", 1)],
            counts: counts(1, 2, 0),
        },
    );
    h.key(Zone::List, Mods::default(), Vk::ESCAPE, None);
    h.take_effects();
    assert_eq!(submit(&mut h, tab, "report"), 1);
}

#[test]
fn s07_5_5_regex_mode_or_a_new_hidden_policy_reads_again() {
    let (mut h, tab) = finished_rep();
    h.input(Input::SearchRegex { tab, on: true });
    assert_eq!(submit(&mut h, tab, "report"), 1, "regex");

    let (mut h, tab) = finished_rep();
    h.set_show_hidden(true);
    h.take_effects();
    assert_eq!(submit(&mut h, tab, "report"), 1, "hidden policy");
}

#[test]
fn s07_5_5_a_filter_clears_the_selection_and_adds_no_history() {
    let (mut h, tab) = finished_rep();
    h.select(&["report.txt"]);
    assert!(!h.enabled(Command::GoBack, Target::Active));
    submit(&mut h, tab, "report");
    assert!(h.selected().is_empty());
    assert_eq!(h.focused(), None);
    assert!(
        !h.enabled(Command::GoBack, Target::Active),
        "the filter is not a step back"
    );
}
