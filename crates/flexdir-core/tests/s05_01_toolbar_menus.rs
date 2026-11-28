//! Spec 05 `## 기능 요소 목록` (1st `##` heading) 1, 3-1, 3-2 and 8: which command each
//! toolbar, title-bar and menu element runs, its tooltip and state; 툴바 접기 over the real
//! toolbar.
use flexdir_core::command::{Command, Icon, MenuId};
use flexdir_core::effect::UiAction;
use flexdir_core::msg::{Input, Target};
use flexdir_core::sort::SortKey;
use flexdir_core::testing::{file, Harness};
use flexdir_core::view::{ButtonAction, ButtonView, MenuRowView, ToolItemView};
use flexdir_core::viewmode::ViewMode;

use Command as C;

/// The toolbar as drawn: one short code per item, `|` for a separator, a dropdown by menu.
fn toolbar(h: &Harness) -> Vec<String> {
    let view = h.view();
    let pane = view
        .panes
        .into_iter()
        .find(|p| p.active)
        .expect("active pane");
    pane.toolbar
        .into_iter()
        .map(|item| match item {
            ToolItemView::Separator => "|".to_string(),
            ToolItemView::Button {
                button,
                align_right,
            } => {
                let side = if align_right { ">" } else { "" };
                match button.action {
                    ButtonAction::Run(cmd) => format!("{side}{cmd:?}"),
                    ButtonAction::Open(menu) => format!("{side}menu:{menu:?}"),
                }
            }
        })
        .collect()
}

fn buttons(h: &Harness) -> Vec<ButtonView> {
    let view = h.view();
    let pane = view
        .panes
        .into_iter()
        .find(|p| p.active)
        .expect("active pane");
    pane.toolbar
        .into_iter()
        .filter_map(|item| match item {
            ToolItemView::Button { button, .. } => Some(button),
            ToolItemView::Separator => None,
        })
        .collect()
}

/// 3-2 table: order, commands, icons and tooltips.
#[test]
fn s05_01_3_2_toolbar_items() {
    let h = Harness::new();
    assert_eq!(
        toolbar(&h),
        [
            "GoBack",
            "GoForward",
            "GoUp",
            "|",
            "Refresh",
            "|",
            "OpenInEditor",
            "OpenInTerminal",
            "|",
            "ViewAs(Details)",
            "ViewAs(List)",
            "ViewAs(Tiles)",
            "ViewAs(LargeIcons)",
            "|",
            "menu:GroupBy",
            ">menu:KnownFolders",
        ]
    );
    #[rustfmt::skip]
    let expected: &[(Icon, &str)] = &[
        (Icon::Glyph('\u{E72B}'), "뒤로 (Alt+←)"),
        (Icon::Glyph('\u{E72A}'), "앞으로 (Alt+→)"),
        (Icon::Glyph('\u{E74A}'), "상위 폴더 (Alt+↑)"),
        (Icon::Glyph('\u{E72C}'), "새로 고침 (F5)"),
        (Icon::Path(""), "VS Code 로 열기"),
        (Icon::Path(""), "터미널로 열기"),
        (Icon::Glyph('\u{E8A4}'), "자세히 (Ctrl+Shift+1)"),
        (Icon::Glyph('\u{E8FD}'), "목록 (Ctrl+Shift+2)"),
        (Icon::Glyph('\u{E8A9}'), "타일 (Ctrl+Shift+3)"),
        (Icon::Glyph('\u{E15B}'), "큰 아이콘 (Ctrl+Shift+4)"),
        (Icon::Glyph('\u{E8EC}'), "분류 방법"),
        (Icon::Glyph('\u{E8B7}'), "알려진 폴더"),
    ];
    for (b, (icon, tooltip)) in buttons(&h).iter().zip(expected) {
        match (b.icon, icon) {
            (Icon::Path(p), Icon::Path(_)) => assert!(!p.is_empty(), "{tooltip}"),
            (got, want) => assert_eq!(got, *want, "{tooltip}"),
        }
        assert_eq!(b.tooltip, *tooltip);
    }
}

