//! What stands around the panes: the activity bar and its side panels, the settings panel,
//! the notice bars, and the pictures the core hands over.
use std::cell::RefCell;
use std::rc::Rc;

use flexdir::ui::FocusZone;
use flexdir_core::command::{Command, MenuId, Vk};
use flexdir_core::effect::{Effect, Job, LaunchOutcome, Reply};
use flexdir_core::msg::DropPoint;
use flexdir_core::view::MenuRowView;
use i_slint_backend_testing::ElementHandle;
use slint::platform::Key;
use slint::{LogicalPosition, Model};

use crate::scene::{desk, listing, work, LEFT};
use crate::screen::{tick, Screen};

fn labelled(s: &Screen, id: &str, label: &str) -> ElementHandle {
    let found = s
        .all(id)
        .into_iter()
        .find(|e| e.accessible_label().as_deref() == Some(label));
    found.unwrap_or_else(|| panic!("no {id} labelled {label}"))
}

fn press(e: &ElementHandle) {
    e.mock_single_click(LEFT);
    tick();
}

fn right(of: LogicalPosition, by: f32) -> LogicalPosition {
    LogicalPosition::new(of.x + by, of.y)
}

#[test]
fn the_tree_icon_folds_the_panel_and_unfolds_it_and_the_favorites_icon_swaps_it() {
    let s = desk();
    assert_eq!(s.ui.get_side(), 1);
    assert_eq!(s.label("activity-tree"), "폴더 트리 접기");
    assert_eq!(s.label("panel-title"), "폴더");
    let wide = s.ui.invoke_pane_width(0);

    s.click("activity-tree");
    assert_eq!(s.ui.get_side(), 0);
    assert_eq!(s.label("activity-tree"), "폴더 트리 펴기");
    assert!(s.all("splitter-tree").is_empty(), "no strip is left behind");
    assert_eq!(s.ui.invoke_pane_x(0), 44.0);
    assert_eq!(s.ui.invoke_pane_width(0), wide + 223.0);

    s.click("activity-tree");
    assert_eq!(s.ui.get_side(), 1);
    assert_eq!(s.ui.invoke_pane_width(0), wide);

    s.click("activity-favorites");
    assert_eq!(s.ui.get_side(), 2);
    assert_eq!(s.label("panel-title"), "즐겨찾기");
    assert_eq!(s.labels("tree-node"), ["flex-dir", "캡처"]);
    assert!(s.all("collapse-tree").is_empty());
    assert_eq!(
        s.by_id("activity-favorites").accessible_checked(),
        Some(true)
    );

    s.click("activity-favorites");
    assert_eq!(
        s.ui.get_side(),
        0,
        "the icon of the panel that shows folds it"
    );
}

/// Pressing the node the tree already has selected opens it again in the active pane, after
/// the pane moved away from it.
#[test]
fn a_click_on_the_selected_tree_node_brings_the_pane_back() {
    let s = desk();
    press(&labelled(&s, "tree-node", "데이터 (D:)"));
    s.serve_opens(listing);
    assert_eq!(s.labels_in(0, "crumb"), ["D:"]);

    s.submit_address("D:\\측정\\로그\\2026-11");
    s.serve_opens(listing);
    assert_eq!(s.labels_in(0, "crumb"), ["D:", "측정", "로그", "2026-11"]);

    press(&labelled(&s, "tree-node", "데이터 (D:)"));
    s.serve_opens(listing);
    assert_eq!(s.labels_in(0, "crumb"), ["D:"]);
}

