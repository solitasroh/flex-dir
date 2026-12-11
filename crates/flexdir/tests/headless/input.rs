//! Keys, the mouse, the toolbar and the two text boxes, from the window to the core and back.
use std::cell::RefCell;
use std::rc::Rc;

use flexdir::ui::FocusZone;
use flexdir_core::command::{Command, MenuId, Vk};
use flexdir_core::effect::{FileOp, Job, Reply, Slot};
use flexdir_core::item::FolderChange;
use flexdir_core::msg::{Input, Msg};
use flexdir_core::search::Counts;
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{below, dir, file};
use flexdir_core::text::WStr;
use flexdir_core::view::MenuRowView;
use slint::platform::{Key, PointerEventButton};
use slint::{ComponentHandle, LogicalSize, Model};

use crate::screen::{files, screen, tick, Held, Opened, Screen};

const LEFT: PointerEventButton = PointerEventButton::Left;

fn names(of: &[&str]) -> Vec<String> {
    of.iter().map(|n| n.to_string()).collect()
}

fn letters_watched() -> (Screen, Opened) {
    let s = screen();
    let opened = s.open(
        "C:\\work",
        vec![
            file("alpha.txt", 1),
            file("beta.txt", 1),
            file("gamma.txt", 1),
            file("delta.txt", 1),
        ],
    );
    (s, opened)
}

fn letters() -> Screen {
    letters_watched().0
}

fn display(units: &[u16]) -> String {
    String::from_utf16_lossy(units)
}

#[test]
fn a_click_selects_and_ctrl_and_shift_clicks_extend() {
    let s = letters();
    assert_eq!(
        s.rows(),
        ["alpha.txt", "beta.txt", "delta.txt", "gamma.txt"]
    );

    s.click_row("beta.txt", &[], LEFT);
    assert_eq!(s.selected(), ["beta.txt"]);
    assert_eq!(s.status(), "4개 중 1개 선택 · 1 KB");
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);

    s.wait(1_000);
    s.click_row("gamma.txt", &[Held::Ctrl], LEFT);
    assert_eq!(s.selected(), ["beta.txt", "gamma.txt"]);

    s.wait(1_000);
    s.click_row("alpha.txt", &[], LEFT);
    s.wait(1_000);
    s.click_row("delta.txt", &[Held::Shift], LEFT);
    assert_eq!(s.selected(), ["alpha.txt", "beta.txt", "delta.txt"]);
    assert!(s.status().starts_with("4개 중 3개 선택"), "{}", s.status());
}

#[test]
fn a_click_on_empty_space_clears_the_selection_and_a_drag_from_it_draws_a_marquee() {
    let s = letters();
    s.click_row("beta.txt", &[], LEFT);
    s.wait(1_000);

    s.mouse_down(s.in_items(600.0, 300.0), LEFT);
    assert_eq!(s.selected(), Vec::<String>::new());
    assert!(!s.pane().marquee.shown);

    s.mouse_move(s.in_items(20.0, 30.0));
    let marquee = s.pane().marquee;
    assert!(marquee.shown);
    assert_eq!((marquee.x, marquee.y), (20.0, 30.0));
    assert_eq!(s.selected(), ["beta.txt", "delta.txt", "gamma.txt"]);

    s.mouse_up(s.in_items(20.0, 30.0), LEFT);
    assert!(!s.pane().marquee.shown);
    assert_eq!(s.selected(), ["beta.txt", "delta.txt", "gamma.txt"]);
}

#[test]
fn a_double_click_on_a_folder_opens_it() {
    let s = screen();
    s.open("C:\\work", vec![dir("sub"), file("a.txt", 1)]);
    s.click_row("sub", &[], LEFT);
    s.click_row("sub", &[], LEFT);
    s.serve(vec![file("inside.txt", 1)]);
    assert_eq!(s.label("tab"), "sub");
    assert_eq!(s.rows(), ["inside.txt"]);
}

