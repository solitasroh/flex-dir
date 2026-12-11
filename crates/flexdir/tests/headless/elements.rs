//! Every element and string of spec 05 `## 기능 요소 목록` and `## 문자열 전체`, looked for
//! on the screen in the state that shows it. Where mockup d1 moved an element, its note
//! "명세 요소별 새 자리" says where it is looked for.
use std::cell::RefCell;
use std::rc::Rc;

use flexdir_core::command::{Command, Vk};
use flexdir_core::effect::{Job, Reply};
use flexdir_core::view::MenuRowView;
use i_slint_backend_testing::{ElementHandle, ElementRoot};
use slint::platform::Key;
use slint::{ComponentHandle, LogicalPosition, LogicalSize};

use crate::scene::{desk, listing, work, LEFT};
use crate::screen::{tick, Held, Screen};

/// Whether some element of the window reads exactly `text`.
fn reads(s: &Screen, text: &str) -> bool {
    let text = text.to_string();
    s.ui.root_element()
        .query_descendants()
        .match_predicate(move |e| e.accessible_label().as_deref() == Some(text.as_str()))
        .find_first()
        .is_some()
}

fn missing(s: &Screen, texts: &[&str]) -> Vec<String> {
    let gone = texts.iter().filter(|text| !reads(s, text));
    gone.map(|text| text.to_string()).collect()
}

/// The tooltip that shows once the pointer has come to rest on an element.
fn tooltip(s: &Screen, on: &ElementHandle) -> String {
    tooltip_at(s, Screen::middle_of(on))
}

fn tooltip_at(s: &Screen, at: LogicalPosition) -> String {
    s.mouse_move(LogicalPosition::new(700.0, 400.0));
    s.mouse_move(at);
    for _ in 0..40 {
        tick();
    }
    let shown = s.all("tooltip").into_iter().next();
    let text = shown.and_then(|t| t.accessible_label()).unwrap_or_default();
    s.mouse_move(LogicalPosition::new(700.0, 400.0));
    text.to_string()
}

/// The labels of the rows the next menu is asked to show, submenus opened out.
fn menu_rows(s: &Screen) -> Rc<RefCell<Vec<String>>> {
    fn labels(rows: &[MenuRowView], out: &mut Vec<String>) {
        for row in rows {
            match row {
                MenuRowView::Item { label, .. } => out.push(label.clone()),
                MenuRowView::Separator => out.push("-".into()),
                MenuRowView::Submenu { label, rows } => {
                    out.push(label.clone());
                    labels(rows, out);
                }
            }
        }
    }
    let seen = Rc::new(RefCell::new(Vec::new()));
    let shown = seen.clone();
    s.rt.bridge().set_menu_host(move |menu, _| {
        let mut rows = Vec::new();
        labels(&menu.rows, &mut rows);
        *shown.borrow_mut() = rows;
        None
    });
    seen
}

