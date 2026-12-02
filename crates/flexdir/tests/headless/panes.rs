//! Tabs, splits and panes: what a key, a click or a drag on them does to the screen.
use flexdir::ui::FocusZone;
use flexdir_core::command::{Command, Vk};
use flexdir_core::effect::{Job, Reply};
use flexdir_core::git::{GitChanges, GitHead, GitStatus, RowMark, Upstream};
use flexdir_core::msg::{Msg, Target};
use flexdir_core::persist::{GlobalViewState, PaneRecord, TabRecord, DEFAULT_COLUMNS};
use flexdir_core::testing::loc;
use flexdir_core::view::MenuRowView;
use flexdir_core::viewmode::ViewMode;
use slint::platform::{Key, PointerEventButton};
use slint::{LogicalPosition, Model};

use crate::scene::{listing, work, LEFT};
use crate::screen::{tick, Held, Screen};

const MIDDLE: PointerEventButton = PointerEventButton::Middle;

fn new_tab_at(s: &Screen, path: &str) {
    s.press(&[Held::Ctrl], Vk::letter(b'T'), "t");
    s.serve_opens(listing);
    s.submit_address(path);
    s.serve_opens(listing);
}

fn split(s: &Screen, panes: usize) {
    s.all("split-preset")[panes - 1].mock_single_click(LEFT);
    tick();
    s.serve_opens(listing);
}

fn right(of: LogicalPosition, by: f32) -> LogicalPosition {
    LogicalPosition::new(of.x + by, of.y)
}

#[test]
fn ctrl_t_adds_a_tab_a_click_switches_and_the_cross_closes() {
    let s = work();
    assert_eq!(s.tabs(0), ["work"]);
    assert!(s.all("tab-close").is_empty(), "a lone tab cannot be closed");

    new_tab_at(&s, "C:\\dev\\flex-dir");
    assert_eq!(s.tabs(0), ["work", "flex-dir"]);
    assert_eq!(s.rows()[0], "crates");
    assert_eq!(s.status(), "항목 7개");
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);

    s.within(0, "tab")[0].mock_single_click(LEFT);
    tick();
    s.serve_opens(listing);
    assert_eq!(s.rows(), ["sub", "alpha.txt", "beta.png"]);
    let chips = s.pane().tabs;
    let active: Vec<bool> = chips.iter().map(|t| t.active).collect();
    assert_eq!(active, [true, false]);

    assert_eq!(s.within(0, "tab-close").len(), 2);
    s.within(0, "tab-close")[1].mock_single_click(LEFT);
    tick();
    assert_eq!(s.tabs(0), ["work"]);
}

/// How many cells stand in the first line of the item area.
fn first_line(s: &Screen) -> usize {
    let cells = s.cells();
    let top = cells[0].absolute_position().y;
    let line = cells.iter().filter(|c| c.absolute_position().y == top);
    line.count()
}

fn remembered_tab(path: &str) -> TabRecord {
    TabRecord {
        folder: loc(path),
        pinned: false,
        title: None,
    }
}

#[test]
fn a_restored_background_tab_draws_its_rows_when_it_comes_in_front() {
    let s = crate::screen::screen();
    let tabs = vec![
        remembered_tab("C:\\work"),
        remembered_tab("C:\\dev\\flex-dir"),
    ];
    s.restore(GlobalViewState {
        panes: Some(vec![PaneRecord {
            tabs,
            active: 0,
            columns: DEFAULT_COLUMNS,
        }]),
        ..GlobalViewState::default()
    });
    s.serve_opens(listing);
    assert_eq!(s.tabs(0), ["work", "flex-dir"]);
    assert_eq!(s.rows(), ["sub", "alpha.txt", "beta.png"]);

    s.within(0, "tab")[1].mock_single_click(LEFT);
    tick();
    s.release_watches();
    s.serve_opens(listing);
    assert_eq!(s.status(), "항목 7개");
    assert_eq!(
        s.rows().len(),
        7,
        "the tab that came in front draws its rows"
    );
}