#[test]
fn arrow_keys_home_end_and_page_down_move_the_selection_and_scroll_it_into_view() {
    let s = screen();
    s.open("C:\\big", files("f", 300));
    s.click_row("f0000.txt", &[], LEFT);

    s.press(&[], Vk::DOWN, Key::DownArrow);
    assert_eq!(s.selected(), ["f0001.txt"]);
    s.press(&[Held::Shift], Vk::DOWN, Key::DownArrow);
    assert_eq!(s.selected(), ["f0001.txt", "f0002.txt"]);

    s.press(&[], Vk::END, Key::End);
    assert_eq!(s.selected(), ["f0299.txt"]);
    assert_eq!(s.rows().last().map(String::as_str), Some("f0299.txt"));

    s.press(&[], Vk::HOME, Key::Home);
    assert_eq!(s.selected(), ["f0000.txt"]);
    assert_eq!(s.rows()[0], "f0000.txt");

    let page = s.rows().len();
    s.press(&[], Vk::NEXT, Key::PageDown);
    let landed = s.selected();
    assert_eq!(landed.len(), 1);
    assert_ne!(landed[0], "f0000.txt");
    assert!(page > 5 && s.rows().contains(&landed[0]));
}

#[test]
fn ctrl_a_selects_everything_and_typing_finds_a_name() {
    let s = letters();
    s.click_row("alpha.txt", &[], LEFT);

    s.press(&[Held::Ctrl], Vk::letter(b'A'), "a");
    assert_eq!(s.selected().len(), 4);
    assert!(s.status().starts_with("4개 중 4개 선택"), "{}", s.status());

    s.type_text("ga");
    assert_eq!(s.selected(), ["gamma.txt"]);
}

#[test]
fn f2_opens_the_editor_on_the_stem_and_enter_renames_through_a_file_job() {
    let (s, opened) = letters_watched();
    s.click_row("beta.txt", &[], LEFT);
    s.press(&[], Vk::f(2), Key::F2);

    assert_eq!(s.ui.get_focus_zone(), FocusZone::Rename);
    let rename = s.pane().rename;
    assert!(rename.open);
    assert_eq!(rename.text, "beta.txt");
    assert_eq!((rename.select_from, rename.select_to), (0, 4));
    let editor = s.by_id("rename");
    assert_eq!(editor.accessible_value().as_deref(), Some("beta.txt"));

    // Typing replaces the selected stem; the extension stays.
    s.type_text("omega");
    s.press(&[], Vk::RETURN, Key::Return);
    assert!(s.all("rename").is_empty());
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);

    let (key, job) = s.take(Slot::FileOp);
    let Job::FileOp(FileOp::Rename { item, new_name }) = job else {
        panic!("Enter in the editor asks for a rename");
    };
    assert_eq!(display(item.display().units()), "C:\\work\\beta.txt");
    assert_eq!(display(&new_name), "omega.txt");

    s.reply(key, Reply::End(Ok(())));
    assert_eq!(s.rows()[1], "beta.txt", "the list waits for the watch");
    s.reply(
        opened.watch,
        Reply::Changes(vec![FolderChange::Renamed {
            old: WStr::from("beta.txt"),
            new: WStr::from("omega.txt"),
        }]),
    );
    let (stat, job) = s.take(Slot::Stat);
    let Job::Stat { names, .. } = job else {
        panic!("the stat slot carries a stat job");
    };
    let found = names
        .iter()
        .map(|n| (n.clone(), Some(file("omega.txt", 1))));
    s.reply(stat, Reply::Stat(found.collect()));
    s.settle();
    assert_eq!(
        s.rows(),
        ["alpha.txt", "delta.txt", "gamma.txt", "omega.txt"]
    );
    assert_eq!(
        s.selected(),
        ["omega.txt"],
        "the selection follows the rename"
    );
}