#[test]
fn drives_fill_the_tree_a_node_opens_on_demand_and_a_click_opens_it_in_the_active_pane() {
    let s = desk();
    assert_eq!(
        s.labels("tree-node"),
        ["즐겨찾기", "내 PC", "로컬 디스크 (C:)", "데이터 (D:)"]
    );

    press(&labelled(&s, "tree-arrow", "데이터 (D:)"));
    let asked = s.serve_children(&[("백업", "D:\\백업"), ("측정", "D:\\측정")]);
    assert_eq!(
        asked.map(|at| at.display().to_display()).as_deref(),
        Some("D:\\")
    );
    assert_eq!(
        s.labels("tree-node"),
        [
            "즐겨찾기",
            "내 PC",
            "로컬 디스크 (C:)",
            "데이터 (D:)",
            "백업",
            "측정"
        ]
    );
    let drive = labelled(&s, "tree-node", "데이터 (D:)");
    let child = labelled(&s, "tree-arrow", "측정");
    assert_eq!(
        child.absolute_position().x
            - labelled(&s, "tree-arrow", "데이터 (D:)")
                .absolute_position()
                .x,
        16.0,
        "a level is 16 in"
    );
    assert_eq!(drive.accessible_expanded(), Some(true));

    press(&labelled(&s, "tree-node", "측정"));
    s.serve_opens(listing);
    assert_eq!(s.tabs(0), ["측정"]);
    assert_eq!(s.labels_in(0, "crumb"), ["D:", "측정"]);
    assert_eq!(
        labelled(&s, "tree-node", "측정").accessible_item_selected(),
        Some(true)
    );
    assert_eq!(s.ui.get_focus_zone(), FocusZone::Tree);

    // The tree's own keys: left folds the node above after moving up to it.
    s.press(&[], Vk::UP, Key::UpArrow);
    s.press(&[], Vk::UP, Key::UpArrow);
    s.serve_opens(listing);
    s.press(&[], Vk::LEFT, Key::LeftArrow);
    assert_eq!(
        s.labels("tree-node"),
        ["즐겨찾기", "내 PC", "로컬 디스크 (C:)", "데이터 (D:)"]
    );

    press(&labelled(&s, "tree-arrow", "즐겨찾기"));
    assert_eq!(s.labels("tree-node").len(), 6, "the favorites group opened");
    s.click("collapse-tree");
    assert_eq!(s.labels("tree-node"), ["즐겨찾기", "내 PC"]);
}

fn selected_node(s: &Screen) -> String {
    let nodes = s.all("tree-node").into_iter();
    let mut chosen = nodes.filter(|n| n.accessible_item_selected() == Some(true));
    let label = chosen.next().and_then(|n| n.accessible_label());
    label.unwrap_or_default().to_string()
}

/// Spec 05 키보드 맵 트리: the keys a tree control has. Left on a node that is not open
/// goes to its parent, right on an open one to its first child, Home and End to the ends,
/// PageUp and PageDown a screenful.
#[test]
fn the_tree_moves_to_the_parent_the_first_child_and_the_ends_by_key() {
    let s = desk();
    press(&labelled(&s, "tree-arrow", "데이터 (D:)"));
    s.serve_children(&[("백업", "D:\\백업"), ("측정", "D:\\측정")]);
    press(&labelled(&s, "tree-node", "측정"));
    s.serve_opens(listing);
    assert_eq!(selected_node(&s), "측정");

    s.press(&[], Vk::LEFT, Key::LeftArrow);
    s.serve_opens(listing);
    assert_eq!(selected_node(&s), "데이터 (D:)", "left goes to the parent");
    assert_eq!(s.labels("tree-node").len(), 6, "and folds nothing");

    s.press(&[], Vk::RIGHT, Key::RightArrow);
    s.serve_opens(listing);
    assert_eq!(selected_node(&s), "백업", "right goes to the first child");

    s.press(&[], Vk::HOME, Key::Home);
    assert_eq!(selected_node(&s), "즐겨찾기");
    s.press(&[], Vk::END, Key::End);
    s.serve_opens(listing);
    assert_eq!(selected_node(&s), "측정");
    s.press(&[], Vk::PRIOR, Key::PageUp);
    assert_eq!(
        selected_node(&s),
        "즐겨찾기",
        "five rows are less than a screenful"
    );
    s.press(&[], Vk::NEXT, Key::PageDown);
    s.serve_opens(listing);
    assert_eq!(selected_node(&s), "측정");
}