#[test]
fn a_tab_that_was_behind_while_the_window_grew_fills_the_new_width() {
    // Both tabs in the same view, so that the switch itself changes nothing the item area
    // would report.
    let large_icons = |s: &Screen| {
        s.rt.dispatch(Msg::Command {
            cmd: Command::ViewAs(ViewMode::LargeIcons),
            target: Target::Active,
        });
        tick();
        s.finish_work();
    };
    let s = work();
    large_icons(&s);
    new_tab_at(&s, "D:\\측정\\캡처");
    large_icons(&s);
    let narrow = first_line(&s);

    s.within(0, "tab")[0].mock_single_click(LEFT);
    tick();
    s.serve_opens(listing);
    s.resize(1500.0, 600.0);
    s.within(0, "tab")[1].mock_single_click(LEFT);
    tick();
    s.serve_opens(listing);
    assert!(
        first_line(&s) > narrow,
        "{} in a line at 1500 wide, {narrow} at 1000",
        first_line(&s)
    );
}

#[test]
fn a_pinned_tab_stands_first_as_an_icon_and_the_middle_button_closes_only_a_loose_one() {
    let s = work();
    new_tab_at(&s, "C:\\dev\\flex-dir");
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let rows = seen.clone();
    s.rt.bridge().set_menu_host(move |menu, _| {
        let labels = menu.rows.iter().filter_map(|row| match row {
            MenuRowView::Item { label, .. } => Some(label.clone()),
            _ => None,
        });
        *rows.borrow_mut() = labels.collect();
        Some(Command::TogglePin)
    });
    s.right_click(&s.within(0, "tab")[1]);
    assert_eq!(
        *seen.borrow(),
        [
            "닫기",
            "다른 탭 모두 닫기",
            "오른쪽 탭 닫기",
            "복제",
            "탭 고정",
            "이름 바꾸기",
            "다른 페인으로 보내기",
            "여기서 분할"
        ]
    );
    assert_eq!(
        s.tabs(0),
        ["flex-dir", "work"],
        "the pinned tab is drawn first"
    );
    let chips = s.pane().tabs;
    let pinned = chips.row_data(0).expect("the pinned tab");
    assert!(pinned.pinned && pinned.width == 28.0 && pinned.x == 0.0);
    assert_eq!(
        s.within(0, "tab-close").len(),
        1,
        "a pinned tab has no cross"
    );

    let pinned = Screen::middle_of(&s.within(0, "tab")[0]);
    s.mouse_down(pinned, MIDDLE);
    s.mouse_up(pinned, MIDDLE);
    assert_eq!(s.tabs(0).len(), 2, "a pinned tab does not close");

    new_tab_at(&s, "D:\\측정\\캡처");
    assert_eq!(s.tabs(0), ["flex-dir", "work", "캡처"]);
    let loose = Screen::middle_of(&s.within(0, "tab")[1]);
    s.mouse_down(loose, MIDDLE);
    s.mouse_up(loose, MIDDLE);
    assert_eq!(s.tabs(0), ["flex-dir", "캡처"]);
}

#[test]
fn the_plus_and_a_double_click_on_the_strips_empty_part_add_a_tab() {
    let s = work();
    s.click_in(0, "new-tab");
    s.serve_opens(listing);
    assert_eq!(s.tabs(0), ["work", "work"]);

    let strip = s.one_in(0, "tab-strip");
    let (at, size) = (strip.absolute_position(), strip.size());
    let empty = LogicalPosition::new(at.x + size.width - 10.0, at.y + size.height / 2.0);
    for _ in 0..2 {
        s.mouse_down(empty, LEFT);
        s.mouse_up(empty, LEFT);
    }
    s.serve_opens(listing);
    assert_eq!(s.tabs(0).len(), 3);
}

