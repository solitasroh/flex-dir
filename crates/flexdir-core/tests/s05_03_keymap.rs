//! Spec 05 `## 키보드 맵` (3rd `##` heading), 03 §9.2, 04 §13.1: (zone, virtual key,
//! modifiers) -> command, the routing order, and the table's own consistency.
use flexdir_core::command::{
    handles, route, spec, tooltip, Chord, Command, Extend, Mods, ModsMatch, Vk, Zone, EDITORS,
    KEYMAP,
};
use flexdir_core::sort::SortKey;
use flexdir_core::viewmode::{Move, ViewMode};

use Command as C;
use Zone::{Address, FavoriteEditor, List, RenameEditor, Settings, TabTitleEditor, Tree, Window};

const NO: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: false,
};
const CTRL: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: false,
};
const SHIFT: Mods = Mods {
    ctrl: false,
    shift: true,
    alt: false,
};
const ALT: Mods = Mods {
    ctrl: false,
    shift: false,
    alt: true,
};
const CTRL_SHIFT: Mods = Mods {
    ctrl: true,
    shift: true,
    alt: false,
};
const CTRL_ALT: Mods = Mods {
    ctrl: true,
    shift: false,
    alt: true,
};
const CTRL_SHIFT_ALT: Mods = Mods {
    ctrl: true,
    shift: true,
    alt: true,
};

const fn key(c: u8) -> Vk {
    Vk::letter(c)
}

const fn mv(m: Move, e: Extend) -> Command {
    Command::MoveFocus(m, e)
}

/// (focus zone, focus inside a pane, modifiers, key, command)
type Row = (Zone, bool, Mods, Vk, Option<Command>);

