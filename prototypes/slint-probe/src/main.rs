use std::cell::Cell;
use std::rc::Rc;

use slint::{ComponentHandle, Model, VecModel};
use windows::core::{Result as WinResult, HSTRING, PCSTR};
use windows::Win32::Foundation::{HWND, POINT, POINTL};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium,
    RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    DragQueryFileW, IContextMenu, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop,
    BHID_DataObject, BHID_SFUIObject, CMF_NORMAL, CMINVOKECOMMANDINFO, HDROP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, GetCursorPos, SetForegroundWindow, TrackPopupMenuEx,
    SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON,
};
use windows_core::implement;

slint::slint! {
    import { ListView, LineEdit, VerticalBox, HorizontalBox } from "std-widgets.slint";

    export struct Row { name: string, size: string }

    export component Main inherits Window {
        title: "flex-dir Slint 시제품";
        preferred-width: 900px;
        preferred-height: 640px;

        in property <[Row]> rows;
        in-out property <string> status: "준비";
        in-out property <string> target-path;
        in-out property <int> editing: -1;

        callback context-menu();
        callback start-drag();
        callback renamed(int, string);

        VerticalBox {
            Text { text: "① 아래 경로를 고친 뒤 파란 칸을 우클릭(shell 메뉴) 하거나 끌어서 탐색기에 놓는다. ② 탐색기에서 파일을 이 창에 끌어 놓는다."; wrap: word-wrap; }
            HorizontalBox {
                LineEdit { text <=> root.target-path; }
                Rectangle {
                    width: 220px;
                    height: 32px;
                    background: ta.pressed ? #2a5a9a : #3a7bd5;
                    border-radius: 4px;
                    Text { text: "우클릭 / 끌어내기"; color: white; }
                    ta := TouchArea {
                        pointer-event(e) => {
                            if (e.button == PointerEventButton.right && e.kind == PointerEventKind.up) {
                                root.context-menu();
                            }
                        }
                        moved => {
                            if (self.pressed && abs((self.mouse-x - self.pressed-x) / 1px) > 6) {
                                root.start-drag();
                            }
                        }
                    }
                }
            }
            Text { text: "③ 행을 더블클릭해 한글로 이름을 바꾸고 Enter. ④ 10만 행을 스크롤바로 끝까지 끌어 본다."; }
            ListView {
                for row[i] in root.rows: Rectangle {
                    height: 26px;
                    background: mod(i, 2) == 0 ? transparent : #80808018;
                    TouchArea {
                        double-clicked => { root.editing = i; }
                    }
                    if root.editing != i: Text {
                        x: 8px;
                        width: parent.width - 140px;
                        text: row.name;
                        vertical-alignment: center;
                        overflow: elide;
                    }
                    if root.editing == i: LineEdit {
                        x: 4px;
                        width: parent.width - 140px;
                        text: row.name;
                        init => { self.focus(); }
                        accepted(t) => {
                            root.renamed(i, t);
                            root.editing = -1;
                        }
                    }
                    Text {
                        x: parent.width - 120px;
                        text: row.size;
                        vertical-alignment: center;
                    }
                }
            }
            Text { text: root.status; wrap: word-wrap; }
        }
    }
}

fn hwnd_of(ui: &Main) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let handle = ui.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

fn show_shell_menu(owner: HWND, path: &str) -> WinResult<String> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let menu: IContextMenu = item.BindToHandler(None, &BHID_SFUIObject)?;
        let popup = CreatePopupMenu()?;
        menu.QueryContextMenu(popup, 0, 1, 0x7FFF, CMF_NORMAL).ok()?;
        let mut at = POINT::default();
        GetCursorPos(&mut at)?;
        let _ = SetForegroundWindow(owner);
        let chosen = TrackPopupMenuEx(popup, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, owner, None).0;
        let outcome = if chosen > 0 {
            let info = CMINVOKECOMMANDINFO {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                hwnd: owner,
                lpVerb: PCSTR((chosen - 1) as usize as *const u8),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            menu.InvokeCommand(&info)?;
            format!("shell 메뉴: 명령 {chosen} 실행")
        } else {
            "shell 메뉴: 고르지 않고 닫음".to_string()
        };
        DestroyMenu(popup)?;
        Ok(outcome)
    }
}