#[test]
fn escape_in_the_rename_editor_cancels_and_the_file_keys_do_not_leak_from_it() {
    let s = letters();
    s.click_row("beta.txt", &[], LEFT);
    s.press(&[], Vk::f(2), Key::F2);
    assert!(s.pane().rename.open);

    // Delete is the text box's: the selected stem goes, no file does.
    s.press(&[], Vk::DELETE, Key::Delete);
    assert_eq!(s.count(Slot::FileOp), 0);
    assert_eq!(
        s.by_id("rename").accessible_value().as_deref(),
        Some(".txt")
    );

    s.press(&[], Vk::ESCAPE, Key::Escape);
    assert!(!s.pane().rename.open);
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);
    assert_eq!(s.count(Slot::FileOp), 0);
    assert_eq!(s.rows()[1], "beta.txt");
}

#[test]
fn a_click_elsewhere_ends_the_rename() {
    let s = letters();
    s.click_row("beta.txt", &[], LEFT);
    s.press(&[], Vk::f(2), Key::F2);
    s.wait(1_000);
    s.click_row("gamma.txt", &[], LEFT);
    assert!(!s.pane().rename.open);
    assert_eq!(s.count(Slot::FileOp), 0);
    assert_eq!(s.selected(), ["gamma.txt"]);
}

#[test]
fn delete_asks_for_the_recycle_bin_and_ctrl_shift_n_for_a_new_folder() {
    let s = letters();
    s.click_row("beta.txt", &[], LEFT);
    s.wait(1_000);
    s.click_row("gamma.txt", &[Held::Ctrl], LEFT);

    s.press(&[], Vk::DELETE, Key::Delete);
    let (_, job) = s.take(Slot::FileOp);
    let Job::FileOp(FileOp::Recycle(items)) = job else {
        panic!("Delete asks for the recycle bin");
    };
    let items: Vec<String> = items.iter().map(|i| display(i.display().units())).collect();
    assert_eq!(items, ["C:\\work\\beta.txt", "C:\\work\\gamma.txt"]);

    s.press(&[Held::Ctrl, Held::Shift], Vk::letter(b'N'), "N");
    let (key, job) = s.take(Slot::FileOp);
    assert!(matches!(job, Job::FileOp(FileOp::NewFolder { .. })));

    // The folder's rename editor opens once the watch has listed it.
    let made = flexdir_core::testing::loc("C:\\work\\새 폴더");
    s.reply(key, Reply::Created(made));
    assert!(!s.pane().rename.open);
}

#[test]
fn ctrl_c_puts_the_selection_on_the_clipboard_and_ctrl_v_asks_it_back() {
    let s = letters();
    s.click_row("beta.txt", &[], LEFT);
    s.press(&[Held::Ctrl], Vk::letter(b'C'), "c");
    let (_, job) = s.take(Slot::FileOp);
    assert!(matches!(job, Job::ClipboardSet { cut: false, ref paths } if paths.len() == 1));

    s.press(&[Held::Ctrl], Vk::letter(b'V'), "v");
    let (_, job) = s.take(Slot::FileOp);
    assert!(matches!(job, Job::ClipboardGet));
}

#[test]
fn a_column_header_click_sorts_by_it_and_a_second_click_reverses() {
    let s = screen();
    s.open(
        "C:\\work",
        vec![
            file("small.txt", 1),
            file("big.txt", 900),
            file("mid.txt", 50),
        ],
    );
    assert_eq!(s.rows(), ["big.txt", "mid.txt", "small.txt"]);
    assert_eq!(s.pane().sort_column, 0);

    let columns = s.all("column");
    assert_eq!(columns.len(), 4);
    columns[1].mock_single_click(LEFT);
    tick();
    s.settle();
    assert_eq!(s.pane().sort_column, 1);
    let by_size = s.rows();

    let descending = s.pane().sort_descending;
    assert_eq!(by_size[1], "mid.txt");

    s.all("column")[1].mock_single_click(LEFT);
    tick();
    s.settle();
    let reversed: Vec<String> = by_size.iter().rev().cloned().collect();
    assert_eq!(s.rows(), reversed);
    assert_ne!(s.pane().sort_descending, descending);
}