#[test]
fn every_tooltip_and_accessible_name_of_the_spec_is_on_its_element() {
    let s = desk();
    s.press(&[Held::Ctrl], Vk::letter(b'T'), "t");
    s.serve_opens(listing);

    // (accessible-id, tooltip, accessible name); spec 05 `### 툴팁과 접근성 이름`, with the
    // tree toggle on the activity bar and the favorites panel's icon as mockup d1 has them.
    #[rustfmt::skip]
    const CASES: &[(&str, &str, &str)] = &[
        ("activity-tree",      "폴더 트리 접기",              "폴더 트리 접기"),
        ("pin-current",        "현재 폴더를 즐겨찾기에 추가", "현재 폴더를 즐겨찾기에 추가"),
        ("activity-settings",  "설정",                        "설정"),
        ("activity-favorites", "즐겨찾기",                    "즐겨찾기"),
        ("caption-minimize",   "",                            ""),
        ("caption-maximize",   "",                            ""),
        ("caption-close",      "",                            ""),
        ("collapse-tree",      "펼친 폴더를 모두 접습니다.",  "폴더 노드 모두 접기"),
        ("nav-back",           "뒤로 (Alt+←)",                "뒤로 (Alt+←)"),
        ("nav-forward",        "앞으로 (Alt+→)",              "앞으로 (Alt+→)"),
        ("nav-up",             "상위 폴더 (Alt+↑)",           "상위 폴더 (Alt+↑)"),
        ("nav-refresh",        "새로 고침 (F5)",              "새로 고침 (F5)"),
        ("tool-editor",        "VS Code 로 열기",             "VS Code 로 열기"),
        ("tool-terminal",      "터미널로 열기",               "터미널로 열기"),
        ("view-details",       "자세히 (Ctrl+Shift+1)",       "자세히 (Ctrl+Shift+1)"),
        ("view-list",          "목록 (Ctrl+Shift+2)",         "목록 (Ctrl+Shift+2)"),
        ("view-tiles",         "타일 (Ctrl+Shift+3)",         "타일 (Ctrl+Shift+3)"),
        ("view-large",         "큰 아이콘 (Ctrl+Shift+4)",    "큰 아이콘 (Ctrl+Shift+4)"),
        ("tool-group",         "분류 방법",                   "분류 방법"),
        ("tool-known",         "알려진 폴더",                 "알려진 폴더"),
        ("tab-close",          "탭 닫기 (Ctrl+W)",            "탭 닫기"),
        ("new-tab",            "새 탭 (Ctrl+T)",              "새 탭"),
        // The tab: its full path, and its title for a name.
        ("tab",                "D:\\측정\\로그\\2026-11",     "2026-11"),
    ];
    let mut wrong = Vec::new();
    for &(id, tip, name) in CASES {
        let Some(element) = s.all(id).into_iter().next() else {
            wrong.push(format!("{id}: not on screen"));
            continue;
        };
        let named = element.accessible_label().unwrap_or_default();
        if named != name {
            wrong.push(format!("{id}: named {named:?}, not {name:?}"));
        }
        // A disabled button shows no tooltip; its name carries the same text.
        let enabled = element.accessible_enabled() != Some(false);
        let shown = tooltip(&s, &element);
        if enabled && shown != tip {
            wrong.push(format!("{id}: tooltip {shown:?}, not {tip:?}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");

    assert_eq!(s.label("split-presets"), "분할");
    let group = s.by_id("split-presets").absolute_position();
    let rim = LogicalPosition::new(group.x + 1.0, group.y + 1.0);
    assert_eq!(tooltip_at(&s, rim), "분할");
    assert_eq!(
        s.labels("split-preset"),
        ["1분할", "2분할", "3분할", "4분할"]
    );
    assert_eq!(tooltip(&s, &s.all("split-preset")[2]), "3분할");
    assert_eq!(s.labels("tree-node")[2], "로컬 디스크 (C:)");

    s.click("activity-tree");
    assert_eq!(s.label("activity-tree"), "폴더 트리 펴기");
    assert_eq!(tooltip(&s, &s.by_id("activity-tree")), "폴더 트리 펴기");
}

#[test]
fn the_more_button_appears_with_its_name_once_a_group_folds() {
    let s = work();
    assert!(s.all("tool-more").is_empty());
    s.ui.window().set_size(LogicalSize::new(600.0, 600.0));
    tick();
    tick();
    assert_eq!(s.label("tool-more"), "더 보기");
    assert_eq!(tooltip(&s, &s.by_id("tool-more")), "더 보기");

    let rows = menu_rows(&s);
    s.click("tool-more");
    assert_eq!(
        *rows.borrow(),
        [
            "VS Code 로 열기",
            "터미널로 열기",
            "보기 모드",
            "자세히",
            "목록",
            "타일",
            "큰 아이콘",
            "분류 방법",
            "없음",
            "이름",
            "크기",
            "유형",
            "수정한 날짜"
        ]
    );
}

#[test]
fn the_fixed_texts_of_the_window_are_all_there() {
    let s = desk();
    // Spec 05 `### 화면 글자`: title bar, tree, column headers.
    let gone = missing(
        &s,
        &[
            "flex-dir",
            "폴더",
            "모두 접기",
            "이름",
            "크기",
            "유형",
            "수정한 날짜",
        ],
    );
    assert!(gone.is_empty(), "{gone:?}");
    assert_eq!(s.label("status-view"), "자세히");

    s.submit_address("C:\\empty");
    s.serve_opens(listing);
    assert!(reads(&s, "이 폴더는 비어 있습니다."));
    let text = s.one_in(0, "empty-text");
    let area = s.items();
    assert_eq!(
        text.absolute_position().y - area.absolute_position().y + 4.0,
        120.0,
        "120 below the top of the list"
    );
}

#[test]
fn the_menus_carry_the_rows_of_the_spec() {
    let s = desk();
    let rows = menu_rows(&s);

    s.right_click(&s.all("tree-node")[2]);
    assert_eq!(*rows.borrow(), ["즐겨찾기에 추가"]);
    rows.borrow_mut().clear();
    s.right_click(&s.all("tree-node")[0]);
    assert!(rows.borrow().is_empty(), "the favorites group has no menu");
    s.right_click(&s.all("tree-node")[1]);
    assert!(rows.borrow().is_empty(), "nor has `내 PC`");

    s.click_in(0, "tool-group");
    assert_eq!(
        *rows.borrow(),
        ["없음", "이름", "크기", "유형", "수정한 날짜"]
    );

    s.all("split-preset")[1].mock_single_click(LEFT);
    tick();
    s.serve_opens(listing);
    s.right_click(&s.within(0, "tab")[0]);
    assert_eq!(
        *rows.borrow(),
        [
            "닫기",
            "다른 탭 모두 닫기",
            "오른쪽 탭 닫기",
            "-",
            "복제",
            "탭 고정",
            "이름 바꾸기",
            "-",
            "다른 페인으로 보내기",
            "-",
            "여기서 분할",
            "이 페인 닫기"
        ]
    );

    s.all("split-preset")[3].mock_single_click(LEFT);
    tick();
    s.serve_opens(listing);
    s.rt.bridge().set_menu_host(|_, _| Some(Command::TogglePin));
    s.right_click(&s.within(0, "tab")[0]);
    let rows = menu_rows(&s);
    s.right_click(&s.within(0, "tab")[0]);
    let pinned = rows.borrow().clone();
    assert!(pinned.contains(&"탭 고정 해제".to_string()), "{pinned:?}");
    assert!(!pinned.contains(&"여기서 분할".to_string()), "{pinned:?}");
    assert!(pinned.contains(&"이 페인 닫기".to_string()));
}

#[test]
fn the_settings_panel_reads_every_string_of_the_spec() {
    let s = work();
    // High enough for the whole panel: what is scrolled out of sight is not looked for.
    s.resize(1000.0, 800.0);
    s.click("activity-settings");
    let version = format!("버전 {}", env!("CARGO_PKG_VERSION"));
    let gone = missing(
        &s,
        &[
            "설정",
            "정보",
            &version,
            "업데이트 확인",
            "상태 폴더 열기",
            "테마",
            "시스템 설정 사용",
            "라이트",
            "다크",
            "시작 폴더",
            "마지막에 보던 폴더",
            "정해 둔 폴더",
            "현재 폴더로",
            "터미널",
            "[>_] 버튼이 현재 폴더에서 여는 프로그램입니다.",
            "인자의 {path} 가 현재 폴더 경로로 바뀝니다. 예: start --cwd \"{path}\"",
            "실행해 보기",
            "상태 폴더에서 열어 봅니다.",
            "숨김·시스템 파일 보기",
            "켜면 $Recycle.Bin · System Volume Information · desktop.ini 처럼 평소 감춰진 것이 목록과 트리에 함께 나옵니다.",
            "닫기",
            "C:\\state",
        ],
    );
    assert!(gone.is_empty(), "{gone:?}");
    assert!(
        !reads(&s, "숨김 파일"),
        "the last section has no title, only the line above it"
    );
    assert_eq!(s.label("settings-close"), "닫기");
    assert_eq!(
        s.by_id("settings-close").absolute_position().y,
        s.by_id("settings").absolute_position().y + 14.0
    );

    // The window's keys are still the window's while the panel is open, and no key closes it.
    s.press(&[], Vk::ESCAPE, Key::Escape);
    assert!(s.ui.get_settings_open());
}

#[test]
fn the_notice_bars_read_as_the_spec_says() {
    let s = work();
    s.click("activity-settings");
    let check = s
        .all("setting-button")
        .into_iter()
        .find(|b| b.accessible_label().as_deref() == Some("업데이트 확인"))
        .expect("the update button");
    check.mock_single_click(LEFT);
    tick();
    assert!(reads(&s, "확인 중\u{2026}"));
    let (asked, _) = s.take_job(|j| matches!(j, Job::UpdateCheck));
    s.reply(asked, Reply::Text(Some("1.0.1".into())));
    let (fetched, _) = s.take_job(|j| matches!(j, Job::UpdateDownload(_)));
    s.reply(fetched, Reply::End(Ok(())));
    s.click("settings-close");

    let gone = missing(
        &s,
        &[
            "새 버전 ",
            "1.0.1",
            " 이 준비됐습니다.",
            "지금 설치",
            "나중에",
        ],
    );
    assert!(gone.is_empty(), "{gone:?}");
}

/// Spec 07 §2.1, §3.3, §5.3: the regex toggle and a refused regex say so on hover, and a
/// results row tells its full folder over the location column.
#[test]
fn the_search_box_and_the_results_carry_their_tooltips() {
    let s = work();
    assert_eq!(tooltip(&s, &s.by_id("search-regex")), "정규식 (꺼짐)");
    s.click("search-regex");
    assert_eq!(tooltip(&s, &s.by_id("search-regex")), "정규식 (켜짐)");

    s.press(&[Held::Ctrl], Vk::letter(b'F'), "f");
    s.type_text("(a");
    s.press(&[], Vk::RETURN, Key::Return);
    for _ in 0..40 {
        tick();
    }
    let shown = s.all("tooltip").into_iter().next();
    assert_eq!(
        shown.and_then(|t| t.accessible_label()).as_deref(),
        Some("정규식 오류: unclosed group"),
        "the reason shows under the box while it is edited"
    );

    s.click("search-regex");
    s.press(&[Held::Ctrl], Vk::letter(b'F'), "f");
    s.type_text("a");
    s.press(&[], Vk::RETURN, Key::Return);
    let (key, _) = s.take_job(|j| matches!(j, Job::Search { .. }));
    s.reply(
        key,
        Reply::Found {
            rows: vec![flexdir_core::testing::below("deep\\a.txt", 1)],
            counts: flexdir_core::search::Counts {
                found: 1,
                folders: 2,
                skipped: 0,
            },
        },
    );
    let row = s.row("a.txt");
    let columns = s.pane().columns;
    let at = LogicalPosition::new(
        row.absolute_position().x + columns.name + columns.location / 2.0,
        row.absolute_position().y + row.size().height / 2.0,
    );
    assert_eq!(tooltip_at(&s, at), "C:\\work\\deep");
}