#[test]
fn a_pinned_tab_is_renamed_from_its_menu_too() {
    let s = work();
    s.rt.dispatch(Msg::Command {
        cmd: Command::TogglePin,
        target: Target::Active,
    });
    tick();
    s.rt.bridge().set_menu_host(|_, _| Some(Command::RenameTab));
    s.right_click(&s.within(0, "tab")[0]);
    assert_eq!(s.ui.get_focus_zone(), FocusZone::TabTitle);
    assert_eq!(
        s.by_id("tab-title").accessible_value().as_deref(),
        Some("work")
    );

    s.type_text("mine");
    s.press(&[], Vk::RETURN, Key::Return);
    assert_eq!(s.tabs(0), ["mine"]);
    assert!(s.all("tab-title").is_empty());
}

#[test]
fn renaming_a_tab_from_its_menu_edits_the_title_in_place() {
    let s = work();
    s.rt.bridge().set_menu_host(|_, _| Some(Command::RenameTab));
    s.right_click(&s.within(0, "tab")[0]);
    assert_eq!(s.ui.get_focus_zone(), FocusZone::TabTitle);
    assert_eq!(
        s.by_id("tab-title").accessible_value().as_deref(),
        Some("work")
    );

    s.type_text("mine");
    s.press(&[], Vk::RETURN, Key::Return);
    assert_eq!(s.tabs(0), ["mine"]);
    assert!(s.all("tab-title").is_empty());
    assert_eq!(
        s.ui.get_focus_zone(),
        FocusZone::Other,
        "a tab title has no list or tree to give the keyboard back to"
    );

    s.right_click(&s.within(0, "tab")[0]);
    s.type_text("dropped");
    s.press(&[], Vk::ESCAPE, Key::Escape);
    assert_eq!(s.tabs(0), ["mine"], "Esc leaves the title as it was");
    assert!(s.all("tab-title").is_empty());
}

#[test]
fn the_split_presets_show_two_three_and_four_panes_and_shrinking_folds_them() {
    let s = work();
    assert_eq!(s.shown_places(), [0]);
    assert_eq!(s.all("status-left").len(), 1, "a status bar per pane");

    split(&s, 2);
    assert_eq!(s.shown_places(), [0, 1]);
    assert_eq!(s.all("status-left").len(), 2);
    assert_eq!(
        s.tabs(1),
        ["work"],
        "the new pane opens the active pane's folder"
    );
    assert_eq!(s.all("splitter-columns").len(), 1);
    assert!(s.all("splitter-rows").is_empty());

    split(&s, 3);
    assert_eq!(s.shown_places(), [0, 1, 2]);
    let rows = s.by_id("splitter-rows");
    let right_pane = s.ui.invoke_pane_x(1);
    assert!(
        rows.absolute_position().x >= right_pane - 1.0,
        "in a 3-way split the line between the rows is the right column's alone"
    );

    split(&s, 4);
    assert_eq!(s.shown_places(), [0, 1, 2, 3]);
    assert!(s.by_id("splitter-rows").absolute_position().x < right_pane);
    let checked: Vec<bool> = s
        .all("split-preset")
        .iter()
        .map(|p| p.accessible_checked() == Some(true))
        .collect();
    assert_eq!(checked, [false, false, false, true]);

    split(&s, 1);
    assert_eq!(s.shown_places(), [0]);
    assert_eq!(s.all("status-left").len(), 1);
    assert!(s.all("splitter-columns").is_empty());

    // The folded panes kept their tabs: they come back without opening anew.
    s.all("split-preset")[1].mock_single_click(LEFT);
    tick();
    assert_eq!(s.tabs(1), ["work"]);
}

