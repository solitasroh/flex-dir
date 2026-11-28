use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use i_slint_backend_testing::{TestingBackend, TestingBackendOptions};
use slint::{ComponentHandle, LogicalSize};
use ui_test_probe::{hdrop_paths, wire, DropTarget, Main};
use windows::core::{HSTRING, PSTR};
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, POINT, POINTL};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, IDataObject, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{IDropTarget, CF_HDROP, DROPEFFECT, DROPEFFECT_NONE};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, IContextMenu, IShellFolder, IShellItemArray, SHBindToParent, SHCreateShellItemArrayFromIDLists,
    SHParseDisplayName, CMF_NORMAL, DROPFILES, GCS_VERBW, HDROP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, DestroyMenu, GetMenuItemCount, GetMenuItemID, GetMenuStringW, MF_BYPOSITION,
};

struct TempFiles(PathBuf, Vec<PathBuf>);

impl TempFiles {
    fn new(names: &[&str]) -> Self {
        let dir = std::env::temp_dir().join(format!("ui-test-probe-shell-{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        std::fs::create_dir_all(&dir).unwrap();
        let files = names
            .iter()
            .map(|n| {
                let p = dir.join(n);
                std::fs::write(&p, b"probe").unwrap();
                p
            })
            .collect();
        TempFiles(dir, files)
    }
}

impl Drop for TempFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pidl(path: &std::path::Path) -> *mut ITEMIDLIST {
    let mut p: *mut ITEMIDLIST = std::ptr::null_mut();
    unsafe { SHParseDisplayName(&HSTRING::from(path.as_os_str()), None, &mut p, 0, None).unwrap() };
    p
}

fn data_object(paths: &[PathBuf]) -> IDataObject {
    unsafe {
        let pidls: Vec<*mut ITEMIDLIST> = paths.iter().map(|p| pidl(p)).collect();
        let consts: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const _).collect();
        let array: IShellItemArray = SHCreateShellItemArrayFromIDLists(&consts).unwrap();
        let data: IDataObject = array.BindToHandler(None, &BHID_DataObject).unwrap();
        for p in pidls {
            CoTaskMemFree(Some(p as *const _));
        }
        data
    }
}

#[test]
fn m5_ole_drop_called_directly_with_real_shell_data_object() {
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap() };
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: None,
    })))
    .unwrap();
    let ui = Main::new().unwrap();
    let _p = wire(&ui);
    ui.window().set_size(LogicalSize::new(900.0, 640.0));
    ui.show().unwrap();
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));

    let files = TempFiles::new(&["가나다.txt", "b c.bin"]);
    let data = data_object(&files.1);
    let target: IDropTarget = DropTarget { ui: ui.as_weak(), to_logical: Box::new(|_, p: &POINTL| (p.x as f32, p.y as f32)) }.into();
    let items = POINTL { x: (ui.get_items_x() + 50.0) as i32, y: (ui.get_items_y() + 50.0) as i32 };
    let list = POINTL { x: (ui.get_list_x() + 20.0) as i32, y: (ui.get_list_y() + 20.0) as i32 };
    let mut effect = DROPEFFECT_NONE;
    unsafe {
        target.DragEnter(&data, MODIFIERKEYS_FLAGS(0), list, &mut effect).unwrap();
        assert_eq!(effect.0, 1);
        assert!(ui.get_drop_line().contains("DragEnter") && ui.get_drop_line().contains("영역 목록"), "{}", ui.get_drop_line());
        target.DragOver(MODIFIERKEYS_FLAGS(0), items, &mut effect).unwrap();
        assert!(ui.get_drop_line().contains("영역 항목"), "{}", ui.get_drop_line());
        let mut effect: DROPEFFECT = DROPEFFECT_NONE;
        target.Drop(&data, MODIFIERKEYS_FLAGS(0), items, &mut effect).unwrap();
    }
    let line = ui.get_drop_line().to_string();
    println!("{line}");
    assert!(line.contains("Drop") && line.contains("2개") && line.contains("가나다.txt") && line.contains("b c.bin"), "{line}");
}