/// 3-2: the current view's button is marked; the group dropdown works in Details only.
#[test]
fn s05_01_3_2_view_buttons_and_the_group_dropdown() {
    let mut h = Harness::new();
    let checked = |h: &Harness| -> Vec<String> {
        buttons(h)
            .into_iter()
            .filter(|b| b.checked)
            .map(|b| format!("{:?}", b.action))
            .collect()
    };
    let group = |h: &Harness| {
        buttons(h)
            .into_iter()
            .find(|b| b.action == ButtonAction::Open(MenuId::GroupBy))
            .expect("group dropdown")
            .enabled
    };
    assert_eq!(checked(&h), ["Run(ViewAs(Details))"]);
    assert!(group(&h));
    h.command(C::ViewAs(ViewMode::Tiles), Target::Active);
    assert_eq!(checked(&h), ["Run(ViewAs(Tiles))"]);
    assert!(!group(&h));
}

/// 툴바 접기, the real toolbar at the spec's widths: 420 fits all, then external tools, then
/// group, then view modes go; navigation, refresh and known folders never do. `···` shows
/// once anything folded.
#[test]
fn s05_01_toolbar_folds_at_the_spec_widths() {
    #[rustfmt::skip]
    const CASES: &[(f32, &[u8])] = &[
        (500.0, &[]),
        (420.0, &[]),
        (400.0, &[1]),
        (379.0, &[1]),
        (378.0, &[1, 2]),
        (360.0, &[1, 2]),
        (338.0, &[1, 2]),
        (337.0, &[1, 2, 3]),
        (300.0, &[1, 2, 3]),
        (100.0, &[1, 2, 3]),
    ];
    for &(width, folded) in CASES {
        let mut h = Harness::new();
        let pane = h.view().panes[0].id;
        h.input(Input::ToolbarWidth { pane, width });
        let view = h.view();
        assert_eq!(view.panes[0].toolbar_folded, folded, "width {width}");
        let items = toolbar(&h);
        for always in [
            "GoBack",
            "GoForward",
            "GoUp",
            "Refresh",
            ">menu:KnownFolders",
        ] {
            assert!(items.contains(&always.to_string()), "{always} at {width}");
        }
        assert_eq!(
            items.last().map(String::as_str) == Some(">menu:More"),
            !folded.is_empty(),
            "width {width}"
        );
        assert_eq!(
            items.contains(&"OpenInEditor".to_string()),
            !folded.contains(&1)
        );
        assert_eq!(
            items.contains(&"menu:GroupBy".to_string()),
            !folded.contains(&2)
        );
        assert_eq!(
            items.contains(&"ViewAs(Tiles)".to_string()),
            !folded.contains(&3)
        );
    }
}

fn opened_menu(h: &mut Harness, menu: MenuId, target: Target) -> Vec<MenuRowView> {
    h.take_effects();
    h.input(Input::OpenMenu {
        menu,
        target,
        at: (100, 200),
    });
    let fx = h.take_effects();
    let shown = fx.ui();
    match shown.as_slice() {
        [UiAction::ShowMenu { menu: m, at }] => {
            assert_eq!(*at, (100, 200));
            assert_eq!(m.id, menu);
            assert_eq!(m.target, target);
            m.rows.clone()
        }
        _ => panic!("one menu shows"),
    }
}

/// Rows as text: label, `*` when checked, `-` when greyed; `---` a separator; a submenu as
/// `label>[rows]`.
fn text(rows: &[MenuRowView]) -> Vec<String> {
    rows.iter()
        .map(|r| match r {
            MenuRowView::Item {
                label,
                checked,
                enabled,
                ..
            } => format!(
                "{label}{}{}",
                if *checked { "*" } else { "" },
                if *enabled { "" } else { "-" }
            ),
            MenuRowView::Separator => "---".to_string(),
            MenuRowView::Submenu { label, rows } => format!("{label}>{:?}", text(rows)),
        })
        .collect()
}