/// One row per row of the spec tables, in their order.
#[rustfmt::skip]
const SPEC_ROWS: &[Row] = &[
    // 창 전역 (from the list, where window keys are most often pressed)
    (List, true, ALT, Vk::LEFT, Some(C::GoBack)),
    (List, true, ALT, Vk::RIGHT, Some(C::GoForward)),
    (List, true, ALT, Vk::UP, Some(C::GoUp)),
    (List, true, NO, Vk::f(5), Some(C::Refresh)),
    (List, true, CTRL, key(b'C'), Some(C::Copy)),
    (List, true, CTRL, key(b'X'), Some(C::Cut)),
    (List, true, CTRL, key(b'V'), Some(C::Paste)),
    (List, true, NO, Vk::DELETE, Some(C::Delete)),
    (List, true, NO, Vk::f(2), Some(C::BeginRename)),
    (List, true, CTRL_SHIFT, key(b'N'), Some(C::NewFolder)),
    (List, true, NO, Vk::TAB, Some(C::NextPane)),
    (List, true, NO, Vk::f(6), Some(C::NextPane)),
    (List, true, CTRL_ALT, key(b'C'), Some(C::CopyToOther)),
    (List, true, CTRL_ALT, key(b'M'), Some(C::MoveToOther)),
    (List, true, CTRL_ALT, key(b'O'), Some(C::OpenOther)),
    (List, true, CTRL, key(b'T'), Some(C::NewTab)),
    (List, true, CTRL, key(b'W'), Some(C::CloseTab)),
    (List, true, CTRL, Vk::TAB, Some(C::NextTab)),
    (List, true, CTRL, Vk::NEXT, Some(C::NextTab)),
    (List, true, CTRL_SHIFT, Vk::TAB, Some(C::PrevTab)),
    (List, true, CTRL, Vk::PRIOR, Some(C::PrevTab)),
    (List, true, CTRL_SHIFT, key(b'T'), Some(C::ReopenTab)),
    (List, true, CTRL, Vk::digit(1), Some(C::SortBy(SortKey::Name))),
    (List, true, CTRL, Vk::digit(2), Some(C::SortBy(SortKey::Size))),
    (List, true, CTRL, Vk::digit(3), Some(C::SortBy(SortKey::Type))),
    (List, true, CTRL, Vk::digit(4), Some(C::SortBy(SortKey::Modified))),
    (List, true, CTRL_SHIFT, Vk::digit(1), Some(C::ViewAs(ViewMode::Details))),
    (List, true, CTRL_SHIFT, Vk::digit(2), Some(C::ViewAs(ViewMode::List))),
    (List, true, CTRL_SHIFT, Vk::digit(3), Some(C::ViewAs(ViewMode::Tiles))),
    (List, true, CTRL_SHIFT, Vk::digit(4), Some(C::ViewAs(ViewMode::LargeIcons))),
    // 페인 안
    (List, true, CTRL, key(b'L'), Some(C::EditAddress)),
    (List, true, ALT, key(b'D'), Some(C::EditAddress)),
    (Address, true, CTRL, key(b'L'), Some(C::EditAddress)),
    (Address, true, ALT, key(b'D'), Some(C::EditAddress)),
    // 목록
    (List, true, NO, Vk::UP, Some(mv(Move::Up, Extend::Move))),
    (List, true, NO, Vk::DOWN, Some(mv(Move::Down, Extend::Move))),
    (List, true, NO, Vk::LEFT, Some(mv(Move::Left, Extend::Move))),
    (List, true, NO, Vk::RIGHT, Some(mv(Move::Right, Extend::Move))),
    (List, true, NO, Vk::HOME, Some(mv(Move::Home, Extend::Move))),
    (List, true, NO, Vk::END, Some(mv(Move::End, Extend::Move))),
    (List, true, NO, Vk::PRIOR, Some(mv(Move::PageUp, Extend::Move))),
    (List, true, NO, Vk::NEXT, Some(mv(Move::PageDown, Extend::Move))),
    (List, true, SHIFT, Vk::UP, Some(mv(Move::Up, Extend::Range))),
    (List, true, SHIFT, Vk::DOWN, Some(mv(Move::Down, Extend::Range))),
    (List, true, SHIFT, Vk::LEFT, Some(mv(Move::Left, Extend::Range))),
    (List, true, SHIFT, Vk::RIGHT, Some(mv(Move::Right, Extend::Range))),
    (List, true, SHIFT, Vk::HOME, Some(mv(Move::Home, Extend::Range))),
    (List, true, SHIFT, Vk::END, Some(mv(Move::End, Extend::Range))),
    (List, true, SHIFT, Vk::PRIOR, Some(mv(Move::PageUp, Extend::Range))),
    (List, true, SHIFT, Vk::NEXT, Some(mv(Move::PageDown, Extend::Range))),
    (List, true, CTRL, Vk::UP, Some(mv(Move::Up, Extend::FocusOnly))),
    (List, true, CTRL, Vk::DOWN, Some(mv(Move::Down, Extend::FocusOnly))),
    (List, true, CTRL, Vk::LEFT, Some(mv(Move::Left, Extend::FocusOnly))),
    (List, true, CTRL, Vk::RIGHT, Some(mv(Move::Right, Extend::FocusOnly))),
    (List, true, CTRL, Vk::SPACE, Some(C::ToggleFocused)),
    (List, true, NO, Vk::RETURN, Some(C::OpenFocused)),
    (List, true, CTRL, key(b'A'), Some(C::SelectAll)),
    // 주소 상자 (Enter comes from the box as the submit input)
    (Address, true, NO, Vk::ESCAPE, Some(C::EndAddressEdit)),
    // 이름 편집기: Enter commits through the box, Esc cancels, the swallow list stays
    (RenameEditor, true, NO, Vk::RETURN, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::ESCAPE, Some(C::CancelRename)),
    (TabTitleEditor, false, NO, Vk::ESCAPE, Some(C::CancelTitleEdit)),
    (FavoriteEditor, false, NO, Vk::ESCAPE, Some(C::FavCancelRename)),
    (RenameEditor, true, NO, Vk::UP, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::DOWN, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::LEFT, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::RIGHT, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::HOME, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::END, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::PRIOR, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::NEXT, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::TAB, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::DELETE, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::BACK, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::f(2), Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::f(5), Some(C::Swallow)),
    (RenameEditor, true, CTRL, Vk::SPACE, Some(C::Swallow)),
    (RenameEditor, true, NO, Vk::SPACE, None),
    (RenameEditor, true, NO, key(b'A'), None),
    (RenameEditor, true, SHIFT, Vk::digit(1), None),
];