#[test]
fn a_favorite_is_renamed_in_place_from_its_menu() {
    let s = desk();
    s.click("activity-favorites");
    let shown = Rc::new(RefCell::new(Vec::new()));
    let rows = shown.clone();
    s.rt.bridge().set_menu_host(move |menu, _| {
        assert_eq!(menu.id, MenuId::TreeNode);
        let labels = menu.rows.iter().filter_map(|row| match row {
            MenuRowView::Item { label, .. } => Some(label.clone()),
            _ => None,
        });
        *rows.borrow_mut() = labels.collect();
        Some(Command::FavRename)
    });
    s.right_click(&labelled(&s, "tree-node", "캡처"));
    assert_eq!(
        *shown.borrow(),
        ["이름 바꾸기", "위로", "아래로", "즐겨찾기에서 제거"]
    );
    assert_eq!(s.ui.get_focus_zone(), FocusZone::Favorite);
    assert_eq!(
        s.by_id("tree-label").accessible_value().as_deref(),
        Some("캡처")
    );

    s.type_text("shots");
    s.press(&[], Vk::RETURN, Key::Return);
    assert_eq!(s.labels("tree-node"), ["flex-dir", "shots"]);
    assert!(s.all("tree-label").is_empty());
    let saved = s.take_job(|j| matches!(j, Job::SaveFavorites(_)));
    let Job::SaveFavorites(list) = saved.1 else {
        panic!("the favorites are saved");
    };
    assert_eq!(list[1].1, "shots");
}

#[test]
fn dragging_the_side_panels_edge_resizes_it_within_its_range() {
    let s = desk();
    let edge = Screen::middle_of(&s.by_id("splitter-tree"));
    s.mouse_down(edge, LEFT);
    s.mouse_move(right(edge, 60.0));
    assert_eq!(
        s.ui.invoke_pane_x(0),
        44.0 + 223.0 + 60.0,
        "it follows the drag"
    );
    s.mouse_up(right(edge, 60.0), LEFT);
    assert_eq!(s.ui.get_side_width(), 280.0);

    let edge = Screen::middle_of(&s.by_id("splitter-tree"));
    s.mouse_down(edge, LEFT);
    s.mouse_move(right(edge, -260.0));
    s.mouse_up(right(edge, -260.0), LEFT);
    assert_eq!(
        s.ui.get_side_width(),
        120.0,
        "the core keeps it to 120 at the least"
    );
}

/// Spec 05 분할 배치: the pane area is never narrower than its two columns at their least
/// (320 + 6 + 320); the side panel's edge stops there.
#[test]
fn the_side_panels_edge_stops_where_the_panes_would_get_too_narrow() {
    let s = desk();
    s.resize(1000.0, 600.0);
    // A pane is drawn 3px into the cell of the splitter beside it.
    let least = 646.0 + 3.0;
    let edge = Screen::middle_of(&s.by_id("splitter-tree"));
    s.mouse_down(edge, LEFT);
    s.mouse_move(right(edge, 200.0));
    assert_eq!(s.ui.invoke_pane_width(0), least, "while it is dragged");
    s.mouse_up(right(edge, 200.0), LEFT);
    assert_eq!(s.ui.invoke_pane_width(0), least);
    assert_eq!(s.ui.get_side_width(), 1000.0 - 44.0 - 6.0 - 646.0);
}

#[test]
fn a_drop_anywhere_on_the_side_panel_is_a_new_favorite_and_one_on_a_tab_row_is_refused() {
    let s = desk();
    let bridge = s.rt.bridge();
    assert!(matches!(bridge.drop_point((120.0, 500.0)), DropPoint::Tree));
    let tabs = Screen::middle_of(&s.one_in(0, "tab-strip"));
    assert!(matches!(
        bridge.drop_point((tabs.x, tabs.y)),
        DropPoint::TabStrip(_)
    ));
    let list = s.in_items(300.0, 300.0);
    assert!(matches!(
        bridge.drop_point((list.x, list.y)),
        DropPoint::Item { .. }
    ));
    assert!(matches!(
        bridge.drop_point((20.0, 400.0)),
        DropPoint::Nowhere
    ));

    s.click("activity-tree");
    assert!(matches!(
        bridge.drop_point((20.0, 400.0)),
        DropPoint::Nowhere
    ));
}