/// 8 분류 메뉴: 없음 and the four keys, the current one checked.
#[test]
fn s05_01_8_group_menu() {
    let mut h = Harness::new();
    h.open("C:\\w", vec![file("a", 1)]);
    let rows = opened_menu(&mut h, MenuId::GroupBy, Target::Active);
    assert_eq!(
        text(&rows),
        ["없음*", "이름", "크기", "유형", "수정한 날짜"]
    );
    h.command(C::GroupBy(Some(SortKey::Type)), Target::Active);
    h.settle();
    let rows = opened_menu(&mut h, MenuId::GroupBy, Target::Active);
    assert_eq!(
        text(&rows),
        ["없음", "이름", "크기", "유형*", "수정한 날짜"]
    );
    match &rows[3] {
        MenuRowView::Item { cmd, .. } => assert_eq!(*cmd, C::GroupBy(Some(SortKey::Type))),
        _ => panic!(),
    }
}

/// 3-2 `···`: only the rows of folded groups; the view-mode submenu has no checks and the
/// group submenu greys outside Details.
#[test]
fn s05_01_3_2_more_menu_follows_the_fold() {
    let mut h = Harness::new();
    let pane = h.view().panes[0].id;
    assert!(opened_menu(&mut h, MenuId::More, Target::Pane(pane)).is_empty());
    h.input(Input::ToolbarWidth { pane, width: 400.0 });
    assert_eq!(
        text(&opened_menu(&mut h, MenuId::More, Target::Pane(pane))),
        ["VS Code 로 열기-", "터미널로 열기-"]
    );
    h.input(Input::ToolbarWidth { pane, width: 300.0 });
    h.command(C::ViewAs(ViewMode::List), Target::Active);
    assert_eq!(
        text(&opened_menu(&mut h, MenuId::More, Target::Pane(pane))),
        [
            "VS Code 로 열기-",
            "터미널로 열기-",
            "보기 모드>[\"자세히\", \"목록\", \"타일\", \"큰 아이콘\"]",
            "분류 방법>[\"없음*-\", \"이름-\", \"크기-\", \"유형-\", \"수정한 날짜-\"]",
        ]
    );
}

/// 3-1 탭 메뉴 with one pane: `이 페인 닫기` hides, `여기서 분할` shows; the pin row says
/// what it will do.
#[test]
fn s05_01_3_1_tab_menu() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    assert_eq!(
        text(&opened_menu(&mut h, MenuId::Tab, Target::Tab(tab))),
        [
            "닫기",
            "다른 탭 모두 닫기",
            "오른쪽 탭 닫기",
            "---",
            "복제",
            "탭 고정",
            "이름 바꾸기",
            "---",
            "다른 페인으로 보내기",
            "---",
            "여기서 분할",
        ]
    );
}

/// 8 분할 메뉴 (the current count checked) and the tray menu (spec 06 §8).
#[test]
fn s05_01_8_split_and_tray_menus() {
    let mut h = Harness::new();
    assert_eq!(
        text(&opened_menu(&mut h, MenuId::Split, Target::Active)),
        ["1분할*", "2분할", "3분할", "4분할"]
    );
    assert_eq!(
        text(&opened_menu(&mut h, MenuId::Tray, Target::Active)),
        ["창 열기", "---", "완전 종료"]
    );
}

/// 1 타이틀바: tree toggle, favorite, split menu, settings; tooltips from 문자열 전체.
#[test]
fn s05_01_1_title_bar() {
    let h = Harness::new();
    let bar = h.view().title_bar;
    let got: Vec<(String, Icon, String)> = bar
        .into_iter()
        .map(|b| (format!("{:?}", b.action), b.icon, b.tooltip))
        .collect();
    assert_eq!(
        got,
        [
            (
                "Run(ToggleTree)".into(),
                Icon::Glyph('\u{E700}'),
                "폴더 트리 접기".into()
            ),
            (
                "Run(PinCurrentFolder)".into(),
                Icon::Glyph('\u{E735}'),
                "현재 폴더를 즐겨찾기에 추가".into()
            ),
            ("Open(Split)".into(), Icon::Glyph('\u{E8A9}'), "분할".into()),
            (
                "Run(OpenSettings)".into(),
                Icon::Glyph('\u{E713}'),
                "설정".into()
            ),
        ]
    );
}