/// Rows the spec states in prose or the code implies, one comment each.
#[rustfmt::skip]
const DERIVED_ROWS: &[Row] = &[
    // modifiers match exactly: Ctrl+Shift+L is not Ctrl+L, bare L and D are type-ahead
    (List, true, CTRL_SHIFT, key(b'L'), None),
    (List, true, NO, key(b'L'), None),
    (List, true, NO, key(b'D'), None),
    (List, true, CTRL_SHIFT, key(b'A'), None),
    // Shift+Tab is unbound: the framework's focus move
    (List, true, SHIFT, Vk::TAB, None),
    // Ctrl+Home/End have no list row; Ctrl+PageUp/Down fall through to the window's tab keys
    (List, true, CTRL, Vk::HOME, None),
    (List, true, CTRL, Vk::END, None),
    (List, true, CTRL, Vk::NEXT, Some(C::NextTab)),
    // a split has no shortcut (Ctrl+1~4 sort, Ctrl+Shift+1~4 view)
    (List, true, CTRL_SHIFT_ALT, Vk::digit(1), None),
    // the pane keys need focus inside a pane: tree, title bar and tab title editor get nothing
    (Tree, false, CTRL, key(b'L'), None),
    (Window, false, ALT, key(b'D'), None),
    (TabTitleEditor, false, CTRL, key(b'L'), None),
    // window keys reach the tree and the settings panel (05 uncertain 8: they act behind it)
    (Tree, false, CTRL, key(b'W'), Some(C::CloseTab)),
    (Settings, false, NO, Vk::DELETE, Some(C::Delete)),
    (Settings, false, NO, Vk::ESCAPE, None),
    // the editors swallow a listed key whatever is held with it (RenameEditor.cs:97-111),
    // except with Alt alone: WPF reports that key as the system key, which is not in the
    // editor's list (RenameEditor.cs:219-239), so the window's own row takes it
    (RenameEditor, true, ALT, Vk::LEFT, Some(C::GoBack)),
    (TabTitleEditor, false, ALT, Vk::RIGHT, Some(C::GoForward)),
    (FavoriteEditor, false, ALT, Vk::UP, Some(C::GoUp)),
    (RenameEditor, true, ALT, Vk::DOWN, None),
    (RenameEditor, true, ALT, Vk::DELETE, None),
    (RenameEditor, true, ALT, Vk::ESCAPE, None),
    (RenameEditor, true, CTRL_ALT, Vk::LEFT, Some(C::Swallow)),
    (RenameEditor, true, SHIFT, Vk::RETURN, Some(C::Swallow)),
    (RenameEditor, true, CTRL_SHIFT, Vk::SPACE, Some(C::Swallow)),
    (FavoriteEditor, false, NO, Vk::DELETE, Some(C::Swallow)),
    (TabTitleEditor, false, NO, Vk::TAB, Some(C::Swallow)),
    // B-1: what an editor does not swallow goes on to the pane and the window
    (RenameEditor, true, CTRL, key(b'L'), Some(C::EditAddress)),
    (RenameEditor, true, ALT, key(b'D'), Some(C::EditAddress)),
    (RenameEditor, true, CTRL, key(b'W'), Some(C::CloseTab)),
    (RenameEditor, true, NO, Vk::f(6), Some(C::NextPane)),
    (RenameEditor, true, CTRL_SHIFT, key(b'N'), Some(C::NewFolder)),
    (FavoriteEditor, false, CTRL, key(b'T'), Some(C::NewTab)),
    // the address box takes the window keys it does not consume itself
    (Address, true, NO, Vk::f(2), Some(C::BeginRename)),
    (Address, true, NO, Vk::TAB, Some(C::NextPane)),
];

#[test]
fn s05_03_every_spec_row_routes() {
    for &(zone, in_pane, mods, vk, expected) in SPEC_ROWS.iter().chain(DERIVED_ROWS) {
        let chord = Chord { vk, mods };
        assert_eq!(
            route(zone, in_pane, chord),
            expected,
            "{zone:?} in_pane={in_pane} {mods:?} {vk:?}"
        );
    }
}

fn overlaps(a: ModsMatch, b: ModsMatch) -> bool {
    match (a, b) {
        (ModsMatch::Exactly(x), ModsMatch::Exactly(y)) => x == y,
        (ModsMatch::Exactly(m), ModsMatch::WithCtrl)
        | (ModsMatch::WithCtrl, ModsMatch::Exactly(m)) => m.ctrl,
        _ => true,
    }
}

#[test]
fn s05_03_no_two_rows_share_a_key() {
    for (i, a) in KEYMAP.iter().enumerate() {
        for b in &KEYMAP[i + 1..] {
            let same_zone = a.zones.iter().any(|z| b.zones.contains(z));
            assert!(
                !(same_zone && a.key == b.key && overlaps(a.mods, b.mods)),
                "{:?} and {:?} both take {:?} {:?}/{:?} in {:?}",
                a.cmd,
                b.cmd,
                a.key,
                a.mods,
                b.mods,
                a.zones
            );
        }
    }
}