#[test]
fn ctrl_digits_sort_and_ctrl_shift_digits_change_the_view_by_virtual_key() {
    let s = letters();
    // Slint reports Ctrl+Shift+2 as the character the key made; the virtual key decides.
    s.press(&[Held::Ctrl, Held::Shift], Vk::digit(2), "@");
    assert_eq!(s.label("status-view"), "목록");
    s.press(&[Held::Ctrl], Vk::digit(2), "2");
    s.settle();
    s.press(&[Held::Ctrl, Held::Shift], Vk::digit(1), "!");
    assert_eq!(s.label("status-view"), "자세히");
    assert_eq!(s.pane().sort_column, 1, "Ctrl+2 sorted by size");
}

fn size_of(s: &Screen, name: &str) -> (f32, f32) {
    let size = s.row(name).size();
    (size.width, size.height)
}

#[test]
fn the_four_view_buttons_change_the_shape_of_the_cells() {
    let s = screen();
    s.open("C:\\work", files("f", 40));
    let width = s.ui.invoke_view_width(0);
    assert_eq!(size_of(&s, "f0000.txt"), (width, 28.0));
    assert!(s.by_id("view-details").accessible_checked() == Some(true));
    assert_eq!(s.all("column").len(), 4);

    s.click("view-list");
    assert_eq!(s.label("status-view"), "목록");
    assert_eq!(size_of(&s, "f0000.txt"), (220.0, 26.0));
    assert!(s.all("column").is_empty());
    let per_column = (s.ui.invoke_view_height(0) / 26.0) as usize;
    let first = s.row("f0000.txt").absolute_position();
    let next_column = s.row(&format!("f{per_column:04}.txt")).absolute_position();
    assert_eq!((next_column.x - first.x, next_column.y), (236.0, first.y));

    s.click("view-tiles");
    let width = s.ui.invoke_view_width(0);
    let per_row = (width / 228.0) as usize;
    assert_eq!(
        size_of(&s, "f0000.txt"),
        (width / per_row as f32 - 8.0, 56.0)
    );

    s.click("view-large");
    assert_eq!(s.label("status-view"), "큰 아이콘");
    assert_eq!(size_of(&s, "f0000.txt"), (116.0, 140.0));
    let per_row = (s.ui.invoke_view_width(0) / 124.0) as usize;
    let top = s.row("f0000.txt").absolute_position().y;
    let in_first_row = s
        .cells()
        .iter()
        .filter(|c| c.absolute_position().y == top)
        .count();
    assert_eq!(in_first_row, per_row);
    assert!(s.by_id("view-large").accessible_checked() == Some(true));
    assert!(s.by_id("view-details").accessible_checked() == Some(false));
}

#[test]
fn the_list_view_scrolls_sideways_with_the_wheel_and_the_keys() {
    let s = screen();
    s.open("C:\\big", files("f", 400));
    s.click("view-list");
    assert_eq!(s.rows()[0], "f0000.txt");

    s.wheel(3);
    assert!(!s.rows().contains(&"f0000.txt".to_string()));
    assert!(s.ui.invoke_scroll_x(0) < 0.0 && s.ui.invoke_scroll_y(0) == 0.0);

    s.wheel(1);
    let first = s.rows()[0].clone();
    s.click_row(&first, &[], LEFT);
    s.press(&[], Vk::END, Key::End);
    assert_eq!(s.selected(), ["f0399.txt"]);
    s.press(&[], Vk::HOME, Key::Home);
    assert_eq!(s.selected(), ["f0000.txt"]);
    assert_eq!(s.ui.invoke_scroll_x(0), 0.0);
}