fn open_settings(s: &Screen) {
    s.click("activity-settings");
    assert!(s.ui.get_settings_open());
}

#[test]
fn the_hidden_files_check_box_rereads_the_list_under_the_new_policy() {
    let s = work();
    open_settings(&s);
    let check = s.by_id("setting-check");
    assert_eq!(
        check.accessible_label().as_deref(),
        Some("숨김·시스템 파일 보기")
    );
    assert_eq!(check.accessible_checked(), Some(false));

    press(&check);
    assert_eq!(s.by_id("setting-check").accessible_checked(), Some(true));
    let asked = s.asked.borrow();
    let saved = asked.iter().any(
        |e| matches!(e, Effect::Io(r) if matches!(&r.job, Job::SaveSettings(v) if v.show_hidden)),
    );
    assert!(saved, "the setting is saved at once");
    drop(asked);
    s.serve_opens(|path| {
        let mut rows = listing(path);
        rows.push(crate::scene::row("desktop.ini", "구성 설정", "1 KB", ""));
        rows
    });
    s.click("settings-close");
    assert!(!s.ui.get_settings_open());
    assert!(
        s.rows().contains(&"desktop.ini".to_string()),
        "the folder was read again: {:?}",
        s.rows()
    );
}

#[test]
fn a_custom_terminal_opens_its_two_boxes_and_a_failed_try_says_why() {
    let s = work();
    open_settings(&s);
    let boxes = |s: &Screen| -> Vec<bool> {
        let rows = s.ui.get_settings_lines();
        let mut enabled = Vec::new();
        for line in rows.iter() {
            for item in [line.first, line.second] {
                if item.kind == flexdir::ui::SettingKind::Text {
                    enabled.push(item.enabled);
                }
            }
        }
        enabled
    };
    assert_eq!(
        boxes(&s),
        [false, false, false],
        "start folder, exe, arguments"
    );

    press(&s.by_id("setting-combo"));
    let choices = s.labels("setting-option");
    assert_eq!(choices.len(), 6);
    assert_eq!(choices[5], "사용자 지정");
    press(&labelled(&s, "setting-option", "사용자 지정"));
    assert!(s.all("setting-option").is_empty(), "the list closed");
    assert_eq!(s.label("setting-combo"), "사용자 지정");
    assert_eq!(boxes(&s), [false, true, true]);

    press(&labelled(&s, "setting-button", "실행해 보기"));
    let notes = s.labels("setting-note");
    assert!(
        notes.contains(&"사용자 지정 을(를) 찾을 수 없습니다".to_string()),
        "{notes:?}"
    );

    // Typed into the executable's box, taken before the button beside it acts.
    let exe = s.all("setting-text")[1].clone();
    press(&exe);
    assert_eq!(s.ui.get_focus_zone(), FocusZone::SettingsText);
    s.type_text("tool.exe");
    press(&labelled(&s, "setting-button", "실행해 보기"));
    let (launch, job) = s.take_job(|j| matches!(j, Job::Launch { .. }));
    let Job::Launch { exe, .. } = job else {
        panic!("the terminal is launched");
    };
    assert_eq!(exe, "tool.exe");
    s.reply(launch, Reply::Launched(LaunchOutcome::Ok));
    let notes = s.labels("setting-note");
    assert!(
        notes.contains(&"사용자 지정 을(를) 열었습니다".to_string()),
        "{notes:?}"
    );
}

#[test]
fn a_start_folder_that_is_no_full_path_shows_its_reason_under_the_box() {
    let s = work();
    open_settings(&s);
    press(&labelled(&s, "setting-radio", "정해 둔 폴더"));
    assert_eq!(
        labelled(&s, "setting-radio", "정해 둔 폴더").accessible_checked(),
        Some(true)
    );
    press(&s.all("setting-text")[0]);
    s.type_text("work");
    // Delete is the text box's own key here, not the window's.
    s.press(&[], Vk::BACK, Key::Backspace);
    assert_eq!(s.count(flexdir_core::effect::Slot::FileOp), 0);
    assert!(s.all("setting-error").is_empty(), "not while it is typed");
    // A radio button takes no focus, yet the box gives its text up before the pick.
    press(&labelled(&s, "setting-radio", "다크"));
    assert_eq!(s.label("setting-error"), "전체 경로를 입력하세요");
    assert_eq!(
        s.all("setting-text")[0].accessible_value().as_deref(),
        Some("wor")
    );

    press(&labelled(&s, "setting-button", "현재 폴더로"));
    assert!(s.all("setting-error").is_empty());
    assert_eq!(
        s.all("setting-text")[0].accessible_value().as_deref(),
        Some("C:\\work")
    );
}

