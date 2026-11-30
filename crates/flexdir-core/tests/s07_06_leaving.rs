//! Spec 07 §5.7-§7: what a results tab does when it leaves for a folder and comes back, what
//! its own file operations change, what it draws, and what is saved of it.
use std::sync::Arc;

use flexdir_core::command::{Command, Mods};
use flexdir_core::effect::{CancelKey, FileOp, Job, Reply, Slot};
use flexdir_core::item::{Entry, Flags};
use flexdir_core::msg::{Input, Target};
use flexdir_core::search::Counts;
use flexdir_core::state::TabId;
use flexdir_core::testing::{below, dir, file, Harness};
use flexdir_core::text::WStr;

fn counts(found: u64, folders: u64) -> Counts {
    Counts {
        found,
        folders,
        skipped: 0,
    }
}

fn below_dir(path: &str) -> Arc<Entry> {
    let e = dir("x");
    Arc::new(Entry::below(
        WStr::from(path),
        0,
        None,
        Flags::DIRECTORY,
        e.texts.clone(),
    ))
}

fn search(h: &mut Harness, text: &str) -> (TabId, CancelKey) {
    let origin = h.active_tab();
    h.take_effects();
    h.input(Input::SearchEdit {
        tab: origin,
        text: text.into(),
    });
    h.input(Input::SearchSubmit { tab: origin });
    let tab = h.active_tab();
    let fx = h.take_effects();
    // The folder tab let its watch go; the executor says when it has ended.
    if let Some(watch) = fx.released(origin) {
        h.reply(watch, Reply::Released);
    }
    (tab, fx.io(tab, Slot::Search))
}

/// `C:\a` searched for `s`: a folder `one\src` and two `same.txt`, the search over.
fn results() -> (Harness, TabId) {
    let mut h = Harness::new();
    h.open("C:\\a", vec![dir("one"), dir("two")]);
    let (tab, key) = search(&mut h, "s");
    h.reply(
        key,
        Reply::Found {
            rows: vec![
                below_dir("one\\src"),
                below("one\\same.txt", 1),
                below("two\\same.txt", 2),
            ],
            counts: counts(3, 4),
        },
    );
    h.reply(key, Reply::End(Ok(())));
    h.settle();
    h.take_effects();
    (h, tab)
}

fn opened(h: &mut Harness) -> Vec<String> {
    h.take_effects()
        .jobs()
        .into_iter()
        .filter_map(|(_, job)| match job {
            Job::LoadFolderView(at) => Some(at.display().to_display()),
            _ => None,
        })
        .collect()
}

#[test]
fn s07_6_1_a_folder_row_opens_in_the_results_tab_from_its_own_folder() {
    let (mut h, tab) = results();
    h.focus("src");
    h.command(Command::OpenFocused, Target::Active);
    assert_eq!(h.active_tab(), tab);
    assert_eq!(opened(&mut h), ["C:\\a\\one\\src"]);
}

#[test]
fn s07_6_2_back_shows_the_kept_results_without_searching_again() {
    let (mut h, tab) = results();
    h.focus("src");
    h.command(Command::OpenFocused, Target::Active);
    h.finish_switch(vec![file("inside.txt", 1)]);
    assert_eq!(h.names(), ["inside.txt"]);
    assert_eq!(h.view().panes[0].tabs[1].title, "src");
    h.take_effects();

    h.command(Command::GoBack, Target::Active);
    assert_eq!(
        h.take_effects().count(tab, Slot::Search),
        0,
        "not searched again"
    );
    assert_eq!(h.names(), ["src", "same.txt", "same.txt"]);
    assert_eq!(h.status(), "3개 찾음 · 폴더 4개 훑음");
    assert_eq!(h.view().panes[0].tabs[1].title, "검색: s");
    assert!(h.enabled(Command::GoForward, Target::Active));

    h.command(Command::GoForward, Target::Active);
    assert_eq!(opened(&mut h), ["C:\\a\\one\\src"]);
}