/// Spec 05 6: every pane has a status bar of its own, speaking for its active tab whether
/// the pane is active or not. A narrow bar drops the view mode first, then free space, and
/// the line keeps at least 120.
#[test]
fn each_pane_has_its_own_status_bar_and_a_narrow_one_drops_view_mode_then_free_space() {
    let s = work();
    split(&s, 2);
    s.click_in(1, "tab");
    s.submit_address("C:\\dev\\flex-dir");
    s.serve_opens(listing);
    let (asked, _) = s.take_job(|j| matches!(j, Job::FreeSpace(_)));
    s.reply(asked, Reply::FreeSpace(Some((213 << 30, 500 << 30))));
    s.click_in(0, "tab");
    assert_eq!(s.place(), 0);

    let line = |place| s.labels_in(place, "status-left");
    assert_eq!(line(0), ["항목 3개"], "the inactive pane's bar is its own");
    assert_eq!(line(1), ["항목 7개"]);
    assert_eq!(s.labels_in(1, "status-free"), ["여유 공간 213.0 GB"]);
    assert_eq!(s.labels_in(1, "status-view"), ["자세히"]);
    assert!(
        s.labels_in(0, "status-free").is_empty(),
        "pane 0 has no answer yet"
    );

    let shown = |id| !s.within(1, id).is_empty();
    let mut view_gone_at = None;
    let mut free_gone_at = None;
    for width in (500..=1600).rev().step_by(10) {
        s.resize(width as f32, 600.0);
        let pane = s.ui.invoke_pane_width(1);
        let left = s.one_in(1, "status-left").size().width;
        if !shown("status-view") && view_gone_at.is_none() {
            view_gone_at = Some(pane);
            assert!(
                shown("status-free"),
                "free space outlasts the view mode at {pane}"
            );
        }
        if !shown("status-free") && free_gone_at.is_none() {
            free_gone_at = Some(pane);
            assert!(!shown("status-view"), "the view mode went first");
        }
        if pane >= 140.0 {
            assert!(
                left >= 120.0 - 0.5,
                "the line keeps 120 at pane {pane}: {left}"
            );
        }
    }
    let (view, free) = (
        view_gone_at.expect("the view mode folds"),
        free_gone_at.expect("free space folds"),
    );
    assert!(
        free < view,
        "free space folds at a narrower pane ({free}) than the view mode ({view})"
    );
}

#[test]
fn a_click_in_the_other_pane_makes_it_active_and_the_status_bar_speaks_for_it() {
    let s = work();
    split(&s, 2);
    assert_eq!(s.place(), 0);
    assert!(s.pane_at(0).active && !s.pane_at(1).active);
    assert_eq!(s.status(), "항목 3개");

    s.click_in(1, "tab");
    assert_eq!(s.place(), 1);
    assert!(!s.pane_at(0).active && s.pane_at(1).active);
    s.submit_address("C:\\dev\\flex-dir");
    s.serve_opens(listing);
    assert_eq!(s.status(), "항목 7개");
    assert_eq!(s.tabs(0), ["work"]);
    assert_eq!(s.tabs(1), ["flex-dir"]);

    // A row of the left pane: selecting it and making its pane active are one act.
    let alpha = s
        .within(0, "row")
        .into_iter()
        .find(|r| r.accessible_label().as_deref() == Some("alpha.txt"))
        .expect("the left pane still lists its folder");
    alpha.mock_single_click(LEFT);
    tick();
    assert_eq!(s.place(), 0);
    assert_eq!(s.status(), "3개 중 1개 선택 · 1 KB");
    assert_eq!(s.ui.get_focus_zone(), FocusZone::List);
    assert_eq!(s.ui.get_focus_pane(), 0);
}

#[test]
fn f6_goes_to_the_other_pane() {
    let s = work();
    split(&s, 2);
    s.click_row("alpha.txt", &[], LEFT);
    assert_eq!(s.place(), 0);

    s.press(&[], Vk::f(6), Key::F6);
    assert_eq!(s.place(), 1);
    s.press(&[], Vk::TAB, Key::Tab);
    assert_eq!(s.place(), 0);
}