fn tool_ids(s: &Screen) -> Vec<String> {
    let known = [
        "nav-back",
        "nav-forward",
        "nav-up",
        "nav-refresh",
        "tool-known",
        "tool-editor",
        "tool-terminal",
        "view-details",
        "view-list",
        "view-tiles",
        "view-large",
        "tool-group",
        "tool-more",
    ];
    let shown = known.iter().filter(|id| !s.all(id).is_empty());
    shown.map(|id| id.to_string()).collect()
}

#[test]
fn the_tools_end_the_tab_row_and_the_address_follows_the_moving_buttons() {
    let s = letters();
    let right_edge = |id: &str| {
        let e = s.by_id(id);
        e.absolute_position().x + e.size().width
    };
    let window = s.ui.window().size().width as f32;
    assert!(
        window - right_edge("tool-group") < 12.0,
        "the last tool is {} from the right edge",
        window - right_edge("tool-group")
    );
    let crumb = s.by_id("crumb").absolute_position().x;
    assert!(
        crumb - right_edge("tool-known") < 12.0,
        "the first breadcrumb is {} from the known-folder button",
        crumb - right_edge("tool-known")
    );
    assert!(right_edge("nav-refresh") <= s.by_id("tool-known").absolute_position().x);
}

#[test]
fn a_narrowing_pane_folds_the_toolbar_in_the_spec_order() {
    let s = screen();
    s.open("C:\\work", files("f", 3));
    let all = tool_ids(&s);
    assert_eq!(all.len(), 12, "nothing folds in a wide pane: {all:?}");
    assert!(!all.contains(&"tool-more".to_string()));
    assert_eq!(
        s.label("nav-back"),
        "뒤로 (Alt+←)",
        "a button is named by its tooltip"
    );

    // Mockup d1 keeps the moving buttons and the known-folder menu in the navigation row,
    // so they stay whatever the width.
    let stays = names(&[
        "nav-back",
        "nav-forward",
        "nav-up",
        "nav-refresh",
        "tool-known",
    ]);
    // A pane this narrow is one of a split; the window stands in for it here.
    let mut seen = vec![all.clone()];
    for width in (560..800).rev().step_by(4) {
        s.ui.window()
            .set_size(LogicalSize::new(width as f32, 600.0));
        tick();
        tick();
        let now = tool_ids(&s);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    let folded: Vec<Vec<String>> = seen
        .iter()
        .map(|shown| {
            let gone = all.iter().filter(|id| !shown.contains(id));
            gone.cloned().collect()
        })
        .collect();
    // Rank 1 (the tool pair) folds first, then rank 2 (grouping), then rank 3 (view modes).
    assert_eq!(
        folded,
        [
            names(&[]),
            names(&["tool-editor", "tool-terminal"]),
            names(&["tool-editor", "tool-terminal", "tool-group"]),
            names(&[
                "tool-editor",
                "tool-terminal",
                "view-details",
                "view-list",
                "view-tiles",
                "view-large",
                "tool-group"
            ]),
        ]
    );
    for shown in &seen[1..] {
        assert!(shown.contains(&"tool-more".to_string()));
        assert!(stays.iter().all(|id| shown.contains(id)));
    }
}

#[test]
fn in_the_address_box_ctrl_l_and_f6_are_the_windows_and_delete_is_the_text_boxs() {
    let s = letters();
    s.click_row("beta.txt", &[], LEFT);

    s.press(&[Held::Ctrl], Vk::letter(b'L'), "l");
    assert_eq!(s.ui.get_focus_zone(), FocusZone::Address);
    let address = || s.by_id("address").accessible_value().unwrap_or_default();
    assert_eq!(address(), "C:\\work");

    // All of the path is selected, so Delete empties the box. It deletes no file.
    s.press(&[], Vk::DELETE, Key::Delete);
    assert_eq!(address(), "");
    assert_eq!(s.count(Slot::FileOp), 0);
    assert_eq!(s.rows().len(), 4);

    // F6 is a window command the box never sees; Ctrl+L again selects the text anew.
    s.type_text("abc");
    s.press(&[], Vk::f(6), Key::F6);
    assert_eq!(address(), "abc");
    s.press(&[Held::Ctrl], Vk::letter(b'L'), "l");
    assert_eq!(s.ui.get_focus_zone(), FocusZone::Address);
    s.type_text("x");
    assert_eq!(address(), "x", "the box was selected whole again");

    s.press(&[], Vk::ESCAPE, Key::Escape);
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);
}