fn drag_out(owner: HWND, path: &str) -> WinResult<DROPEFFECT> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        SHDoDragDrop(Some(owner), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE)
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

#[implement(IDropTarget)]
struct DropTarget {
    ui: slint::Weak<Main>,
}

impl DropTarget {
    fn say(&self, text: String) {
        if let Some(ui) = self.ui.upgrade() {
            ui.set_status(text.into());
        }
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(
        &self,
        _data: windows_core::Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        self.say("드롭 대상: 들어옴".into());
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> WinResult<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        self.say(format!("드롭 대상: 위에 있음 ({}, {})", at.x, at.y));
        Ok(())
    }

    fn DragLeave(&self) -> WinResult<()> {
        self.say("드롭 대상: 나감".into());
        Ok(())
    }

    fn Drop(
        &self,
        data: windows_core::Ref<'_, IDataObject>,
        _keys: MODIFIERKEYS_FLAGS,
        _at: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> WinResult<()> {
        unsafe { *effect = DROPEFFECT_COPY };
        let paths = data.ok().and_then(dropped_paths)?;
        self.say(format!("드롭 받음 {}개: {}", paths.len(), paths.join(" | ")));
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe { OleInitialize(None)? };

    let ui = Main::new()?;
    let rows: Vec<Row> = (0..100_000)
        .map(|i| Row { name: format!("파일 {i:06}.txt").into(), size: format!("{} KB", i % 977).into() })
        .collect();
    let model = Rc::new(VecModel::from(rows));
    ui.set_rows(model.clone().into());
    ui.set_target_path(std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into()).into());

    let weak = ui.as_weak();
    ui.on_context_menu(move || {
        let ui = weak.unwrap();
        let Some(owner) = hwnd_of(&ui) else { return ui.set_status("창 핸들을 얻지 못함".into()) };
        let text = show_shell_menu(owner, &ui.get_target_path()).unwrap_or_else(|e| format!("shell 메뉴 실패: {e}"));
        ui.set_status(text.into());
    });

    let weak = ui.as_weak();
    let dragging = Rc::new(Cell::new(false));
    let drags = Rc::new(Cell::new(0u32));
    ui.on_start_drag(move || {
        if dragging.replace(true) {
            return;
        }
        let ui = weak.unwrap();
        drags.set(drags.get() + 1);
        let text = match hwnd_of(&ui).map(|owner| drag_out(owner, &ui.get_target_path())) {
            Some(Ok(effect)) => format!("끌어내기 {}회째 끝남: effect={}", drags.get(), effect.0),
            Some(Err(e)) => format!("끌어내기 실패: {e}"),
            None => "창 핸들을 얻지 못함".into(),
        };
        ui.set_status(text.into());
        dragging.set(false);
    });

    let renamed_model = model.clone();
    let weak = ui.as_weak();
    ui.on_renamed(move |index, text| {
        let index = index as usize;
        if let Some(mut row) = renamed_model.row_data(index) {
            row.name = text.clone();
            renamed_model.set_row_data(index, row);
        }
        weak.unwrap().set_status(format!("이름변경 {index}: {text}").into());
    });

    ui.show()?;

    let weak = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_millis(200), move || {
        let ui = weak.unwrap();
        let Some(owner) = hwnd_of(&ui) else { return ui.set_status("창 핸들을 얻지 못함".into()) };
        let target: IDropTarget = DropTarget { ui: ui.as_weak() }.into();
        let text = unsafe {
            let revoked = RevokeDragDrop(owner);
            match RegisterDragDrop(owner, &target) {
                Ok(()) => format!("준비 — 드롭 대상 등록됨 (기존 등록 해제: {})", revoked.is_ok()),
                Err(e) => format!("드롭 대상 등록 실패: {e}"),
            }
        };
        ui.set_status(text.into());
    });

    slint::run_event_loop()?;
    Ok(())
}