#[test]
fn dragging_a_column_edge_sets_that_column_from_where_the_drag_began() {
    let s = work();
    assert_eq!(s.pane().columns.name, 320.0);
    let grip = Screen::middle_of(&s.within(0, "column-grip")[0]);
    s.mouse_down(grip, LEFT);
    s.mouse_move(right(grip, 25.0));
    assert_eq!(s.pane().columns.name, 345.0);
    // Not a sum of steps: the grip moved with the edge, the width still counts from the start.
    s.mouse_move(right(grip, 40.0));
    assert_eq!(s.pane().columns.name, 360.0);
    // The drag asks for 32 at the least; the pane's own range for a column starts at 48.
    s.mouse_move(right(grip, -500.0));
    assert_eq!(s.pane().columns.name, 48.0);
    s.mouse_up(right(grip, -500.0), LEFT);
    assert_eq!(
        s.pane().columns.size,
        90.0,
        "the columns after it keep their widths"
    );
}

#[test]
fn a_double_click_on_a_column_edge_fits_the_column_to_what_is_on_screen() {
    let s = work();
    let twice = |at: LogicalPosition| {
        for _ in 0..2 {
            s.mouse_down(at, LEFT);
            s.mouse_up(at, LEFT);
        }
    };
    twice(Screen::middle_of(&s.within(0, "column-grip")[0]));
    let fitted = s.pane().columns.name;
    assert!(
        (60.0..200.0).contains(&fitted),
        "the name column fits its three short names: {fitted}"
    );
    twice(Screen::middle_of(&s.within(0, "column-grip")[1]));
    assert!(s.pane().columns.size < 90.0);
}

#[test]
fn dragging_the_splitter_between_the_panes_moves_it_and_reports_the_ratio_at_the_end() {
    let s = work();
    split(&s, 2);
    let before = s.ui.invoke_pane_width(0);
    let line = Screen::middle_of(&s.by_id("splitter-columns"));
    s.mouse_down(line, LEFT);
    s.mouse_move(right(line, 30.0));
    assert_eq!(
        s.ui.invoke_pane_width(0),
        before + 30.0,
        "it moves while dragged"
    );
    s.mouse_up(right(line, 30.0), LEFT);
    assert_eq!(s.ui.invoke_pane_width(0), before + 30.0);
    // Neither column gets narrower than 320.
    s.mouse_down(right(line, 30.0), LEFT);
    s.mouse_move(right(line, 400.0));
    assert_eq!(s.ui.invoke_pane_width(1), 323.0);
    s.mouse_up(right(line, 400.0), LEFT);
    assert!(s.ui.get_col_ratio() > 0.5);
    assert_eq!(s.ui.get_row_ratio(), 0.5, "the other axis is left alone");
}

#[test]
fn a_tab_dragged_onto_the_other_panes_strip_moves_there() {
    let s = work();
    new_tab_at(&s, "C:\\dev\\flex-dir");
    split(&s, 2);
    assert_eq!(s.tabs(0), ["work", "flex-dir"]);
    assert_eq!(s.tabs(1), ["flex-dir"]);

    let from = Screen::middle_of(&s.within(0, "tab")[0]);
    let onto = Screen::middle_of(&s.one_in(1, "tab-strip"));
    s.mouse_down(from, LEFT);
    s.mouse_move(right(from, 2.0));
    assert_eq!(s.pane_at(0).dragged_tab, -1, "inside the drag distance");
    s.mouse_move(onto);
    assert_eq!(s.pane_at(0).dragged_tab, 0);
    assert!(
        s.pane_at(1).drop_target,
        "the other strip is the target as a whole"
    );
    assert!(!s.pane_at(1).insertion_shown);
    s.mouse_up(onto, LEFT);
    s.serve_opens(listing);

    assert_eq!(s.tabs(0), ["flex-dir"]);
    assert_eq!(s.tabs(1), ["flex-dir", "work"]);
    assert!(!s.pane_at(1).drop_target && s.pane_at(0).dragged_tab == -1);
}