#[test]
fn alt_up_goes_to_the_parent_and_alt_d_edits_the_address() {
    let s = screen();
    s.open("C:\\a\\b", vec![file("in-b.txt", 1)]);
    s.click_row("in-b.txt", &[], LEFT);

    s.press(&[Held::Alt], Vk::UP, Key::UpArrow);
    s.serve(vec![dir("b")]);
    assert_eq!(s.label("tab"), "a");

    s.press(&[Held::Alt], Vk::letter(b'D'), "d");
    assert_eq!(s.ui.get_focus_zone(), FocusZone::Address);
    assert_eq!(
        s.by_id("address").accessible_value().as_deref(),
        Some("C:\\a")
    );
}

/// Spec 07 §2.3, §5.3: Ctrl+F takes the search box, Delete there is the box's, Enter opens
/// the results with their folders, Esc gives the list the keyboard back.
#[test]
fn ctrl_f_takes_the_search_box_and_enter_opens_the_results() {
    let s = letters();
    s.click_row("beta.txt", &[], LEFT);
    s.press(&[Held::Ctrl], Vk::letter(b'F'), "f");
    assert_eq!(s.ui.get_focus_zone(), FocusZone::Search);
    let search = || s.by_id("search").accessible_value().unwrap_or_default();
    s.type_text("abc");
    s.press(&[], Vk::BACK, Key::Backspace);
    s.press(&[], Vk::DELETE, Key::Delete);
    assert_eq!(search(), "ab");
    assert_eq!(
        s.count(Slot::FileOp),
        0,
        "Delete in the box deletes no file"
    );

    s.press(&[], Vk::RETURN, Key::Return);
    let (key, job) = s.take(Slot::Search);
    assert!(matches!(job, Job::Search { .. }));
    s.reply(
        key,
        Reply::Found {
            rows: vec![below("deep\\ab.txt", 1)],
            counts: Counts {
                found: 1,
                folders: 2,
                skipped: 0,
            },
        },
    );
    s.reply(key, Reply::End(Ok(())));
    assert_eq!(s.labels("tab"), ["work", "검색: ab"]);
    assert_eq!(s.rows(), ["ab.txt"]);
    let pane = s.pane();
    assert!(pane.columns.location > 0.0, "a location column");
    assert_eq!(
        pane.cells.row_data(0).map(|c| c.location),
        Some("deep".into())
    );
    // The results tab's list has the keyboard; its box shows the text, no longer edited.
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);
    assert_eq!(pane.search_text, "ab");
    assert!(!pane.search_editing);
    assert!(s.all("search").is_empty());

    // Back to the folder tab: its box is not edited either, so it takes no keys.
    let work = s
        .all("tab")
        .into_iter()
        .find(|t| t.accessible_label().as_deref() == Some("work"));
    work.expect("the folder tab").mock_single_click(LEFT);
    tick();
    assert!(
        s.all("search").is_empty(),
        "the folder tab's box is not a text box"
    );
    assert!(!s.pane().search_editing);

    s.press(&[Held::Ctrl], Vk::letter(b'F'), "f");
    assert_eq!(s.ui.get_focus_zone(), FocusZone::Search);
    s.press(&[], Vk::ESCAPE, Key::Escape);
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);
}