#[test]
fn a_click_outside_the_settings_panel_closes_it_and_one_inside_does_not() {
    let s = work();
    open_settings(&s);
    let panel = s.by_id("settings");
    let inside = panel.absolute_position();
    s.mouse_down(LogicalPosition::new(inside.x + 200.0, inside.y + 8.0), LEFT);
    s.mouse_up(LogicalPosition::new(inside.x + 200.0, inside.y + 8.0), LEFT);
    assert!(s.ui.get_settings_open());

    s.mouse_down(LogicalPosition::new(60.0, 300.0), LEFT);
    s.mouse_up(LogicalPosition::new(60.0, 300.0), LEFT);
    assert!(!s.ui.get_settings_open());
    assert!(s.all("settings").is_empty());
}

fn update_found(s: &Screen, version: &str) {
    open_settings(s);
    press(&labelled(s, "setting-button", "업데이트 확인"));
    let (asked, _) = s.take_job(|j| matches!(j, Job::UpdateCheck));
    s.reply(asked, Reply::Text(Some(version.into())));
    let (fetched, _) = s.take_job(|j| matches!(j, Job::UpdateDownload(_)));
    s.reply(fetched, Reply::End(Ok(())));
    s.click("settings-close");
}

#[test]
fn a_downloaded_update_shows_its_bar_and_later_takes_it_away() {
    let s = work();
    assert!(s.all("update-text").is_empty());
    let list = s.ui.invoke_view_height(0);

    update_found(&s, "1.0.1");
    assert_eq!(s.label("update-text"), "새 버전 1.0.1 이 준비됐습니다.");
    assert_eq!(s.ui.get_update().version, "1.0.1");
    assert_eq!(s.label("update-install"), "지금 설치");
    assert_eq!(s.label("update-later"), "나중에");
    assert!(
        s.by_id("update-later").absolute_position().x
            > s.by_id("update-install").absolute_position().x,
        "`나중에` is the outermost"
    );
    assert_eq!(
        s.ui.invoke_view_height(0),
        list - 30.0,
        "the list gives the bar room"
    );

    s.click("update-later");
    assert!(s.all("update-text").is_empty());
    assert_eq!(s.ui.invoke_view_height(0), list);
}

#[test]
fn install_now_asks_for_the_update_to_be_applied() {
    let s = work();
    update_found(&s, "1.0.1");
    s.click("update-install");
    let (_, job) = s.take_job(|j| matches!(j, Job::UpdateApply(_)));
    assert!(matches!(job, Job::UpdateApply(version) if version == "1.0.1"));
}

#[test]
fn a_types_icon_reaches_its_rows_once_the_core_has_it() {
    let s = work();
    let with_icon =
        |s: &Screen| -> Vec<bool> { s.pane().cells.iter().map(|c| c.has_icon).collect() };
    assert_eq!(
        with_icon(&s),
        [false, false, false],
        "the place is kept empty"
    );
    let name_at = s.row("alpha.txt").absolute_position();

    s.serve_pictures();
    assert_eq!(with_icon(&s), [true, true, true]);
    let cells = s.pane().cells;
    let icon = cells.row_data(1).expect("the second row").icon;
    assert_eq!((icon.size().width, icon.size().height), (16, 16));
    assert_eq!(s.row("alpha.txt").absolute_position(), name_at);

    // Large icons ask for their own size, and a picture file gets its thumbnail.
    s.press(
        &[crate::screen::Held::Ctrl, crate::screen::Held::Shift],
        Vk::digit(4),
        "$",
    );
    s.finish_work();
    s.serve_pictures();
    let cells = s.pane().cells;
    let mut sizes: Vec<u32> = cells.iter().map(|c| c.icon.size().width).collect();
    sizes.sort_unstable();
    // The picture file keeps the thumbnail it already had: a verdict is not asked again.
    assert_eq!(sizes, [16, 96, 96]);
}