#[test]
fn a_tab_dragged_along_its_own_strip_shows_the_insertion_line_and_lands_in_the_gap() {
    let s = work();
    new_tab_at(&s, "C:\\dev\\flex-dir");
    new_tab_at(&s, "D:\\측정\\캡처");
    assert_eq!(s.tabs(0), ["work", "flex-dir", "캡처"]);

    let tabs = s.within(0, "tab");
    let first = Screen::middle_of(&tabs[0]);
    let last = &tabs[2];
    let past = LogicalPosition::new(
        last.absolute_position().x + last.size().width - 4.0,
        first.y,
    );
    s.mouse_down(first, LEFT);
    s.mouse_move(past);
    let strip = s.pane_at(0);
    assert!(strip.insertion_shown && !strip.drop_target);
    let end = last.absolute_position().x + last.size().width - tabs[0].absolute_position().x;
    assert!(
        (strip.insertion_x - end).abs() < 0.01,
        "the line stands after the last tab: {} for {end}",
        strip.insertion_x
    );
    s.mouse_up(past, LEFT);
    s.serve_opens(listing);

    assert_eq!(s.tabs(0), ["flex-dir", "캡처", "work"]);
    assert!(!s.pane_at(0).insertion_shown);
}

#[test]
fn the_wheel_over_a_crowded_strip_scrolls_the_tabs_sideways() {
    let s = work();
    for _ in 0..9 {
        s.press(&[Held::Ctrl], Vk::letter(b'T'), "t");
        s.serve_opens(listing);
    }
    let first = |s: &Screen| s.pane().tabs.row_data(0).expect("the first tab").x;
    let revealed = first(&s);
    assert!(revealed < 0.0, "the newest tab was brought into view");

    // One notch up, in the scroll view's pixels: towards the first tab.
    s.one_in(0, "tab-strip").scroll(0.0, 60.0);
    tick();
    assert_eq!(first(&s), (revealed + 120.0).min(0.0));
    for _ in 0..10 {
        s.one_in(0, "tab-strip").scroll(0.0, 60.0);
        tick();
    }
    assert_eq!(first(&s), 0.0);
}

/// Spec 05 3-3: a breadcrumb wider than its row hides its parts from the left, whole, behind
/// `«`; the current folder stays in sight, and `«` opens the parent folders' menu, whose pick
/// opens that folder.
#[test]
fn a_long_path_keeps_its_last_folder_in_sight_in_a_narrow_pane() {
    let s = work();
    split(&s, 4);
    let path = "C:\\프로젝트 보관함\\2026 하반기 계측 시험 결과\\현장 측정 원본 데이터\\변전소 A 동 3층 배전반\\마지막 폴더";
    s.submit_address(path);
    s.serve_opens(listing);
    let place = s.place();
    let model: Vec<String> = s
        .pane_at(place)
        .crumbs
        .iter()
        .map(|c| c.label.to_string())
        .collect();
    assert_eq!(model.last().map(String::as_str), Some("마지막 폴더"));
    let drawn = s.within(place, "crumb");
    let labels: Vec<String> = drawn
        .iter()
        .map(|c| c.accessible_label().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        labels.last().map(String::as_str),
        Some("마지막 폴더"),
        "the current folder's crumb is drawn: on screen {labels:?}"
    );
    assert!(
        labels.len() < model.len(),
        "some parts are hidden: {labels:?}"
    );
    assert_eq!(
        labels[..],
        model[model.len() - labels.len()..],
        "the hidden ones are the leftmost"
    );
    let more = s.one_in(place, "crumb-more");
    let room_left = more.absolute_position().x + more.size().width;
    for crumb in &drawn {
        assert!(
            crumb.absolute_position().x >= room_left - 0.5,
            "a drawn part is whole, right of `«`: {:?} at {:?}, `«` ends at {room_left}",
            crumb.accessible_label(),
            crumb.absolute_position()
        );
    }

    let asked = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let seen = asked.clone();
    s.rt.bridge().set_menu_host(move |menu, _| {
        assert_eq!(menu.id, flexdir_core::command::MenuId::Crumbs);
        for row in &menu.rows {
            if let MenuRowView::Item { label, .. } = row {
                seen.borrow_mut().push(label.clone());
            }
        }
        Some(Command::OpenCrumb(1))
    });
    more.invoke_accessible_default_action();
    tick();
    let mut parents = model[..model.len() - 1].to_vec();
    parents.reverse();
    assert_eq!(*asked.borrow(), parents);
    s.serve_opens(listing);
    let now: Vec<String> = s
        .pane_at(place)
        .crumbs
        .iter()
        .map(|c| c.label.to_string())
        .collect();
    assert_eq!(now, model[..2]);
    assert!(
        s.within(place, "crumb-more").is_empty(),
        "a short address has no `«`"
    );
}