#[test]
fn s07_6_1_leaving_while_searching_stops_and_back_shows_it_stopped() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    let (tab, key) = search(&mut h, "s");
    h.reply(
        key,
        Reply::Found {
            rows: vec![below_dir("src")],
            counts: counts(1, 1),
        },
    );
    h.focus("src");
    h.command(Command::OpenFocused, Target::Active);
    assert!(h.take_effects().cancels(tab, Slot::Search));
    h.finish_switch(vec![]);
    h.command(Command::GoBack, Target::Active);
    assert_eq!(h.status(), "멈춤 · 1개 찾음 · 폴더 1개 훑음");
}

#[test]
fn s07_5_7_up_opens_the_start_folder() {
    let (mut h, _) = results();
    assert!(h.enabled(Command::GoUp, Target::Active));
    h.command(Command::GoUp, Target::Active);
    assert_eq!(opened(&mut h), ["C:\\a"]);
}

#[test]
fn s07_5_7_new_folder_has_no_folder_to_go_in() {
    let (mut h, _) = results();
    h.command(Command::NewFolder, Target::Active);
    let made = h
        .take_effects()
        .jobs()
        .into_iter()
        .any(|(_, job)| matches!(job, Job::FileOp(FileOp::NewFolder { .. })));
    assert!(!made, "no folder to make it in");
}

#[test]
fn s07_5_8_a_deleted_row_goes_once_the_shell_is_done() {
    let (mut h, tab) = results();
    h.click("same.txt", Mods::default());
    h.take_effects();
    h.command(Command::Delete, Target::Active);
    let op = h.take_effects().io(tab, Slot::FileOp);
    h.reply(op, Reply::End(Ok(())));
    let fx = h.take_effects();
    let (check, paths) = fx
        .jobs()
        .into_iter()
        .find_map(|(key, job)| match job {
            Job::Exist(paths) => Some((key, paths.clone())),
            _ => None,
        })
        .expect("asks what is still there");
    let shown: Vec<String> = paths.iter().map(|p| p.display().to_display()).collect();
    assert_eq!(shown, ["C:\\a\\one\\same.txt"]);
    h.reply(check, Reply::Bools(vec![false]));
    assert_eq!(h.names(), ["src", "same.txt"]);
    assert_eq!(h.status(), "2개 찾음 · 폴더 4개 훑음");
}

#[test]
fn s07_5_8_a_row_still_there_after_a_cancelled_delete_stays() {
    let (mut h, tab) = results();
    h.click("same.txt", Mods::default());
    h.command(Command::Delete, Target::Active);
    let op = h.take_effects().io(tab, Slot::FileOp);
    h.reply(op, Reply::End(Ok(())));
    let check = h
        .take_effects()
        .key_of(|j| matches!(j, Job::Exist(_)))
        .expect("asks");
    h.reply(check, Reply::Bools(vec![true]));
    assert_eq!(h.names(), ["src", "same.txt", "same.txt"]);
}

#[test]
fn s07_5_8_a_renamed_row_takes_its_new_name_in_its_folder() {
    let (mut h, tab) = results();
    h.click("same.txt", Mods::default());
    h.command(Command::BeginRename, Target::Active);
    h.input(Input::RenameCommit {
        tab,
        text: "new.txt".into(),
    });
    let op = h.take_effects().io(tab, Slot::FileOp);
    h.reply(op, Reply::End(Ok(())));
    let fx = h.take_effects();
    let (check, paths) = fx
        .jobs()
        .into_iter()
        .find_map(|(key, job)| match job {
            Job::Exist(paths) => Some((key, paths.clone())),
            _ => None,
        })
        .expect("asks");
    let shown: Vec<String> = paths.iter().map(|p| p.display().to_display()).collect();
    assert_eq!(shown, ["C:\\a\\one\\same.txt", "C:\\a\\one\\new.txt"]);
    h.reply(check, Reply::Bools(vec![false, true]));
    let rows: Vec<(String, String)> = h
        .area()
        .cells
        .into_iter()
        .map(|c| (c.name, c.location))
        .collect();
    assert!(rows.contains(&("new.txt".into(), "one".into())), "{rows:?}");
    assert!(
        rows.contains(&("same.txt".into(), "two".into())),
        "{rows:?}"
    );
}