#[test]
fn the_known_folder_menu_carries_each_rows_picture_for_the_host_to_draw() {
    let s = work();
    let (asked, _) = s.take_job(|j| matches!(j, Job::KnownFolders));
    s.reply(
        asked,
        Reply::Places(vec![
            (
                "바탕화면".into(),
                flexdir_core::testing::loc("C:\\Users\\dev\\Desktop"),
            ),
            (
                "다운로드".into(),
                flexdir_core::testing::loc("C:\\Users\\dev\\Downloads"),
            ),
        ]),
    );
    while let Some(Effect::Io(r)) = {
        let mut asked = s.asked.borrow_mut();
        let at = asked
            .iter()
            .position(|e| matches!(e, Effect::Io(r) if matches!(r.job, Job::ItemIcon { .. })));
        at.map(|at| asked.remove(at))
    } {
        s.reply(
            r.key,
            Reply::Image(Some(crate::scene::swatch(16, (1, 2, 3)))),
        );
    }

    let seen = Rc::new(RefCell::new(Vec::new()));
    let (rows, bridge) = (seen.clone(), Rc::downgrade(s.rt.bridge()));
    s.rt.bridge().set_menu_host(move |menu, _| {
        assert_eq!(menu.id, MenuId::KnownFolders);
        let bridge = bridge.upgrade().expect("the bridge is alive");
        for row in &menu.rows {
            if let MenuRowView::Item { label, image, .. } = row {
                let picture = image.and_then(|key| bridge.menu_image(key));
                rows.borrow_mut()
                    .push((label.clone(), picture.map(|p| (p.w, p.h))));
            }
        }
        Some(Command::OpenKnownFolder(1))
    });
    s.click_in(0, "tool-known");
    assert_eq!(
        *seen.borrow(),
        [
            ("바탕화면".to_string(), Some((16, 16))),
            ("다운로드".to_string(), Some((16, 16)))
        ]
    );
    s.serve_opens(listing);
    assert_eq!(s.tabs(0), ["Downloads"]);
}

#[test]
fn the_mouse_back_button_anywhere_in_the_window_moves_the_pane_under_it() {
    let s = work();
    s.submit_address("C:\\dev\\flex-dir");
    s.serve_opens(listing);
    s.all("split-preset")[1].mock_single_click(LEFT);
    tick();
    s.serve_opens(listing);
    assert_eq!(s.tabs(0), ["flex-dir"]);

    // Over the status bar: no pane is under it, so the active one moves.
    s.rt.bridge().nav_button((300.0, 595.0), false);
    s.serve_opens(listing);
    assert_eq!(s.tabs(0), ["work"]);

    // Over the right pane's tab row: that pane becomes active; it has nowhere to go back to.
    let over = Screen::middle_of(&s.one_in(1, "tab-strip"));
    s.rt.bridge().nav_button((over.x, over.y), false);
    assert_eq!(s.place(), 1);

    let over = Screen::middle_of(&s.one_in(0, "tab-strip"));
    s.rt.bridge().nav_button((over.x, over.y), true);
    s.serve_opens(listing);
    assert_eq!(s.place(), 0);
    assert_eq!(s.tabs(0), ["flex-dir"]);
}

#[test]
fn a_right_click_on_a_column_header_opens_the_grouping_menu_for_that_pane() {
    let s = work();
    let asked = Rc::new(RefCell::new(None));
    let seen = asked.clone();
    s.rt.bridge().set_menu_host(move |menu, _| {
        *seen.borrow_mut() = Some(menu.id);
        None
    });
    s.right_click(&labelled(&s, "column", "유형"));
    assert_eq!(*asked.borrow(), Some(MenuId::GroupBy));
}