/// Spec 08 §3-4: a folder in a repository shows the chip on its pane's bar, the whole of it
/// in the tooltip, and a narrowing bar gives up view mode, free space, the arrows, the count,
/// then the branch's tail, before only the icon is left.
#[test]
fn the_repository_chip_shows_and_shrinks_in_the_order_of_spec_08() {
    let s = work();
    s.submit_address("C:\\dev\\flex-dir");
    s.serve_opens(listing);
    let (free, _) = s.take_job(|j| matches!(j, Job::FreeSpace(_)));
    s.reply(free, Reply::FreeSpace(Some((213 << 30, 500 << 30))));
    let (git, _) = s.take_job(|j| matches!(j, Job::Git(_)));
    s.reply(
        git,
        Reply::GitHead(Some(GitHead {
            root: flexdir_core::testing::loc("C:\\dev\\flex-dir"),
            git_dir: flexdir_core::testing::loc("C:\\dev\\flex-dir\\.git"),
            branch: "feature/very-long-branch-name-for-the-status-bar".into(),
            detached: false,
            upstream: Some(Upstream {
                name: "origin/feature".into(),
                ahead: 2,
                behind: 1,
            }),
        })),
    );
    s.reply(
        git,
        Reply::GitChanges(Some(GitStatus {
            changes: GitChanges {
                staged: 1,
                changed: 2,
                untracked: 0,
                conflicted: 0,
                total: 3,
            },
            ..GitStatus::default()
        })),
    );
    let branch = "feature/very-long-branch-name-for-the-status-bar";
    let chip = || s.one_in(0, "status-git");
    let text = || chip().accessible_label().unwrap_or_default().to_string();
    assert_eq!(
        text(),
        format!("{branch} \u{2191}2 \u{2193}1 \u{00B7} 변경 3")
    );
    let tip = chip()
        .accessible_description()
        .unwrap_or_default()
        .to_string();
    assert!(tip.starts_with(&format!("브랜치 {branch}\n")), "{tip}");
    assert!(tip.contains("stage 됨 1"), "{tip}");

    // Each stage, by the first window width it shows at while narrowing.
    let mut seen: Vec<&str> = Vec::new();
    let mut note = |stage: &'static str| {
        if seen.last() != Some(&stage) {
            seen.push(stage);
        }
    };
    for width in (420..=1600).rev().step_by(5) {
        s.resize(width as f32, 600.0);
        let shown = |id| !s.within(0, id).is_empty();
        let t = text();
        let stage = match (shown("status-view"), shown("status-free")) {
            (true, true) => "all",
            (false, true) => "no view",
            (false, false) if t.contains('\u{2191}') => "no free",
            (false, false) if t.contains("변경") => "no arrows",
            (false, false) if t == branch => {
                let w = chip().size().width;
                assert!(
                    w <= 120.0 + 37.0 + 0.5,
                    "the branch is cut at 120: chip {w}"
                );
                "branch"
            }
            (false, false) => "icon",
            (true, false) => "view without free",
        };
        note(stage);
        let left = s.one_in(0, "status-left").size().width;
        if s.ui.invoke_pane_width(0) >= 160.0 + 37.0 {
            assert!(
                left >= 119.5,
                "the line keeps 120 at window {width}: {left}"
            );
        }
    }
    assert_eq!(
        seen,
        ["all", "no view", "no free", "no arrows", "branch", "icon"]
    );
}

