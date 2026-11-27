use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::{CloseRequestResponse, ComponentHandle, Model, ModelNotify, ModelRc, ModelTracker, VecModel};
use windows::core::{Result as WinResult, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, POINTL, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP,
    DROPEFFECT, DROPEFFECT_COPY,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    DefSubclassProc, DragQueryFileW, SetWindowSubclass, Shell_NotifyIconW, HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP,
    NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, GetCursorPos, LoadIconW,
    PostMessageW, RegisterClassW, SetForegroundWindow, TrackPopupMenuEx, IDI_APPLICATION, MF_STRING, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WINDOW_EX_STYLE, WM_APP, WM_LBUTTONDBLCLK, WM_NULL, WM_RBUTTONUP, WM_SETTINGCHANGE, WNDCLASSW,
    WS_OVERLAPPED,
};
use windows_core::implement;

slint::slint! {
    #[edition = "1.19"]
    import { Button, LineEdit, ListView, ScrollView, Palette } from "std-widgets.slint";

    export struct Slot { x: length, y: length, w: length, h: length, show: bool, name: string, sub: string }
    export struct BRow { name: string, size: string }
    export struct Glyph { label: string, path: string }
    export struct K { text: string, ctrl: bool, alt: bool, shift: bool, meta: bool }

    export component Main inherits Window {
        title: "flex-dir Slint 시제품 2";
        preferred-width: 1280px;
        preferred-height: 900px;
        background: Palette.background;

        in-out property <int> page: 0;
        in-out property <int> mode: 0;
        in property <[Slot]> slots;
        in property <length> a-content-h;
        in property <[BRow]> b-rows;
        in property <[Glyph]> glyphs;
        in property <string> line-a: "A: 아직 스크롤 통지 없음";
        in property <string> line-b: "B: -";
        in property <string> line-drop: "드롭: 탐색기에서 파일을 끌어 창 위를 지나가게 한다";
        in property <string> line-tray: "트레이: -";
        in property <string> line-keys: "키 기록: 비어 있음";

        in-out property <int> rename-row: -1;
        in-out property <bool> rename-focused: false;
        property <string> zone: addr.has-focus ? "주소칸" : root.rename-focused ? "이름편집" : list-fs.has-focus ? "목록" : "기타";

        out property <length> tree-x: tree.absolute-position.x;
        out property <length> tree-y: tree.absolute-position.y;
        out property <length> tree-w: tree.width;
        out property <length> tree-h: tree.height;
        out property <length> tabs-x: tabs.absolute-position.x;
        out property <length> tabs-y: tabs.absolute-position.y;
        out property <length> tabs-w: tabs.width;
        out property <length> tabs-h: tabs.height;
        out property <length> items-x: items.absolute-position.x;
        out property <length> items-y: items.absolute-position.y;
        out property <length> items-w: items.width;
        out property <length> items-h: items.height;
        out property <length> b-top: -lv.content-y;

        callback a-viewport(length, length, length, length);
        callback mode-picked(int);
        callback b-insert(int);
        callback b-delete();
        callback b-change();
        callback swap-glyphs();
        callback key-capture(string, K);
        callback key-at(string, string, K) -> bool;
        callback note(string);

        public function focus-list() { list-fs.focus(); }
        public function focus-addr() { addr.focus(); addr.select-all(); }
        public function cancel-rename() {
            root.rename-row = -1;
            root.rename-focused = false;
            list-fs.focus();
        }

        VerticalLayout {
            HorizontalLayout {
                tree := Rectangle {
                    width: 230px;
                    background: Palette.alternate-background;
                    VerticalLayout {
                        padding: 8px;
                        spacing: 8px;
                        Text { text: "트리 자리 (드롭 영역 1)"; font-weight: 700; }
                        Text { text: "덤: Path commands 를 런타임 문자열로"; wrap: word-wrap; }
                        HorizontalLayout {
                            spacing: 12px;
                            for g in root.glyphs: VerticalLayout {
                                Path {
                                    width: 32px;
                                    height: 32px;
                                    viewbox-width: 24;
                                    viewbox-height: 24;
                                    commands: g.path;
                                    stroke: Palette.foreground;
                                    stroke-width: 2px;
                                }
                                Text { text: g.label; }
                            }
                        }
                        Button { text: "아이콘 경로 바꾸기"; clicked => { root.swap-glyphs(); } }
                        Text {
                            text: "닫기(X)는 숨기기다. 알림 영역 아이콘 더블클릭으로 다시 연다. 우클릭 메뉴의 '완전 종료'로 끝낸다.";
                            wrap: word-wrap;
                        }
                        Rectangle { }
                    }
                }
                VerticalLayout {
                    tabs := Rectangle {
                        height: 44px;
                        background: Palette.control-background;
                        HorizontalLayout {
                            padding: 6px;
                            spacing: 6px;
                            Button { text: "A 코어 가상화"; primary: root.page == 0; clicked => { root.page = 0; } }
                            Button { text: "B ListView"; primary: root.page == 1; clicked => { root.page = 1; } }
                            Button { text: "키 흐름"; primary: root.page == 2; clicked => { root.page = 2; } }
                            Rectangle { width: 24px; }
                            if root.page == 0: HorizontalLayout {
                                spacing: 6px;
                                Button { text: "자세히"; primary: root.mode == 0; clicked => { root.mode-picked(0); } }
                                Button { text: "큰 아이콘"; primary: root.mode == 1; clicked => { root.mode-picked(1); } }
                                Button { text: "타일"; primary: root.mode == 2; clicked => { root.mode-picked(2); } }
                            }
                            if root.page == 1: HorizontalLayout {
                                spacing: 6px;
                                Button { text: "바로 위(2행 위)에 삽입"; clicked => { root.b-insert(2); } }
                                Button { text: "멀리 위(50행 위)에 삽입"; clicked => { root.b-insert(50); } }
                                Button { text: "보이는 행 삭제"; clicked => { root.b-delete(); } }
                                Button { text: "보이는 행 변경"; clicked => { root.b-change(); } }
                            }
                            Rectangle { horizontal-stretch: 1; }
                            Text { text: "탭 줄 자리 (드롭 영역 2)"; vertical-alignment: center; }
                        }
                    }
                    items := Rectangle {
                        vertical-stretch: 1;

                        Rectangle {
                            visible: root.page == 0;
                            width: parent.width;
                            height: parent.height;
                            a-sv := ScrollView {
                                width: parent.width;
                                height: parent.height;
                                content-height: root.a-content-h;
                                content-width: self.visible-width;
                                changed content-y => { root.a-viewport(-self.content-y, self.visible-width, self.visible-height, self.content-y); }
                                changed visible-width => { root.a-viewport(-self.content-y, self.visible-width, self.visible-height, self.content-y); }
                                changed visible-height => { root.a-viewport(-self.content-y, self.visible-width, self.visible-height, self.content-y); }
                                for s in root.slots: Rectangle {
                                    x: s.x;
                                    y: s.y;
                                    width: s.w;
                                    height: s.h;
                                    visible: s.show;
                                    background: root.mode == 0 ? transparent : Palette.alternate-background;
                                    border-radius: root.mode == 0 ? 0px : 4px;
                                    Rectangle {
                                        visible: root.mode != 0;
                                        x: root.mode == 1 ? (parent.width - 64px) / 2 : 8px;
                                        y: root.mode == 1 ? 10px : 8px;
                                        width: root.mode == 1 ? 64px : 40px;
                                        height: root.mode == 1 ? 64px : 40px;
                                        background: #3a7bd5;
                                        border-radius: 6px;
                                    }
                                    Text {
                                        x: root.mode == 0 ? 8px : root.mode == 2 ? 56px : 4px;
                                        y: root.mode == 1 ? 82px : root.mode == 2 ? 8px : 0px;
                                        width: root.mode == 0 ? parent.width * 0.6 : root.mode == 2 ? parent.width - 60px : parent.width - 8px;
                                        height: root.mode == 1 ? 50px : root.mode == 2 ? 20px : parent.height;
                                        text: s.name;
                                        vertical-alignment: root.mode == 1 ? top : center;
                                        horizontal-alignment: root.mode == 1 ? center : left;
                                        wrap: root.mode == 1 ? word-wrap : no-wrap;
                                        overflow: elide;
                                    }
                                    Text {
                                        visible: root.mode != 1;
                                        x: root.mode == 0 ? parent.width * 0.65 : 56px;
                                        y: root.mode == 2 ? 28px : 0px;
                                        height: root.mode == 2 ? 20px : parent.height;
                                        text: s.sub;
                                        vertical-alignment: center;
                                        color: Palette.foreground.transparentize(0.4);
                                    }
                                }
                            }
                        }

                        Rectangle {
                            visible: root.page == 1;
                            width: parent.width;
                            height: parent.height;
                            lv := ListView {
                                width: parent.width;
                                height: parent.height;
                                for r[i] in root.b-rows: Rectangle {
                                    height: 24px;
                                    background: mod(i, 2) == 0 ? transparent : Palette.alternate-background;
                                    Text { x: 8px; width: parent.width * 0.6; text: r.name; vertical-alignment: center; overflow: elide; }
                                    Text { x: parent.width * 0.65; text: r.size; vertical-alignment: center; }
                                }
                            }
                        }

                        Rectangle {
                            visible: root.page == 2;
                            width: parent.width;
                            height: parent.height;
                            outer := FocusScope {
                                focus-on-click: false;
                                focus-on-tab-navigation: false;
                                capture-key-pressed(e) => {
                                    root.key-capture(root.zone, { text: e.text, ctrl: e.modifiers.control, alt: e.modifiers.alt, shift: e.modifiers.shift, meta: e.modifiers.meta });
                                    EventResult.reject
                                }
                                key-pressed(e) => {
                                    root.key-at("창", root.zone, { text: e.text, ctrl: e.modifiers.control, alt: e.modifiers.alt, shift: e.modifiers.shift, meta: e.modifiers.meta }) ? EventResult.accept : EventResult.reject
                                }
                                VerticalLayout {
                                    padding: 8px;
                                    spacing: 8px;
                                    Text {
                                        text: "목록 행을 눌러 목록에 포커스, 행을 더블클릭하면 이름 편집칸이 그 자리에 열린다. 주소칸은 위 입력칸. 키 기록은 아래 상태 줄.";
                                        wrap: word-wrap;
                                    }
                                    HorizontalLayout {
                                        spacing: 8px;
                                        Text { text: "주소:"; vertical-alignment: center; }
                                        addr := LineEdit {
                                            text: "C:/Users";
                                            accepted(t) => { root.note("주소칸 accepted: " + t); }
                                            edited(t) => { root.note("주소칸 edited: " + t); }
                                        }
                                    }
                                    list-fs := FocusScope {
                                        key-pressed(e) => {
                                            root.key-at("목록", root.zone, { text: e.text, ctrl: e.modifiers.control, alt: e.modifiers.alt, shift: e.modifiers.shift, meta: e.modifiers.meta }) ? EventResult.accept : EventResult.reject
                                        }
                                        Rectangle {
                                            border-width: list-fs.has-focus ? 2px : 1px;
                                            border-color: list-fs.has-focus ? #3a7bd5 : Palette.border;
                                            clip: true;
                                            for i in 20: Rectangle {
                                                y: i * 24px + 2px;
                                                x: 2px;
                                                width: parent.width - 4px;
                                                height: 24px;
                                                background: mod(i, 2) == 0 ? transparent : Palette.alternate-background;
                                                Text { x: 8px; text: "행 " + i + "  파일 " + i + ".txt"; vertical-alignment: center; }
                                                TouchArea {
                                                    clicked => { list-fs.focus(); }
                                                    double-clicked => { root.rename-row = i; }
                                                }
                                            }
                                            if root.rename-row >= 0: ren := LineEdit {
                                                x: 6px;
                                                y: root.rename-row * 24px + 2px;
                                                width: 320px;
                                                height: 24px;
                                                text: "파일 " + root.rename-row + ".txt";
                                                init => { self.focus(); self.select-all(); }
                                                changed has-focus => { root.rename-focused = self.has-focus; }
                                                edited(t) => { root.note("이름편집 edited: " + t); }
                                                accepted(t) => {
                                                    root.note("이름편집 accepted: " + t);
                                                    root.rename-row = -1;
                                                    root.rename-focused = false;
                                                    list-fs.focus();
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Text {
                            x: parent.width - self.width - 20px;
                            y: parent.height - self.height - 4px;
                            text: "항목 영역 (드롭 영역 3)";
                            color: Palette.foreground.transparentize(0.5);
                        }
                    }
                }
            }
            Rectangle {
                height: 1px;
                background: Palette.border;
            }
            VerticalLayout {
                padding: 6px;
                spacing: 2px;
                Text { text: root.line-a; }
                Text { text: root.line-b; }
                Text { text: root.line-drop; }
                Text { text: root.line-tray; }
                Text { text: root.line-keys; font-family: "Consolas"; }
            }
        }
    }
}

const TOTAL: usize = 100_000;
const WM_TRAY: u32 = WM_APP + 1;

#[derive(Default)]
struct AState {
    mode: i32,
    top: f32,
    w: f32,
    h: f32,
    raw_y: f32,
    cap: usize,
    cols: usize,
    cell_w: f32,
    slots: Vec<Option<usize>>,
    updates: u64,
    last_us: u128,
    max_us: u128,
    swapped: usize,
    range: (usize, usize),
}

struct KeyLine {
    seq: u64,
    text: String,
}

#[derive(Default)]
struct Shared {
    a: AState,
    seq: u64,
    log: VecDeque<KeyLine>,
    current: Option<u64>,
    drop_line: String,
    close_requests: u32,
    shows: u32,
    first_hwnd: isize,
    hwnd_note: String,
    tray_ok: bool,
    theme_hits: u32,
    setting_msgs: u32,
}

thread_local! {
    static S: RefCell<Shared> = RefCell::new(Shared::default());
    static UI: RefCell<Option<slint::Weak<Main>>> = const { RefCell::new(None) };
    static TRAY: RefCell<Option<NOTIFYICONDATAW>> = const { RefCell::new(None) };
}

fn grid(mode: i32, w: f32) -> (usize, f32, f32, f32, f32, f32) {
    match mode {
        1 => {
            let cols = ((w / 124.0).floor() as usize).max(1);
            (cols, 124.0, 116.0, 140.0, 148.0, 4.0)
        }
        2 => {
            let cols = ((w / 228.0).floor() as usize).max(1);
            let pitch_x = w / cols as f32;
            (cols, pitch_x, pitch_x - 8.0, 56.0, 60.0, 2.0)
        }
        _ => (1, w, w, 24.0, 24.0, 0.0),
    }
}

fn hidden_slot() -> Slot {
    Slot { show: false, ..Default::default() }
}

fn slot_for(mode: i32, idx: usize) -> Slot {
    let w = S.with(|s| s.borrow().a.w);
    let (cols, pitch_x, cell_w, cell_h, pitch_y, off_y) = grid(mode, w);
    let row = idx / cols;
    let col = idx % cols;
    Slot {
        x: col as f32 * pitch_x,
        y: row as f32 * pitch_y + off_y,
        w: cell_w,
        h: cell_h,
        show: true,
        name: format!("파일 {idx:06}.txt").into(),
        sub: format!("{} KB", idx % 977).into(),
    }
}

fn a_update(ui: &Main, model: &VecModel<Slot>) {
    let started = Instant::now();
    let (mode, top, w, h) = S.with(|s| {
        let s = s.borrow();
        (s.a.mode, s.a.top, s.a.w, s.a.h)
    });
    if !(w > 0.0 && h > 0.0) {
        return;
    }
    let (cols, _, cell_w, _, pitch_y, _) = grid(mode, w);
    let rows = TOTAL.div_ceil(cols);
    ui.set_a_content_h(rows as f32 * pitch_y);
    let first_row = ((top / pitch_y).floor() as isize - 1).max(0) as usize;
    let last_row = (((top + h) / pitch_y).ceil() as usize + 1).min(rows);
    let first = first_row * cols;
    let last = (last_row * cols).min(TOTAL);
    let cap = ((h / pitch_y).ceil() as usize + 3) * cols;

    let rebuild = S.with(|s| {
        let s = s.borrow();
        s.a.cap != cap || s.a.cols != cols || s.a.cell_w != cell_w || s.a.slots.len() != cap
    });
    let mut swapped = 0;
    if rebuild {
        let mut items = vec![None; cap];
        let mut cells: Vec<Slot> = (0..cap).map(|_| hidden_slot()).collect();
        for idx in first..last {
            items[idx % cap] = Some(idx);
            cells[idx % cap] = slot_for(mode, idx);
        }
        swapped = cap;
        model.set_vec(cells);
        S.with(|s| {
            let mut s = s.borrow_mut();
            let a = &mut s.a;
            a.slots = items;
            a.cap = cap;
            a.cols = cols;
            a.cell_w = cell_w;
        });
    } else {
        let mut slots = S.with(|s| std::mem::take(&mut s.borrow_mut().a.slots));
        let mut wanted = vec![None; cap];
        for idx in first..last {
            wanted[idx % cap] = Some(idx);
        }
        for (slot, want) in wanted.into_iter().enumerate() {
            if slots[slot] != want {
                slots[slot] = want;
                swapped += 1;
                model.set_row_data(slot, want.map(|idx| slot_for(mode, idx)).unwrap_or_else(hidden_slot));
            }
        }
        S.with(|s| s.borrow_mut().a.slots = slots);
    }
    let us = started.elapsed().as_micros();
    S.with(|s| {
        let mut s = s.borrow_mut();
        let a = &mut s.a;
        a.updates += 1;
        a.last_us = us;
        a.max_us = a.max_us.max(us);
        a.swapped = swapped;
        a.range = (first, last);
    });
}

struct Big {
    ids: RefCell<Vec<u32>>,
    edits: RefCell<HashMap<u32, u32>>,
    next: Cell<u32>,
    calls: Cell<u64>,
    notify: ModelNotify,
}

impl Big {
    fn make(&self, row: usize) -> Option<BRow> {
        let id = *self.ids.borrow().get(row)?;
        let name = match self.edits.borrow().get(&id) {
            Some(n) => format!("변경됨({n}) 파일 {id:06}.txt"),
            None if id as usize >= TOTAL => format!("새 항목 {id}"),
            None => format!("파일 {id:06}.txt"),
        };
        Some(BRow { name: name.into(), size: format!("{} KB", id % 977).into() })
    }
}

impl Model for Big {
    type Data = BRow;
    fn row_count(&self) -> usize {
        self.ids.borrow().len()
    }
    fn row_data(&self, row: usize) -> Option<BRow> {
        self.calls.set(self.calls.get() + 1);
        self.make(row)
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
}

fn key_name(e: &K) -> String {
    let mut s = String::new();
    if e.ctrl {
        s.push_str("Ctrl+");
    }
    if e.alt {
        s.push_str("Alt+");
    }
    if e.shift {
        s.push_str("Shift+");
    }
    if e.meta {
        s.push_str("Win+");
    }
    let mut chars = e.text.chars();
    let name = match (chars.next(), chars.next()) {
        (Some(c), None) => match c {
            '\u{8}' => "Backspace".to_string(),
            '\t' => "Tab".to_string(),
            '\n' => "Enter".to_string(),
            '\u{1b}' => "Esc".to_string(),
            '\u{19}' => "Backtab".to_string(),
            '\u{7f}' => "Delete".to_string(),
            ' ' => "Space".to_string(),
            '\u{F700}' => "Up".to_string(),
            '\u{F701}' => "Down".to_string(),
            '\u{F702}' => "Left".to_string(),
            '\u{F703}' => "Right".to_string(),
            '\u{F704}'..='\u{F70F}' => format!("F{}", c as u32 - 0xF704 + 1),
            '\u{F727}' => "Insert".to_string(),
            '\u{F729}' => "Home".to_string(),
            '\u{F72B}' => "End".to_string(),
            '\u{F72C}' => "PageUp".to_string(),
            '\u{F72D}' => "PageDown".to_string(),
            c => format!("'{c}'"),
        },
        _ => format!("\"{}\"", e.text),
    };
    let codes: Vec<String> = e.text.chars().map(|c| format!("U+{:04X}", c as u32)).collect();
    format!("{s}{name} [{}]", codes.join(" "))
}

fn is_modifier_only(e: &K) -> bool {
    e.text.chars().all(|c| ('\u{10}'..='\u{18}').contains(&c))
}

fn push_line(text: String) -> u64 {
    S.with(|s| {
        let mut s = s.borrow_mut();
        s.seq += 1;
        let seq = s.seq;
        s.log.push_back(KeyLine { seq, text });
        while s.log.len() > 10 {
            s.log.pop_front();
        }
        seq
    })
}

fn append_current(piece: &str) {
    S.with(|s| {
        let mut s = s.borrow_mut();
        let Some(cur) = s.current else { return };
        if let Some(line) = s.log.iter_mut().find(|l| l.seq == cur) {
            line.text.push_str(" → ");
            line.text.push_str(piece);
        }
    });
}

fn must_eat(e: &K) -> bool {
    let m = e;
    let c = e.text.chars().next().unwrap_or('\0');
    let plain = !m.ctrl && !m.alt && !m.meta;
    let named = matches!(c, '\u{7f}' | '\u{8}' | '\u{F700}'..='\u{F703}' | '\u{F729}' | '\u{F72B}');
    let ctrl_edit = m.ctrl && !m.alt && !m.shift && matches!(c, 'a' | 'c' | 'v' | 'x' | 'A' | 'C' | 'V' | 'X');
    (plain && named) || ctrl_edit
}

fn on_key_at(ui: &Main, level: &str, zone: &str, e: &K) -> bool {
    if is_modifier_only(e) {
        return false;
    }
    append_current(&format!("{level} key-pressed"));
    let m = e;
    let c = e.text.chars().next().unwrap_or('\0');
    let ctrl_only = m.ctrl && !m.alt && !m.shift && !m.meta;
    let no_mods = !m.ctrl && !m.alt && !m.shift && !m.meta;

    if level == "목록" {
        if zone == "목록" && !m.ctrl && !m.alt && !m.meta && !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c) {
            append_current(&format!("타이핑 검색 '{c}' (목록이 받음)"));
            return true;
        }
        return false;
    }

    if (zone == "주소칸" || zone == "이름편집") && must_eat(e) {
        append_current("!! 텍스트 상자가 먹지 않고 창까지 샘");
    }
    if ctrl_only && (c == 'l' || c == 'L') {
        append_current("창 명령: 주소 편집 시작");
        ui.invoke_focus_addr();
        return true;
    }
    if ctrl_only && (c == 'w' || c == 'W') {
        append_current("창 명령: 탭 닫기");
        return true;
    }
    if c == '\u{F709}' || (c == '\t' && no_mods) {
        if zone == "이름편집" {
            append_current("창 명령: 페인 전환 (실제 앱은 이름편집에서 삼킴)");
        } else if zone == "주소칸" {
            append_current("창 명령: 페인 전환 → 목록으로");
            ui.invoke_focus_list();
        } else {
            append_current("창 명령: 페인 전환 → 주소칸으로");
            ui.invoke_focus_addr();
        }
        return true;
    }
    if c == '\u{1b}' && no_mods {
        if zone == "이름편집" {
            append_current("이름 편집 취소");
            ui.invoke_cancel_rename();
        } else if zone == "주소칸" {
            append_current("주소 되돌림 → 목록으로");
            ui.invoke_focus_list();
        } else {
            append_current("Esc (할 일 없음)");
        }
        return true;
    }
    if m.ctrl && m.shift && !m.alt && "1234!@#$".contains(c) {
        append_current("창 명령: 보기 모드 바꾸기");
        return true;
    }
    if c == '\u{7f}' && no_mods {
        append_current("창 명령: 휴지통 삭제");
        return true;
    }
    append_current("처리 안 함");
    false
}

fn hwnd_of(ui: &Main) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = ui.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

fn dropped_paths(data: &IDataObject) -> WinResult<Vec<String>> {
    unsafe {
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let mut medium = data.GetData(&format)?;
        let drop = HDROP(medium.u.hGlobal.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        let mut paths = Vec::new();
        for index in 0..count {
            let mut buffer = [0u16; 1024];
            let length = DragQueryFileW(drop, index, Some(&mut buffer)) as usize;
            paths.push(String::from_utf16_lossy(&buffer[..length]));
        }
        ReleaseStgMedium(&mut medium);
        Ok(paths)
    }
}

fn locate(ui: &Main, at: &POINTL) -> String {
    let Some(hwnd) = hwnd_of(ui) else { return "창 핸들 없음".into() };
    let mut p = POINT { x: at.x, y: at.y };
    let _ = unsafe { ScreenToClient(hwnd, &mut p) };
    let scale = ui.window().scale_factor();
    let lx = p.x as f32 / scale;
    let ly = p.y as f32 / scale;
    let zones = [
        ("트리", ui.get_tree_x(), ui.get_tree_y(), ui.get_tree_w(), ui.get_tree_h()),
        ("탭 줄", ui.get_tabs_x(), ui.get_tabs_y(), ui.get_tabs_w(), ui.get_tabs_h()),
        ("항목", ui.get_items_x(), ui.get_items_y(), ui.get_items_w(), ui.get_items_h()),
    ];
    let hit = zones
        .iter()
        .find(|(_, x, y, w, h)| lx >= *x && lx < x + w && ly >= *y && ly < y + h)
        .map(|z| z.0)
        .unwrap_or("셋 다 아님(상태 줄 등)");
    let rects: Vec<String> = zones.iter().map(|(n, x, y, w, h)| format!("{n} {x:.0},{y:.0} {w:.0}×{h:.0}")).collect();
    format!(
        "화면 ({}, {}) → 클라이언트 ({}, {}) → 논리 ({lx:.1}, {ly:.1}) @배율 {scale} ⇒ 영역: {hit}   [{}]",
        at.x,
        at.y,
        p.x,
        p.y,
        rects.join(" | ")
    )
}

#[implement(IDropTarget)]
struct DropTarget {
    ui: slint::Weak<Main>,
}

impl DropTarget {
    fn say(&self, text: String) {
        S.with(|s| s.borrow_mut().drop_line = text);
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(
        &self,
        _data: windows_core::Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        if let Some(ui) = self.ui.upgrade() {
            self.say(format!("DragEnter: {}", locate(&ui, at)));
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> WinResult<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        if let Some(ui) = self.ui.upgrade() {
            self.say(format!("DragOver: {}", locate(&ui, at)));
        }
        Ok(())
    }

    fn DragLeave(&self) -> WinResult<()> {
        self.say("DragLeave: 창 밖으로 나감".into());
        Ok(())
    }

    fn Drop(
        &self,
        data: windows_core::Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        let count = data.ok().and_then(dropped_paths).map(|p| p.len()).unwrap_or(0);
        if let Some(ui) = self.ui.upgrade() {
            self.say(format!("Drop {count}개: {}", locate(&ui, at)));
        }
        Ok(())
    }
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_SETTINGCHANGE {
        let area = if lparam.0 != 0 { PCWSTR(lparam.0 as *const u16).to_string().unwrap_or_default() } else { String::new() };
        S.with(|s| {
            let mut s = s.borrow_mut();
            s.setting_msgs += 1;
            if area == "ImmersiveColorSet" {
                s.theme_hits += 1;
            }
        });
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

fn attach_window(ui: &Main) -> String {
    let Some(hwnd) = hwnd_of(ui) else { return "창 핸들 없음".into() };
    let target: IDropTarget = DropTarget { ui: ui.as_weak() }.into();
    unsafe {
        let _ = RevokeDragDrop(hwnd);
        let drop = RegisterDragDrop(hwnd, &target).is_ok();
        let sub = SetWindowSubclass(hwnd, Some(subclass_proc), 1, 0).as_bool();
        format!("HWND {:#x}: 드롭 등록 {drop}, 서브클래스 {sub}", hwnd.0 as isize)
    }
}

fn reshow() {
    UI.with(|u| {
        if let Some(weak) = u.borrow().clone() {
            let _ = weak.upgrade_in_event_loop(|ui| {
                let _ = ui.show();
                let hwnd = hwnd_of(&ui).map(|h| h.0 as isize).unwrap_or(0);
                let first = S.with(|s| s.borrow().first_hwnd);
                let note = if hwnd == first {
                    format!("HWND 같음 {hwnd:#x}")
                } else {
                    format!("HWND 바뀜 {first:#x} → {hwnd:#x}, 다시 붙임: {}", attach_window(&ui))
                };
                if let Some(h) = hwnd_of(&ui) {
                    let _ = unsafe { SetForegroundWindow(h) };
                }
                S.with(|s| {
                    let mut s = s.borrow_mut();
                    s.shows += 1;
                    s.hwnd_note = note;
                });
            });
        }
    });
}

fn quit() {
    TRAY.with(|t| {
        if let Some(nid) = t.borrow_mut().take() {
            let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
        }
    });
    let _ = slint::quit_event_loop();
}

unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_TRAY {
        let event = (lparam.0 & 0xFFFF) as u32;
        if event == WM_LBUTTONDBLCLK {
            reshow();
            return LRESULT(0);
        }
        if event == WM_RBUTTONUP {
            let chosen = unsafe {
                let Ok(menu) = CreatePopupMenu() else { return LRESULT(0) };
                let _ = AppendMenuW(menu, MF_STRING, 1, &HSTRING::from("창 열기"));
                let _ = AppendMenuW(menu, MF_STRING, 2, &HSTRING::from("완전 종료"));
                let mut at = POINT::default();
                let _ = GetCursorPos(&mut at);
                let _ = SetForegroundWindow(hwnd);
                let chosen = TrackPopupMenuEx(menu, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, hwnd, None).0;
                let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
                let _ = DestroyMenu(menu);
                chosen
            };
            match chosen {
                1 => reshow(),
                2 => quit(),
                _ => {}
            }
            return LRESULT(0);
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn make_tray() -> WinResult<bool> {
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = HSTRING::from("FlexDirProbe2Tray");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_proc),
            hInstance: instance,
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            &class,
            &HSTRING::from("tray"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: LoadIconW(None, IDI_APPLICATION)?,
            ..Default::default()
        };
        for (slot, unit) in nid.szTip.iter_mut().zip("flex-dir 시제품 2".encode_utf16()) {
            *slot = unit;
        }
        let ok = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
        TRAY.with(|t| *t.borrow_mut() = Some(nid));
        Ok(ok)
    }
}

const GLYPH_A: [(&str, &str); 2] = [
    ("VS Code", "M 17 2 L 22 4.5 L 22 19.5 L 17 22 L 7 13 L 3 16 L 2 15 L 2 9 L 3 8 L 7 11 Z M 17 7 L 11 12 L 17 17 Z"),
    (">_", "M 3 6 L 9 12 L 3 18 M 11 19 L 21 19"),
];
const GLYPH_B: [(&str, &str); 2] = [
    ("원", "M 12 2 A 10 10 0 1 0 12.01 2 Z"),
    ("별", "M 12 2 L 15 9 L 22 9 L 16.5 13.5 L 18.5 21 L 12 16.5 L 5.5 21 L 7.5 13.5 L 2 9 L 9 9 Z"),
];

fn glyphs(set: &[(&str, &str); 2]) -> Vec<Glyph> {
    set.iter().map(|(l, p)| Glyph { label: (*l).into(), path: (*p).into() }).collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe { OleInitialize(None)? };

    let ui = Main::new()?;
    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));

    let slots = Rc::new(VecModel::<Slot>::default());
    ui.set_slots(ModelRc::from(slots.clone()));

    let weak = ui.as_weak();
    let model = slots.clone();
    ui.on_a_viewport(move |top, w, h, raw| {
        S.with(|s| {
            let mut s = s.borrow_mut();
            let a = &mut s.a;
            a.top = top;
            a.w = w;
            a.h = h;
            a.raw_y = raw;
        });
        a_update(&weak.unwrap(), &model);
    });

    let weak = ui.as_weak();
    let model = slots.clone();
    ui.on_mode_picked(move |mode| {
        let ui = weak.unwrap();
        ui.set_mode(mode);
        S.with(|s| {
            let mut s = s.borrow_mut();
            let a = &mut s.a;
            a.mode = mode;
            a.cap = 0;
        });
        a_update(&ui, &model);
    });

    let big = Rc::new(Big {
        ids: RefCell::new((0..TOTAL as u32).collect()),
        edits: RefCell::new(HashMap::new()),
        next: Cell::new(TOTAL as u32),
        calls: Cell::new(0),
        notify: ModelNotify::default(),
    });
    ui.set_b_rows(ModelRc::from(big.clone()));
    let b_note = Rc::new(RefCell::new(String::from("아직 조작 없음")));

    let first_visible = |ui: &Main| (ui.get_b_top() / 24.0).floor().max(0.0) as usize;

    let (weak, model, note) = (ui.as_weak(), big.clone(), b_note.clone());
    ui.on_b_insert(move |distance| {
        let first = first_visible(&weak.unwrap());
        let at = first.saturating_sub(distance as usize);
        let id = model.next.get();
        model.next.set(id + 1);
        let before = model.make(first).map(|r| r.name.to_string()).unwrap_or_default();
        model.ids.borrow_mut().insert(at, id);
        model.notify.row_added(at, 1);
        *note.borrow_mut() = format!("삽입: 위치 {at} (삽입 직전 첫 보이는 행 #{first} = {before})");
    });

    let (weak, model, note) = (ui.as_weak(), big.clone(), b_note.clone());
    ui.on_b_delete(move || {
        let at = first_visible(&weak.unwrap()) + 3;
        if at >= model.ids.borrow().len() {
            return;
        }
        let gone = model.make(at).map(|r| r.name.to_string()).unwrap_or_default();
        model.ids.borrow_mut().remove(at);
        model.notify.row_removed(at, 1);
        *note.borrow_mut() = format!("삭제: 위치 {at} ({gone})");
    });

    let (weak, model, note) = (ui.as_weak(), big.clone(), b_note.clone());
    ui.on_b_change(move || {
        let at = first_visible(&weak.unwrap()) + 3;
        let Some(id) = model.ids.borrow().get(at).copied() else { return };
        *model.edits.borrow_mut().entry(id).or_insert(0) += 1;
        model.notify.row_changed(at);
        *note.borrow_mut() = format!("변경: 위치 {at}");
    });

    let weak = ui.as_weak();
    let flipped = Rc::new(Cell::new(false));
    ui.set_glyphs(ModelRc::new(VecModel::from(glyphs(&GLYPH_A))));
    ui.on_swap_glyphs(move || {
        let ui = weak.unwrap();
        flipped.set(!flipped.get());
        let set = if flipped.get() { &GLYPH_B } else { &GLYPH_A };
        ui.set_glyphs(ModelRc::new(VecModel::from(glyphs(set))));
    });

    ui.on_key_capture(move |zone, e| {
        if is_modifier_only(&e) {
            return;
        }
        let seq = push_line(String::new());
        S.with(|s| {
            let mut s = s.borrow_mut();
            s.current = Some(seq);
            if let Some(line) = s.log.iter_mut().find(|l| l.seq == seq) {
                line.text = format!("[{zone}] {} : 창 capture", key_name(&e));
            }
        });
    });

    let weak = ui.as_weak();
    ui.on_key_at(move |level, zone, e| on_key_at(&weak.unwrap(), &level, &zone, &e));

    ui.on_note(move |text| {
        push_line(format!("({text})"));
    });

    ui.window().on_close_requested(|| {
        S.with(|s| s.borrow_mut().close_requests += 1);
        CloseRequestResponse::HideWindow
    });

    ui.show()?;

    let weak = ui.as_weak();
    slint::Timer::single_shot(Duration::from_millis(200), move || {
        let ui = weak.unwrap();
        let attached = attach_window(&ui);
        let tray = make_tray().unwrap_or(false);
        S.with(|s| {
            let mut s = s.borrow_mut();
            s.first_hwnd = hwnd_of(&ui).map(|h| h.0 as isize).unwrap_or(0);
            s.hwnd_note = attached;
            s.tray_ok = tray;
        });
    });

    let weak = ui.as_weak();
    let model = big.clone();
    let last_calls = Cell::new(0u64);
    let status = slint::Timer::default();
    status.start(slint::TimerMode::Repeated, Duration::from_millis(100), move || {
        let Some(ui) = weak.upgrade() else { return };
        S.with(|s| {
            let s = s.borrow();
            let a = &s.a;
            let mode = ["자세히", "큰 아이콘", "타일"][a.mode.clamp(0, 2) as usize];
            ui.set_line_a(
                format!(
                    "A [{mode}] 보이는 범위 {}..{} (칸 {}개, 열 {}), content-y 원값 {:.1}, 위 {:.1}, 갱신 {}회, 이번 갈아 끼운 칸 {}, Rust 쪽 모델 갱신 시간 {}µs (최대 {}µs, 레이아웃·그리기 제외)",
                    a.range.0, a.range.1, a.cap, a.cols, a.raw_y, a.top, a.updates, a.swapped, a.last_us, a.max_us
                )
                .into(),
            );
            let calls = model.calls.get();
            let first = (ui.get_b_top() / 24.0).floor().max(0.0) as usize;
            let top_name = model.make(first).map(|r| r.name.to_string()).unwrap_or_default();
            ui.set_line_b(
                format!(
                    "B row_data 호출 {calls}회 (+{} / 100ms), 행 {}개, 위 {:.1}px, 첫 보이는 행 #{first} = {top_name} | {}",
                    calls - last_calls.get(),
                    model.ids.borrow().len(),
                    ui.get_b_top(),
                    b_note.borrow()
                )
                .into(),
            );
            last_calls.set(calls);
            if !s.drop_line.is_empty() {
                ui.set_line_drop(s.drop_line.clone().into());
            }
            ui.set_line_tray(
                format!(
                    "트레이 아이콘 {} | 닫기 요청 {}회, 다시 보임 {}회 | {} | 테마 변경 감지 {}회 (WM_SETTINGCHANGE 전체 {}회)",
                    if s.tray_ok { "있음" } else { "실패" },
                    s.close_requests,
                    s.shows,
                    s.hwnd_note,
                    s.theme_hits,
                    s.setting_msgs
                )
                .into(),
            );
            let keys: Vec<String> = s.log.iter().map(|l| format!("#{:<4} {}", l.seq, l.text)).collect();
            ui.set_line_keys(format!("키 기록 (최근 10개, 아래가 최신)\n{}", keys.join("\n")).into());
        });
    });

    slint::run_event_loop_until_quit()?;
    drop(status);
    quit();
    Ok(())
}