/// Spec 07 §3.3: a refused regex marks the box and says why on it.
#[test]
fn a_bad_regex_marks_the_search_box() {
    let s = letters();
    s.click("search-regex");
    assert!(s.pane().search_regex);
    s.press(&[Held::Ctrl], Vk::letter(b'F'), "f");
    s.type_text("(ab");
    s.press(&[], Vk::RETURN, Key::Return);
    assert_eq!(s.count(Slot::Search), 0);
    assert_eq!(s.pane().search_error, "정규식 오류: unclosed group");
    assert_eq!(
        s.by_id("search").accessible_label().as_deref(),
        Some("정규식 오류: unclosed group")
    );
}

#[test]
fn the_address_box_closes_when_focus_leaves_it() {
    let s = letters();
    s.click("address-blank");
    assert_eq!(s.ui.get_focus_zone(), FocusZone::Address);
    s.wait(1_000);
    s.click_row("beta.txt", &[], LEFT);
    assert!(s.all("address").is_empty());
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);
    assert_eq!(s.selected(), ["beta.txt"]);
}

#[test]
fn a_right_click_selects_the_row_and_asks_for_the_shell_menu_at_the_screen_point() {
    let s = letters();
    let row = s.row("gamma.txt");
    let (at, size) = (row.absolute_position(), row.size());
    s.click_row("gamma.txt", &[], PointerEventButton::Right);
    assert_eq!(s.selected(), ["gamma.txt"]);

    let (_, job) = s.take(Slot::ShellMenu);
    let Job::ShellMenu {
        folder,
        names,
        screen,
        ..
    } = job
    else {
        panic!("a right click asks for the shell menu");
    };
    assert_eq!(display(folder.display().units()), "C:\\work");
    let names: Vec<String> = names.iter().map(|n| display(n.units())).collect();
    assert_eq!(names, ["gamma.txt"]);
    let middle = (at.x + size.width / 2.0, at.y + size.height / 2.0);
    assert_eq!(screen, (middle.0.round() as i32, middle.1.round() as i32));
}

#[test]
fn a_press_on_the_scroll_bar_is_not_a_click_on_empty_space() {
    let s = screen();
    s.open("C:\\big", files("f", 300));
    s.click_row("f0002.txt", &[], LEFT);
    s.wait(1_000);

    let items = s.items();
    let (origin, size) = (items.absolute_position(), items.size());
    let on_bar = slint::LogicalPosition::new(origin.x + size.width - 4.0, origin.y + 200.0);
    s.mouse_down(on_bar, LEFT);
    s.mouse_up(on_bar, LEFT);
    assert_eq!(s.status(), "300개 중 1개 선택 · 1 KB");
}

#[test]
fn the_grouping_button_opens_a_menu_whose_row_groups_the_list() {
    let s = screen();
    s.open("C:\\work", vec![file("a.txt", 1), file("b.md", 1)]);
    let shown = Rc::new(RefCell::new(Vec::new()));
    let seen = shown.clone();
    s.rt.bridge().set_menu_host(move |menu, at| {
        let labels = menu.rows.iter().filter_map(|row| match row {
            MenuRowView::Item { label, .. } => Some(label.clone()),
            _ => None,
        });
        seen.borrow_mut()
            .push((menu.id, labels.collect::<Vec<_>>(), at));
        Some(Command::GroupBy(Some(SortKey::Type)))
    });

    let button = s.by_id("tool-group");
    let below = button.absolute_position().y + button.size().height;
    s.click("tool-group");
    s.settle();

    let shown = shown.borrow();
    let (id, labels, at) = &shown[0];
    assert_eq!(*id, MenuId::GroupBy);
    assert_eq!(labels, &["없음", "이름", "크기", "유형", "수정한 날짜"]);
    assert_eq!(
        at.1,
        below.round() as i32,
        "the menu hangs below its button"
    );
    assert_eq!(s.all("group").len(), 2, "one header per type");
}