/// Spec 08 §5.1: every view mode draws a row's git mark; all but Large icons right of the
/// name, in the name's line.
#[test]
fn every_view_mode_draws_the_git_marks_of_the_rows() {
    let s = work();
    let (git, _) = s.take_job(|j| matches!(j, Job::Git(_)));
    s.reply(
        git,
        Reply::GitHead(Some(GitHead {
            root: loc("C:\\work"),
            git_dir: loc("C:\\work\\.git"),
            branch: "main".into(),
            detached: false,
            upstream: None,
        })),
    );
    let name =
        |n: &str| flexdir_core::text::WStr::from_units(&n.encode_utf16().collect::<Vec<_>>());
    s.reply(
        git,
        Reply::GitChanges(Some(GitStatus {
            changes: GitChanges {
                changed: 2,
                total: 2,
                ..GitChanges::default()
            },
            all: None,
            rows: vec![
                (name("sub"), RowMark::Inside),
                (name("ALPHA.txt"), RowMark::Modified),
            ],
        })),
    );
    for mode in [
        ViewMode::Details,
        ViewMode::List,
        ViewMode::Tiles,
        ViewMode::LargeIcons,
    ] {
        s.rt.dispatch(Msg::Command {
            cmd: Command::ViewAs(mode),
            target: Target::Active,
        });
        tick();
        s.finish_work();
        let marks = s.within(0, "git-mark");
        assert_eq!(marks.len(), 2, "{mode:?}");
        for (row, want) in [("sub", "\u{25CF}"), ("alpha.txt", "M")] {
            let r = s.row(row);
            let (at, size) = (r.absolute_position(), r.size());
            let inside = marks.iter().find(|m| {
                let p = m.absolute_position();
                p.x > at.x + 28.0
                    && p.x < at.x + size.width
                    && p.y >= at.y - 0.5
                    && p.y < at.y + size.height
            });
            let label = inside.map(|m| m.accessible_label().unwrap_or_default().to_string());
            assert_eq!(label.as_deref(), Some(want), "{mode:?}: the mark in {row}");
        }
    }
}

/// The repository chip's tooltip has four lines and the chip sits at the window's bottom
/// edge: the box grows to hold every line and opens above the chip, inside the window.
#[test]
fn the_repository_tooltip_shows_every_line_inside_the_window() {
    let s = work();
    s.submit_address("C:\\dev\\flex-dir");
    s.serve_opens(listing);
    let (git, _) = s.take_job(|j| matches!(j, Job::Git(_)));
    s.reply(
        git,
        Reply::GitHead(Some(GitHead {
            root: loc("C:\\dev\\flex-dir"),
            git_dir: loc("C:\\dev\\flex-dir\\.git"),
            branch: "develop".into(),
            detached: false,
            upstream: Some(Upstream {
                name: "origin/develop".into(),
                ahead: 0,
                behind: 0,
            }),
        })),
    );
    s.reply(git, Reply::GitChanges(Some(GitStatus::default())));
    let chip = s.one_in(0, "status-git");
    let lines = chip
        .accessible_description()
        .unwrap_or_default()
        .lines()
        .count();
    assert_eq!(lines, 4);

    s.mouse_move(LogicalPosition::new(500.0, 300.0));
    s.mouse_move(Screen::middle_of(&chip));
    for _ in 0..40 {
        tick();
    }
    let tip = s.all("tooltip").into_iter().next().expect("a tooltip");
    let (at, size) = (tip.absolute_position(), tip.size());
    // `work` is 1000x600.
    assert!(
        at.y >= 0.0 && at.y + size.height <= 600.0,
        "the text {at:?} {size:?} is inside the window"
    );
    assert!(
        at.y + size.height <= chip.absolute_position().y,
        "it opens above the chip: {at:?} {size:?}, chip at {:?}",
        chip.absolute_position()
    );
    assert!(
        size.height >= 4.0 * 14.0,
        "its box holds all four lines: {size:?}"
    );
}