/// Every row's command has a spec (the exhaustive `spec()` match is the compile-time half).
#[test]
fn s05_03_every_bound_command_has_a_spec() {
    for row in KEYMAP {
        assert!(
            row.cmd == C::Swallow || !spec(row.cmd).label.is_empty(),
            "{:?}",
            row.cmd
        );
    }
}

/// Type-ahead is a printable character the map does not take, in the list only.
#[test]
fn s05_03_type_ahead_takes_printable_characters_in_the_list() {
    #[rustfmt::skip]
    const CASES: &[(Zone, Mods, Vk, Option<char>, bool)] = &[
        (List, NO, key(b'B'), Some('b'), true),
        (List, NO, Vk::SPACE, Some(' '), true),
        (List, NO, key(b'A'), Some('한'), true),
        (List, NO, Vk::RETURN, Some('\r'), true), // taken as OpenFocused, not as a character
        (List, NO, Vk::TAB, Some('\t'), true),    // taken as NextPane
        (List, NO, Vk::BACK, Some('\u{8}'), false),
        (List, NO, Vk::ESCAPE, Some('\u{1b}'), true), // StopSearch, spec 07 §5.6
        (Address, NO, key(b'B'), Some('b'), false),
        (RenameEditor, NO, key(b'B'), Some('b'), false),
        (List, CTRL, key(b'A'), Some('\u{1}'), true), // SelectAll
        (List, CTRL, key(b'B'), Some('\u{2}'), false),
    ];
    for &(zone, mods, vk, text, taken) in CASES {
        assert_eq!(
            handles(zone, true, Chord { vk, mods }, text),
            taken,
            "{zone:?} {mods:?} {vk:?} {text:?}"
        );
    }
}

#[test]
fn s05_03_editors_share_one_swallow_list() {
    for &zone in EDITORS {
        for vk in [Vk::UP, Vk::DELETE, Vk::f(2), Vk::f(5), Vk::BACK] {
            let chord = Chord { vk, mods: NO };
            assert_eq!(
                route(zone, zone == RenameEditor, chord),
                Some(C::Swallow),
                "{zone:?} {vk:?}"
            );
        }
    }
}

/// Spec 05 `### 툴팁과 접근성 이름`: the shortcut in a tooltip comes from the key map.
#[test]
fn s05_02_tooltips_name_their_shortcut() {
    #[rustfmt::skip]
    const CASES: &[(Command, &str)] = &[
        (C::GoBack, "뒤로 (Alt+←)"),
        (C::GoForward, "앞으로 (Alt+→)"),
        (C::GoUp, "상위 폴더 (Alt+↑)"),
        (C::Refresh, "새로 고침 (F5)"),
        (C::OpenInEditor, "VS Code 로 열기"),
        (C::OpenInTerminal, "터미널로 열기"),
        (C::ViewAs(ViewMode::Details), "자세히 (Ctrl+Shift+1)"),
        (C::ViewAs(ViewMode::List), "목록 (Ctrl+Shift+2)"),
        (C::ViewAs(ViewMode::Tiles), "타일 (Ctrl+Shift+3)"),
        (C::ViewAs(ViewMode::LargeIcons), "큰 아이콘 (Ctrl+Shift+4)"),
        (C::CloseTab, "탭 닫기 (Ctrl+W)"),
        (C::NewTab, "새 탭 (Ctrl+T)"),
        (C::OpenSettings, "설정"),
        (C::PinCurrentFolder, "현재 폴더를 즐겨찾기에 추가"),
        (C::CollapseTree, "펼친 폴더를 모두 접습니다."),
        (C::Minimize, ""),
        (C::ToggleMaximize, ""),
        (C::CloseWindow, ""),
        // derived: the first of two rows names the shortcut
        (C::NextTab, "다음 탭 (Ctrl+Tab)"),
        (C::NextPane, "페인 전환 (Tab)"),
        // derived: a pane row counts, a list row does not
        (C::EditAddress, "주소 편집 (Ctrl+L)"),
        (C::SelectAll, "모두 선택"),
    ];
    for &(cmd, text) in CASES {
        assert_eq!(tooltip(cmd), text, "{cmd:?}");
    }
}