fn verbs_of(path: PathBuf) -> Vec<(String, String)> {
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).unwrap();
        let full = pidl(&path);
        let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
        let folder: IShellFolder = SHBindToParent(full, Some(&mut child as *mut _ as *mut _)).unwrap();
        let menu_obj: IContextMenu = folder.GetUIObjectOf(HWND::default(), &[child as *const _], None).unwrap();
        let menu = CreatePopupMenu().unwrap();
        menu_obj.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL).unwrap();
        let mut out = Vec::new();
        for i in 0..GetMenuItemCount(Some(menu)) {
            let mut text = [0u16; 256];
            let n = GetMenuStringW(menu, i as u32, Some(&mut text), MF_BYPOSITION) as usize;
            let label = String::from_utf16_lossy(&text[..n]);
            let id = GetMenuItemID(menu, i);
            let mut verb = String::new();
            if id != u32::MAX && id >= 1 {
                let mut buf = [0u16; 256];
                if menu_obj.GetCommandString((id - 1) as usize, GCS_VERBW, None, PSTR(buf.as_mut_ptr() as *mut u8), buf.len() as u32).is_ok() {
                    let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
                    verb = String::from_utf16_lossy(&buf[..len]);
                }
            }
            if !label.is_empty() || !verb.is_empty() {
                out.push((verb, label));
            }
        }
        let _ = DestroyMenu(menu);
        drop(menu_obj);
        CoTaskMemFree(Some(full as *const _));
        out
    }
}

#[test]
fn m5_context_menu_verbs_enumerated_without_showing() {
    let files = TempFiles::new(&["menu.txt"]);
    let path = files.1[0].clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(verbs_of(path));
    });
    let verbs = rx.recv_timeout(Duration::from_secs(30)).expect("QueryContextMenu finished within 30s (shell extensions load in-process)");
    for (v, l) in &verbs {
        println!("verb={v:<20} label={l}");
    }
    let has = |v: &str| verbs.iter().any(|(x, _)| x.eq_ignore_ascii_case(v));
    assert!(has("delete"), "delete verb");
    assert!(has("properties"), "properties verb");
    assert!(has("copy") || has("cut"), "copy/cut verb");
}

fn hdrop_global(paths: &[&str]) -> HGLOBAL {
    let mut wide: Vec<u16> = Vec::new();
    for p in paths {
        wide.extend(p.encode_utf16());
        wide.push(0);
    }
    wide.push(0);
    let header = std::mem::size_of::<DROPFILES>();
    unsafe {
        let g = GlobalAlloc(GMEM_MOVEABLE, header + wide.len() * 2).unwrap();
        let ptr = GlobalLock(g) as *mut u8;
        let df = DROPFILES { pFiles: header as u32, pt: POINT::default(), fNC: false.into(), fWide: true.into() };
        std::ptr::write_unaligned(ptr as *mut DROPFILES, df);
        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr.add(header), wide.len() * 2);
        let _ = GlobalUnlock(g);
        g
    }
}

#[test]
fn m5_hdrop_encoding_round_trip_in_memory() {
    let paths = ["C:\\temp\\가나다.txt", "D:\\a b\\c.bin"];
    let g = hdrop_global(&paths);
    let back = hdrop_paths(HDROP(g.0));
    assert_eq!(back, paths);
    unsafe {
        let _ = windows::Win32::Foundation::GlobalFree(Some(g));
    }
}

#[test]
fn m5_clipboard_hdrop_round_trip() {
    if std::env::var_os("PROBE_CLIPBOARD").is_none() {
        println!("skipped: set PROBE_CLIPBOARD=1 (writes the user's clipboard, restores HGLOBAL formats afterwards)");
        return;
    }
    let paths = ["C:\\temp\\가나다.txt", "D:\\a b\\c.bin"];
    let open = || {
        for _ in 0..50 {
            if unsafe { OpenClipboard(Some(HWND::default())) }.is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("clipboard busy");
    };
    let gdi = [2u32, 3, 9, 14, 0x82, 0x83, 0x8E];
    let mut saved: Vec<(u32, Vec<u8>)> = Vec::new();
    open();
    unsafe {
        let mut f = EnumClipboardFormats(0);
        while f != 0 {
            if !gdi.contains(&f) {
                if let Ok(h) = GetClipboardData(f) {
                    let g = HGLOBAL(h.0);
                    let size = GlobalSize(g);
                    let p = GlobalLock(g) as *const u8;
                    if size > 0 && !p.is_null() {
                        saved.push((f, std::slice::from_raw_parts(p, size).to_vec()));
                        let _ = GlobalUnlock(g);
                    }
                }
            }
            f = EnumClipboardFormats(f);
        }
        EmptyClipboard().unwrap();
        SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(hdrop_global(&paths).0))).unwrap();
        CloseClipboard().unwrap();
    }
    open();
    let back = unsafe { hdrop_paths(HDROP(GetClipboardData(CF_HDROP.0 as u32).unwrap().0)) };
    unsafe {
        EmptyClipboard().unwrap();
        for (f, bytes) in &saved {
            let g = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).unwrap();
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), GlobalLock(g) as *mut u8, bytes.len());
            let _ = GlobalUnlock(g);
            let _ = SetClipboardData(*f, Some(HANDLE(g.0)));
        }
        CloseClipboard().unwrap();
    }
    println!("restored {} clipboard formats", saved.len());
    assert_eq!(back, paths);
}