#[test]
fn s07_5_3_rows_get_pictures() {
    let mut h = Harness::new();
    h.open("C:\\a", vec![]);
    h.size_area();
    let (_, key) = search(&mut h, "pic");
    h.take_pictures();
    h.reply(
        key,
        Reply::Found {
            rows: vec![below("one\\pic.png", 1)],
            counts: counts(1, 1),
        },
    );
    assert!(
        !h.take_pictures().is_empty(),
        "a results row asks for its icon like any other row"
    );
}

#[test]
fn s07_7_a_results_tab_is_not_saved_and_the_folder_tab_is_active_instead() {
    let (mut h, _) = results();
    let saved = h.saved();
    let pane = &saved.panes.as_ref().expect("panes")[0];
    let tabs: Vec<String> = pane
        .tabs
        .iter()
        .map(|t| t.folder.display().to_display())
        .collect();
    assert_eq!(tabs, ["C:\\a"]);
    assert_eq!(pane.active, 0);
}

#[test]
fn s07_7_a_pane_of_results_only_saves_their_start_folders() {
    let (mut h, results) = results();
    let origin = h.view().panes[0].tabs[0].id;
    h.command(Command::CloseTab, Target::Tab(origin));
    h.settle();
    assert_eq!(h.view().panes[0].tabs.len(), 1);
    assert_eq!(h.active_tab(), results);
    let saved = h.saved();
    let tabs: Vec<String> = saved.panes.as_ref().expect("panes")[0]
        .tabs
        .iter()
        .map(|t| t.folder.display().to_display())
        .collect();
    assert_eq!(tabs, ["C:\\a"]);
}

#[test]
fn s07_5_7_a_new_tab_starts_at_the_start_folder() {
    let (mut h, _) = results();
    h.command(Command::NewTab, Target::Active);
    let fx = h.take_effects();
    let opened: Vec<String> = fx
        .jobs()
        .into_iter()
        .filter_map(|(_, job)| match job {
            Job::LoadFolderView(at) => Some(at.display().to_display()),
            _ => None,
        })
        .collect();
    assert_eq!(opened, ["C:\\a"]);
}

fn right_click(h: &mut Harness, cell: usize) {
    let rect = h.area().cells[cell].rect;
    let at = flexdir_core::viewmode::Point {
        x: rect.x + 2.0,
        y: rect.y + rect.h / 2.0,
    };
    h.click_at(at, Mods::default());
    h.pointer(flexdir_core::msg::PointerEv::Up {
        at,
        button: flexdir_core::msg::Button::Right,
        mods: Mods::default(),
        screen: (10, 10),
    });
}

#[test]
fn s07_5_7_the_shell_menu_names_rows_by_their_path_below_the_start() {
    let (mut h, tab) = results();
    h.take_effects();
    right_click(&mut h, 2);
    match h.take_effects().job(tab, Slot::ShellMenu) {
        Job::ShellMenu {
            folder,
            names,
            app_items,
            ..
        } => {
            assert_eq!(folder.display().to_display(), "C:\\a");
            let names: Vec<String> = names.iter().map(|n| n.to_display()).collect();
            assert_eq!(names, ["two\\same.txt"]);
            assert_eq!(app_items, &["들어 있는 폴더 열기", "즐겨찾기에 추가"]);
        }
        _ => panic!("a right click asks for the shell menu"),
    }
}

#[test]
fn s07_6_3_open_the_containing_folder_selects_the_item_there() {
    let (mut h, results) = results();
    h.take_effects();
    right_click(&mut h, 2);
    let menu = h.take_effects().io(results, Slot::ShellMenu);
    h.reply(menu, Reply::MenuChoice(Some(0)));
    let opened = h.active_tab();
    assert_ne!(opened, results, "a new tab");
    let tabs: Vec<_> = h.view().panes[0].tabs.iter().map(|t| t.id).collect();
    assert_eq!(
        tabs.iter().position(|&t| t == opened),
        Some(2),
        "right of the results"
    );
    h.finish_switch(vec![
        file("a.txt", 1),
        file("same.txt", 2),
        file("z.txt", 3),
    ]);
    assert_eq!(h.view().panes[0].address.text, "C:\\a\\two");
    assert_eq!(h.selected(), ["same.txt"]);
    assert_eq!(h.focused().as_deref(), Some("same.txt"));
}