#[test]
fn a_group_header_click_folds_its_group() {
    let s = screen();
    s.open(
        "C:\\work",
        vec![file("a.txt", 1), file("b.txt", 1), file("c.md", 1)],
    );
    s.rt.bridge()
        .set_menu_host(|_, _| Some(Command::GroupBy(Some(SortKey::Type))));
    s.click("tool-group");
    s.settle();
    assert_eq!(s.rows().len(), 3);

    let mut headers = s.all("group").into_iter();
    let txt = headers
        .find(|g| g.accessible_label().as_deref() == Some("TXT"))
        .expect("the TXT group's header");
    txt.mock_single_click(LEFT);
    tick();
    s.settle();
    assert_eq!(s.rows(), ["c.md"], "the TXT group folded");
    assert_eq!(s.all("group").len(), 2, "its header stays");
}

#[test]
fn a_button_shows_its_tooltip_after_the_pointer_rests_on_it() {
    let s = letters();
    let button = s.by_id("nav-up");
    let (at, size) = (button.absolute_position(), button.size());
    let over = slint::LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0);
    s.mouse_move(over);
    assert!(s.all("tooltip").is_empty(), "not at once");
    for _ in 0..40 {
        tick();
    }
    assert_eq!(s.label("tooltip"), "상위 폴더 (Alt+↑)");

    s.mouse_move(s.in_items(300.0, 300.0));
    assert!(s.all("tooltip").is_empty());
}

#[test]
fn the_mouse_back_button_over_the_list_goes_back() {
    let s = screen();
    s.open("C:\\a", vec![dir("b")]);
    s.open("C:\\a\\b", vec![file("in-b.txt", 1)]);
    let at = s.in_items(300.0, 300.0);
    s.mouse_down(at, PointerEventButton::Back);
    s.mouse_up(at, PointerEventButton::Back);
    s.serve(vec![dir("b")]);
    assert_eq!(s.label("tab"), "a");
}

#[test]
fn dragging_a_selected_row_past_the_threshold_hands_its_path_to_the_os_drag() {
    let s = letters();
    let dragged = Rc::new(RefCell::new(Vec::new()));
    let seen = dragged.clone();
    s.rt.bridge().set_drag_host(move |paths| {
        let shown = paths.iter().map(|p| display(p.display().units()));
        seen.borrow_mut().push(shown.collect::<Vec<_>>());
    });
    s.click_row("beta.txt", &[], LEFT);
    s.wait(1_000);

    let row = s.row("beta.txt");
    let (at, size) = (row.absolute_position(), row.size());
    let from = slint::LogicalPosition::new(at.x + 40.0, at.y + size.height / 2.0);
    s.mouse_down(from, LEFT);
    s.mouse_move(slint::LogicalPosition::new(from.x + 3.0, from.y));
    assert!(dragged.borrow().is_empty(), "inside the drag distance");
    s.mouse_move(slint::LogicalPosition::new(from.x + 12.0, from.y));
    assert_eq!(*dragged.borrow(), [names(&["C:\\work\\beta.txt"])]);

    // The OS loop ate the release; the next plain click still works as one.
    s.wait(1_000);
    s.click_row("gamma.txt", &[], LEFT);
    assert_eq!(s.selected(), ["gamma.txt"]);
    assert_eq!(dragged.borrow().len(), 1);
}

/// The colour the window paints at a point of the item area's viewport.
fn painted(s: &Screen, x: f32, y: f32) -> (u8, u8, u8) {
    let at = s.in_items(x, y);
    let shot = s.ui.window().take_snapshot().expect("a snapshot");
    let pixel = shot.as_slice()[at.y as usize * shot.width() as usize + at.x as usize];
    (pixel.r, pixel.g, pixel.b)
}

#[test]
fn the_window_is_dark_or_light_as_the_theme_setting_says() {
    let s = letters();
    let theme = |value: &'static str| {
        s.rt.dispatch(Msg::Input(Input::SettingPick {
            key: "theme",
            value,
        }));
        tick();
    };
    theme("Dark");
    assert_eq!(painted(&s, 600.0, 300.0), (0x1f, 0x22, 0x26));

    theme("Light");
    assert_eq!(painted(&s, 600.0, 300.0), (0xff, 0xff, 0xff));
}
