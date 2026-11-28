use std::cell::RefCell;
use std::rc::Rc;

use slint::{ComponentHandle, Model, ModelRc, VecModel};
use windows::core::Result as WinResult;
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Impl, ReleaseStgMedium, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_core::implement;

slint::slint! {
    #[edition = "1.19"]
    import { Button, LineEdit, ScrollView } from "std-widgets.slint";

    export struct Slot { x: length, y: length, w: length, h: length, show: bool, name: string }
    export struct K { text: string, ctrl: bool, alt: bool, shift: bool, meta: bool }

    export component Main inherits Window {
        title: "ui-test-probe";
        preferred-width: 900px;
        preferred-height: 640px;
        background: #ffffff;

        in property <[Slot]> slots;
        in property <length> content-h;
        in-out property <int> mode: 0;
        in-out property <int> selected: -1;
        in-out property <int> rename-row: -1;
        in-out property <bool> rename-focused: false;
        in property <string> status: "상태: -";
        in property <string> keys-line: "키: -";
        in property <string> drop-line: "드롭: -";
        out property <string> zone: addr.has-focus ? "주소칸" : root.rename-focused ? "이름편집" : list-fs.has-focus ? "목록" : "기타";
        out property <length> list-x: list-fs.absolute-position.x;
        out property <length> list-y: list-fs.absolute-position.y;
        out property <length> list-w: list-fs.width;
        out property <length> list-h: list-fs.height;
        out property <length> items-x: items.absolute-position.x;
        out property <length> items-y: items.absolute-position.y;
        out property <length> items-w: items.width;
        out property <length> items-h: items.height;

        callback viewport(length, length, length);
        callback mode-picked(int);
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
                spacing: 6px;
                HorizontalLayout {
                    spacing: 6px;
                    Text { text: "주소:"; vertical-alignment: center; color: #000000; }
                    addr := LineEdit {
                        accessible-id: "addr";
                        text: "C:/Users";
                        accepted(t) => { root.note("주소칸 accepted: " + t); }
                        edited(t) => { root.note("주소칸 edited: " + t); }
                    }
                    Button { accessible-id: "mode-details"; text: "자세히"; primary: root.mode == 0; clicked => { root.mode-picked(0); } }
                    Button { accessible-id: "mode-icons"; text: "큰 아이콘"; primary: root.mode == 1; clicked => { root.mode-picked(1); } }
                }
                HorizontalLayout {
                    spacing: 8px;
                    vertical-stretch: 1;
                    list-fs := FocusScope {
                        width: 320px;
                        key-pressed(e) => {
                            root.key-at("목록", root.zone, { text: e.text, ctrl: e.modifiers.control, alt: e.modifiers.alt, shift: e.modifiers.shift, meta: e.modifiers.meta }) ? EventResult.accept : EventResult.reject
                        }
                        Rectangle {
                            border-width: list-fs.has-focus ? 2px : 1px;
                            border-color: list-fs.has-focus ? #3a7bd5 : #888888;
                            clip: true;
                            for i in 16: Rectangle {
                                accessible-role: list-item;
                                accessible-id: "row-" + i;
                                accessible-label: "파일 " + i + ".txt";
                                accessible-item-selected: root.selected == i;
                                accessible-action-default => { root.selected = i; list-fs.focus(); }
                                y: i * 24px + 2px;
                                x: 2px;
                                width: parent.width - 4px;
                                height: 24px;
                                background: root.selected == i ? #ff8000 : mod(i, 2) == 0 ? #ffffff : #f0f0f0;
                                Text { x: 8px; text: "파일 " + i + ".txt"; vertical-alignment: center; color: #000000; }
                                TouchArea {
                                    clicked => { root.selected = i; list-fs.focus(); }
                                    double-clicked => { root.rename-row = i; }
                                }
                            }
                            if root.rename-row >= 0: ren := LineEdit {
                                accessible-id: "rename";
                                x: 6px;
                                y: root.rename-row * 24px + 2px;
                                width: 300px;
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
                    items := Rectangle {
                        horizontal-stretch: 1;
                        border-width: 1px;
                        border-color: #888888;
                        sv := ScrollView {
                            width: parent.width;
                            height: parent.height;
                            content-height: root.content-h;
                            content-width: self.visible-width;
                            changed content-y => { root.viewport(-self.content-y, self.visible-width, self.visible-height); }
                            changed visible-width => { root.viewport(-self.content-y, self.visible-width, self.visible-height); }
                            changed visible-height => { root.viewport(-self.content-y, self.visible-width, self.visible-height); }
                            for s in root.slots: Rectangle {
                                x: s.x;
                                y: s.y;
                                width: s.w;
                                height: s.h;
                                visible: s.show;
                                background: root.mode == 0 ? transparent : #e8eef8;
                                Text { x: 6px; text: s.name; vertical-alignment: center; color: #000000; }
                            }
                        }
                    }
                }
                status-text := Text { accessible-id: "status"; text: root.status; color: #000000; }
                drop-text := Text { accessible-id: "drop"; text: root.drop-line; color: #000000; }
                keys-text := Text { accessible-id: "keys"; text: root.keys-line; color: #000000; }
                zone-text := Text { accessible-id: "zone"; text: "zone=" + root.zone + " rename-row=" + root.rename-row + " selected=" + root.selected + " mode=" + root.mode; color: #000000; }
            }
        }
    }
}

pub const TOTAL: usize = 100_000;

#[derive(Default, Debug, Clone)]
pub struct AState {
    pub mode: i32,
    pub top: f32,
    pub w: f32,
    pub h: f32,
    pub cap: usize,
    pub cols: usize,
    pub slots: Vec<Option<usize>>,
    pub updates: u64,
    pub swapped: usize,
    pub range: (usize, usize),
}

#[derive(Default)]
pub struct Probe {
    pub log: RefCell<Vec<String>>,
    pub a: RefCell<AState>,
    pub closes: std::cell::Cell<u32>,
}

impl Probe {
    pub fn last(&self) -> String {
        self.log.borrow().last().cloned().unwrap_or_default()
    }
}

fn grid(mode: i32, w: f32) -> (usize, f32, f32, f32, f32) {
    match mode {
        1 => (((w / 124.0).floor() as usize).max(1), 124.0, 116.0, 100.0, 108.0),
        _ => (1, w, w, 24.0, 24.0),
    }
}

fn slot_for(mode: i32, w: f32, idx: usize) -> Slot {
    let (cols, pitch_x, cell_w, cell_h, pitch_y) = grid(mode, w);
    Slot {
        x: (idx % cols) as f32 * pitch_x,
        y: (idx / cols) as f32 * pitch_y,
        w: cell_w,
        h: cell_h,
        show: true,
        name: format!("파일 {idx:06}.txt").into(),
    }
}

fn hidden() -> Slot {
    Slot { show: false, ..Default::default() }
}

fn a_update(ui: &Main, p: &Probe, model: &VecModel<Slot>) {
    let mut a = p.a.borrow_mut();
    if !(a.w > 0.0 && a.h > 0.0) {
        return;
    }
    let (cols, _, _, _, pitch_y) = grid(a.mode, a.w);
    let rows = TOTAL.div_ceil(cols);
    ui.set_content_h(rows as f32 * pitch_y);
    let first_row = ((a.top / pitch_y).floor() as isize - 1).max(0) as usize;
    let last_row = (((a.top + a.h) / pitch_y).ceil() as usize + 1).min(rows);
    let first = first_row * cols;
    let last = (last_row * cols).min(TOTAL);
    let cap = ((a.h / pitch_y).ceil() as usize + 3) * cols;
    let mut wanted = vec![None; cap];
    for idx in first..last {
        wanted[idx % cap] = Some(idx);
    }
    let mut swapped = 0;
    if a.cap != cap || a.cols != cols || model.row_count() != cap {
        model.set_vec(wanted.iter().map(|w| w.map(|i| slot_for(a.mode, a.w, i)).unwrap_or_else(hidden)).collect::<Vec<_>>());
        swapped = cap;
        a.slots = wanted;
    } else {
        for (slot, want) in wanted.into_iter().enumerate() {
            if a.slots[slot] != want {
                a.slots[slot] = want;
                swapped += 1;
                model.set_row_data(slot, want.map(|i| slot_for(a.mode, a.w, i)).unwrap_or_else(hidden));
            }
        }
    }
    a.cap = cap;
    a.cols = cols;
    a.updates += 1;
    a.swapped = swapped;
    a.range = (first, last);
    ui.set_status(format!("상태: 범위 {first}..{last} 칸 {cap} 열 {cols} 갱신 {} 닫기 {}", a.updates, p.closes.get()).into());
}

pub fn key_name(e: &K) -> String {
    let mut s = String::new();
    for (on, name) in [(e.ctrl, "Ctrl+"), (e.alt, "Alt+"), (e.shift, "Shift+"), (e.meta, "Win+")] {
        if on {
            s.push_str(name);
        }
    }
    let mut chars = e.text.chars();
    let name = match (chars.next(), chars.next()) {
        (Some(c), None) => match c {
            '\u{8}' => "Backspace".to_string(),
            '\t' => "Tab".to_string(),
            '\n' | '\r' => "Enter".to_string(),
            '\u{1b}' => "Esc".to_string(),
            '\u{7f}' => "Delete".to_string(),
            '\u{F700}' => "Up".to_string(),
            '\u{F701}' => "Down".to_string(),
            '\u{F702}' => "Left".to_string(),
            '\u{F703}' => "Right".to_string(),
            '\u{F704}'..='\u{F71B}' => format!("F{}", c as u32 - 0xF704 + 1),
            '\u{F729}' => "Home".to_string(),
            '\u{F72B}' => "End".to_string(),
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

fn must_eat(e: &K) -> bool {
    let c = e.text.chars().next().unwrap_or('\0');
    let plain = !e.ctrl && !e.alt && !e.meta;
    let named = matches!(c, '\u{7f}' | '\u{8}' | '\u{F700}'..='\u{F703}' | '\u{F729}' | '\u{F72B}');
    let ctrl_edit = e.ctrl && !e.alt && !e.shift && matches!(c, 'a' | 'c' | 'v' | 'x' | 'A' | 'C' | 'V' | 'X');
    (plain && named) || ctrl_edit
}

fn append(p: &Probe, piece: &str) {
    if let Some(line) = p.log.borrow_mut().last_mut() {
        line.push_str(" → ");
        line.push_str(piece);
    }
}

fn on_key_at(ui: &Main, p: &Probe, level: &str, zone: &str, e: &K) -> bool {
    if is_modifier_only(e) {
        return false;
    }
    append(p, &format!("{level} key-pressed"));
    let c = e.text.chars().next().unwrap_or('\0');
    let ctrl_only = e.ctrl && !e.alt && !e.shift && !e.meta;
    let no_mods = !e.ctrl && !e.alt && !e.shift && !e.meta;
    if level == "목록" {
        if zone == "목록" && !e.ctrl && !e.alt && !e.meta && !c.is_control() && !('\u{F700}'..='\u{F8FF}').contains(&c) {
            append(p, &format!("타이핑 검색 '{c}'"));
            return true;
        }
        return false;
    }
    if (zone == "주소칸" || zone == "이름편집") && must_eat(e) {
        append(p, "!! 텍스트 상자가 먹지 않고 창까지 샘");
    }
    if ctrl_only && (c == 'l' || c == 'L') {
        append(p, "창 명령: 주소 편집 시작");
        ui.invoke_focus_addr();
        return true;
    }
    if ctrl_only && (c == 'w' || c == 'W') {
        append(p, "창 명령: 탭 닫기");
        return true;
    }
    if c == '\u{F709}' || (c == '\t' && no_mods) {
        if zone == "주소칸" {
            append(p, "창 명령: 페인 전환 → 목록으로");
            ui.invoke_focus_list();
        } else if zone == "이름편집" {
            append(p, "창 명령: 페인 전환 (이름편집에서는 삼킴)");
        } else {
            append(p, "창 명령: 페인 전환 → 주소칸으로");
            ui.invoke_focus_addr();
        }
        return true;
    }
    if c == '\u{1b}' && no_mods {
        if zone == "이름편집" {
            append(p, "이름 편집 취소");
            ui.invoke_cancel_rename();
        } else if zone == "주소칸" {
            append(p, "주소 되돌림 → 목록으로");
            ui.invoke_focus_list();
        } else {
            append(p, "Esc (할 일 없음)");
        }
        return true;
    }
    if e.ctrl && e.shift && !e.alt && "1234!@#$".contains(c) {
        append(p, "창 명령: 보기 모드 바꾸기");
        return true;
    }
    if c == '\u{7f}' && no_mods {
        append(p, "창 명령: 휴지통 삭제");
        return true;
    }
    append(p, "처리 안 함");
    false
}

fn show_keys(ui: &Main, p: &Probe) {
    let log = p.log.borrow();
    let tail: Vec<&str> = log.iter().rev().take(3).rev().map(|s| s.as_str()).collect();
    ui.set_keys_line(format!("키: {}", tail.join(" | ")).into());
}

pub fn zone_at(ui: &Main, lx: f32, ly: f32) -> &'static str {
    let zones = [
        ("목록", ui.get_list_x(), ui.get_list_y(), ui.get_list_w(), ui.get_list_h()),
        ("항목", ui.get_items_x(), ui.get_items_y(), ui.get_items_w(), ui.get_items_h()),
    ];
    zones
        .iter()
        .find(|(_, x, y, w, h)| lx >= *x && lx < x + w && ly >= *y && ly < y + h)
        .map(|z| z.0)
        .unwrap_or("둘 다 아님")
}

pub fn wire(ui: &Main) -> Rc<Probe> {
    let p = Rc::new(Probe::default());
    let slots = Rc::new(VecModel::<Slot>::default());
    ui.set_slots(ModelRc::from(slots.clone()));

    let (weak, pp, model) = (ui.as_weak(), p.clone(), slots.clone());
    ui.on_viewport(move |top, w, h| {
        {
            let mut a = pp.a.borrow_mut();
            a.top = top;
            a.w = w;
            a.h = h;
        }
        a_update(&weak.unwrap(), &pp, &model);
    });

    let (weak, pp, model) = (ui.as_weak(), p.clone(), slots.clone());
    ui.on_mode_picked(move |mode| {
        let ui = weak.unwrap();
        ui.set_mode(mode);
        pp.a.borrow_mut().mode = mode;
        pp.a.borrow_mut().cap = 0;
        a_update(&ui, &pp, &model);
    });

    let (weak, pp) = (ui.as_weak(), p.clone());
    ui.on_key_capture(move |zone, e| {
        if is_modifier_only(&e) {
            return;
        }
        pp.log.borrow_mut().push(format!("[{zone}] {} : 창 capture", key_name(&e)));
        show_keys(&weak.unwrap(), &pp);
    });

    let (weak, pp) = (ui.as_weak(), p.clone());
    ui.on_key_at(move |level, zone, e| {
        let ui = weak.unwrap();
        let r = on_key_at(&ui, &pp, &level, &zone, &e);
        show_keys(&ui, &pp);
        r
    });

    let (weak, pp) = (ui.as_weak(), p.clone());
    ui.on_note(move |text| {
        pp.log.borrow_mut().push(format!("({text})"));
        show_keys(&weak.unwrap(), &pp);
    });

    let pp = p.clone();
    let weak = ui.as_weak();
    ui.window().on_close_requested(move || {
        pp.closes.set(pp.closes.get() + 1);
        if let Some(ui) = weak.upgrade() {
            ui.set_status(format!("상태: 닫기 요청 {}회 (숨김)", pp.closes.get()).into());
        }
        slint::CloseRequestResponse::HideWindow
    });
    p
}

pub fn dropped_paths(data: &IDataObject) -> WinResult<Vec<String>> {
    unsafe {
        let format = FORMATETC {
            cfFormat: CF_HDROP.0,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        };
        let mut medium = data.GetData(&format)?;
        let paths = hdrop_paths(HDROP(medium.u.hGlobal.0));
        ReleaseStgMedium(&mut medium);
        Ok(paths)
    }
}

pub fn hdrop_paths(drop: HDROP) -> Vec<String> {
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        (0..count)
            .map(|i| {
                let mut buffer = [0u16; 1024];
                let n = DragQueryFileW(drop, i, Some(&mut buffer)) as usize;
                String::from_utf16_lossy(&buffer[..n])
            })
            .collect()
    }
}

#[implement(IDropTarget)]
pub struct DropTarget {
    pub ui: slint::Weak<Main>,
    pub to_logical: Box<dyn Fn(&Main, &POINTL) -> (f32, f32)>,
}

impl DropTarget {
    fn say(&self, what: &str, at: &POINTL, extra: String) {
        if let Some(ui) = self.ui.upgrade() {
            let (x, y) = (self.to_logical)(&ui, at);
            ui.set_drop_line(format!("드롭: {what} ({x:.0},{y:.0}) 영역 {}{extra}", zone_at(&ui, x, y)).into());
        }
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, _d: windows_core::Ref<'_, IDataObject>, _k: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> WinResult<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        self.say("DragEnter", at, String::new());
        Ok(())
    }

    fn DragOver(&self, _k: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> WinResult<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        self.say("DragOver", at, String::new());
        Ok(())
    }

    fn DragLeave(&self) -> WinResult<()> {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_drop_line("드롭: DragLeave".into());
        }
        Ok(())
    }

    fn Drop(&self, data: windows_core::Ref<'_, IDataObject>, _k: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> WinResult<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        let paths = data.ok().and_then(dropped_paths).unwrap_or_default();
        let names: Vec<String> = paths.iter().map(|p| p.rsplit('\\').next().unwrap_or(p).to_string()).collect();
        self.say("Drop", at, format!(" {}개 [{}]", paths.len(), names.join(", ")));
        Ok(())
    }
}
