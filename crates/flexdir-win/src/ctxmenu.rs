//! The shell context menu for items or a folder's background. Spec 02 §7.
//!
//! Built on the context-menu STA worker and owned by a hidden window made on that thread:
//! with the app's main window as owner, the menu loop and owner-draw messages would go to the
//! UI thread and bring `QueryContextMenu`'s storage calls with them. `rows` builds the same
//! menu and reads it without showing anything; `show` is the only path that opens it.
use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Once;

use windows::core::{w, Interface, HRESULT, PCSTR, PCWSTR, PSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::IDataObject;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IContextMenu, IContextMenu2, IContextMenu3, IShellFolder, SHGetDesktopFolder, CMF_NORMAL,
    CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, GCS_VERBW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, GetMenuItemCount,
    GetMenuItemID, GetMenuState, GetMenuStringW, InsertMenuW, PostMessageW, RegisterClassW,
    SetForegroundWindow, TrackPopupMenuEx, HMENU, MF_BYPOSITION, MF_SEPARATOR, MF_STRING,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR,
    WM_NULL, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

use flexdir_core::location::Location;
use flexdir_core::text::WStr;

use crate::com::{require_sta, Pidl};
use crate::dragdrop::dropped_paths;
use crate::{located, os_path, until_nul, win32_code, Cancel, Failure, Halt};

/// The shell's command IDs; ours start above them, or a chosen app item would be taken for a
/// shell verb.
const SHELL_FIRST: u32 = 1;
const SHELL_LAST: u32 = 0x7FFF;
const APP_FIRST: u32 = 0x8000;
const CMIC_MASK_PTINVOKE: u32 = 0x2000_0000;
const SW_SHOWNORMAL: i32 = 1;
const E_UNEXPECTED: i32 = 0x8000_FFFFu32 as i32;
const HOST_CLASS: PCWSTR = w!("FlexDirContextMenuHost");

pub fn app_item_id(index: usize) -> u32 {
    APP_FIRST + index as u32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Closed without choosing: success, not a failure.
    Dismissed,
    /// Ours, by index. Not run here: the caller runs it once the menu loop has fully ended.
    App(usize),
    /// A shell command ID, run through `InvokeCommand`.
    Shell(u32),
}

pub fn choice(id: u32) -> Choice {
    match id {
        0 => Choice::Dismissed,
        APP_FIRST.. => Choice::App((id - APP_FIRST) as usize),
        _ => Choice::Shell(id),
    }
}

/// The hidden owner hands these to the shell menu; without them "Open with" and "Share"
/// submenus draw as blank rows.
pub fn forwards(msg: u32) -> bool {
    matches!(
        msg,
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR
    )
}

/// The command by ID, as an offset from `idCmdFirst`. No `lpVerbW` and no `CMIC_MASK_UNICODE`:
/// some extensions dereference the string even when the verb is an ID, and crash.
pub fn invoke_info(id: u32, at: (i32, i32), owner: isize) -> CMINVOKECOMMANDINFOEX {
    CMINVOKECOMMANDINFOEX {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: CMIC_MASK_PTINVOKE,
        // The parent of whatever dialog the extension shows.
        hwnd: HWND(owner as *mut _),
        lpVerb: PCSTR((id - SHELL_FIRST) as usize as *const u8),
        nShow: SW_SHOWNORMAL,
        ptInvoke: POINT { x: at.0, y: at.1 },
        ..Default::default()
    }
}

/// One row of a built menu, read without showing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuRow {
    /// None for a row that opens a submenu.
    pub id: Option<u32>,
    pub label: String,
    /// The shell's canonical verb (`GCS_VERBW`), for shell rows that have one.
    pub verb: Option<String>,
    pub separator: bool,
}

/// The menu `show` would open, as rows, with no owner window. `None` when names were given
/// and none still parses. Must be called on an STA.
pub fn rows(
    folder: &Location,
    names: &[WStr],
    app_items: &[String],
    cancel: &Cancel,
) -> Result<Option<Vec<MenuRow>>, Halt> {
    cancel.check()?;
    require_sta()?;
    let Some(menu) = build(folder, names, app_items, HWND::default())? else {
        return Ok(None);
    };
    // SAFETY: the popup menu is alive until `menu` drops.
    let count = unsafe { GetMenuItemCount(Some(menu.popup)) };
    Ok(Some((0..count).map(|i| menu.row(i)).collect()))
}

/// Opens the menu at a screen point and waits until the user chose or dismissed it, and until
/// a chosen shell verb has finished. Must be called on an STA (the context-menu worker); the
/// worker is held for as long as the menu is up. `owner` is the app's main window, asked anew
/// for each menu: dialogs the verbs show belong to it. Answers the chosen app item's index.
pub fn show(
    folder: &Location,
    names: &[WStr],
    at: (i32, i32),
    app_items: &[String],
    owner: isize,
    cancel: &Cancel,
) -> Result<Option<usize>, Halt> {
    cancel.check()?;
    require_sta()?;
    let owner_hwnd = HWND(owner as *mut _);
    let Some(menu) = build(folder, names, app_items, owner_hwnd)? else {
        return Ok(None);
    };
    register_host();
    // SAFETY: the window is made, used and destroyed on this thread; the menu outlives it.
    unsafe {
        // Owned by the main window: its active look stays, and no taskbar button appears.
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            HOST_CLASS,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            (!owner_hwnd.is_invalid()).then_some(owner_hwnd),
            None,
            None,
            None,
        )
        .map_err(|e| located(folder, win32_code(e.code().0)))?;
        ACTIVE.with(|a| *a.borrow_mut() = Some(menu.shell.clone()));
        // KB135788: without this a click outside does not close the menu; the WM_NULL after
        // lets the menu loop unwind fully.
        let _ = SetForegroundWindow(host);
        let id = TrackPopupMenuEx(
            menu.popup,
            TPM_RETURNCMD.0 | TPM_RIGHTBUTTON.0,
            at.0,
            at.1,
            host,
            None,
        )
        .0 as u32;
        let _ = PostMessageW(Some(host), WM_NULL, WPARAM(0), LPARAM(0));
        let result = match choice(id) {
            Choice::Dismissed => Ok(None),
            Choice::App(i) => Ok(Some(i)),
            Choice::Shell(id) => {
                let info = invoke_info(id, at, owner);
                menu.shell
                    .InvokeCommand(
                        (&info as *const CMINVOKECOMMANDINFOEX).cast::<CMINVOKECOMMANDINFO>(),
                    )
                    .map(|()| None)
                    .map_err(|e| located(folder, win32_code(e.code().0)))
            }
        };
        ACTIVE.with(|a| *a.borrow_mut() = None);
        // Only after InvokeCommand: a running verb pumps nested menus through this window.
        let _ = DestroyWindow(host);
        result.map_err(Halt::Failed)
    }
}

struct Menu {
    shell: IContextMenu,
    popup: HMENU,
}

impl Drop for Menu {
    fn drop(&mut self) {
        // SAFETY: the popup came from CreatePopupMenu and is destroyed once.
        let _ = unsafe { DestroyMenu(self.popup) };
    }
}

impl Menu {
    fn row(&self, i: i32) -> MenuRow {
        // SAFETY: `i` is a position inside the live popup; buffers are local and sized.
        unsafe {
            let state = GetMenuState(self.popup, i as u32, MF_BYPOSITION);
            let id = GetMenuItemID(self.popup, i);
            let mut text = [0u16; 256];
            let n = GetMenuStringW(self.popup, i as u32, Some(&mut text), MF_BYPOSITION);
            let label = String::from_utf16_lossy(&text[..n.max(0) as usize]);
            let verb = (SHELL_FIRST..=SHELL_LAST).contains(&id).then(|| {
                let mut verb = [0u16; 256];
                self.shell
                    .GetCommandString(
                        (id - SHELL_FIRST) as usize,
                        GCS_VERBW,
                        None,
                        PSTR(verb.as_mut_ptr().cast()),
                        verb.len() as u32,
                    )
                    .ok()
                    .map(|()| String::from_utf16_lossy(until_nul(&verb)))
                    .filter(|v| !v.is_empty())
            });
            MenuRow {
                id: (id != u32::MAX).then_some(id),
                label,
                verb: verb.flatten(),
                separator: state & MF_SEPARATOR.0 != 0,
            }
        }
    }
}

/// The folder bound through the desktop and the names parsed in it. A name may be a path
/// below the folder (search results, spec 07 §5.7): the shell parses it to the item there.
/// A name that no longer parses is skipped: a just-deleted file still selected must not stop
/// the menu for the live ones.
///
/// # Safety
/// COM calls on an STA.
unsafe fn items(
    folder: &Location,
    names: &[WStr],
    owner: HWND,
) -> Result<(IShellFolder, Vec<Pidl>), Failure> {
    let fail = |hr: HRESULT| {
        located(
            folder,
            win32_code(if hr.0 == 0 { E_UNEXPECTED } else { hr.0 }),
        )
    };
    let path = os_path(folder);
    let desktop = SHGetDesktopFolder().map_err(|e| fail(e.code()))?;
    let mut raw: *mut ITEMIDLIST = std::ptr::null_mut();
    desktop
        .ParseDisplayName(
            HWND::default(),
            None,
            PCWSTR(path.as_ptr()),
            None,
            &mut raw,
            std::ptr::null_mut(),
        )
        .map_err(|e| fail(e.code()))?;
    let folder_pidl = Pidl(raw);
    let shell_folder: IShellFolder = desktop
        .BindToObject(folder_pidl.0, None)
        .map_err(|e| fail(e.code()))?;
    let children: Vec<Pidl> = names
        .iter()
        .filter_map(|n| {
            let name: Vec<u16> = n.units().iter().copied().chain([0]).collect();
            let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
            shell_folder
                .ParseDisplayName(
                    owner,
                    None,
                    PCWSTR(name.as_ptr()),
                    None,
                    &mut child,
                    std::ptr::null_mut(),
                )
                .ok()
                .filter(|()| !child.is_null())
                .map(|()| Pidl(child))
        })
        .collect();
    Ok((shell_folder, children))
}

/// The paths the shell takes `names` in `folder` to be, as its menu would act on them.
/// Must be called on an STA.
pub fn targets(folder: &Location, names: &[WStr], cancel: &Cancel) -> Result<Vec<Vec<u16>>, Halt> {
    cancel.check()?;
    require_sta()?;
    // SAFETY: COM calls on this STA; the PIDLs outlive the data object's making.
    unsafe {
        let (shell_folder, children) = items(folder, names, HWND::default())?;
        if children.is_empty() {
            return Ok(Vec::new());
        }
        let list: Vec<*const ITEMIDLIST> = children.iter().map(|p| p.0.cast_const()).collect();
        let data: IDataObject = shell_folder
            .GetUIObjectOf(HWND::default(), &list, None)
            .map_err(|e| Halt::Failed(located(folder, win32_code(e.code().0))))?;
        Ok(dropped_paths(&data))
    }
}

/// The folder and names as `items` gives them, the menu object and the popup with the app
/// items on top. `None` when names were given and none parsed (a selection whose files were
/// all just deleted): no menu, not the background one instead.
fn build(
    folder: &Location,
    names: &[WStr],
    app_items: &[String],
    owner: HWND,
) -> Result<Option<Menu>, Failure> {
    let fail = |hr: HRESULT| {
        located(
            folder,
            win32_code(if hr.0 == 0 { E_UNEXPECTED } else { hr.0 }),
        )
    };
    // SAFETY: COM calls on an STA; PIDLs are freed by their guards after the menu object
    // holds what it needs; the PIDL array is a plain C array of pointers, as the shell
    // dereferences it.
    unsafe {
        let (shell_folder, children) = items(folder, names, owner)?;
        if !names.is_empty() && children.is_empty() {
            return Ok(None);
        }
        let shell: IContextMenu = if children.is_empty() {
            shell_folder.CreateViewObject(owner)
        } else {
            let list: Vec<*const ITEMIDLIST> = children.iter().map(|p| p.0.cast_const()).collect();
            shell_folder.GetUIObjectOf(owner, &list, None)
        }
        .map_err(|e| fail(e.code()))?;
        let popup = CreatePopupMenu().map_err(|_| fail(HRESULT(E_UNEXPECTED)))?;
        let menu = Menu { shell, popup };
        let hr = menu
            .shell
            .QueryContextMenu(popup, 0, SHELL_FIRST, SHELL_LAST, CMF_NORMAL);
        if hr.is_err() {
            return Err(fail(hr));
        }
        if !app_items.is_empty() {
            // Inserted at the top, last first: app items in order, a separator, then the shell.
            let _ = InsertMenuW(popup, 0, MF_BYPOSITION | MF_SEPARATOR, 0, PCWSTR::null());
            for (i, item) in app_items.iter().enumerate().rev() {
                let text: Vec<u16> = item.encode_utf16().chain([0]).collect();
                let _ = InsertMenuW(
                    popup,
                    0,
                    MF_BYPOSITION | MF_STRING,
                    app_item_id(i) as usize,
                    PCWSTR(text.as_ptr()),
                );
            }
        }
        Ok(Some(menu))
    }
}

thread_local! {
    /// The menu whose owner-draw messages the host window forwards; one per thread, as a
    /// thread has one modal menu loop at a time.
    static ACTIVE: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}

fn register_host() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let class = WNDCLASSW {
            lpfnWndProc: Some(host_proc),
            lpszClassName: HOST_CLASS,
            ..Default::default()
        };
        // SAFETY: the class name and procedure are statics; a failed registration (already
        // registered) is ignored as the window creation reports any real problem.
        let _ = unsafe { RegisterClassW(&class) };
    });
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if forwards(msg) {
        // A panic must not unwind into the menu loop.
        let handled = catch_unwind(AssertUnwindSafe(|| {
            let menu = ACTIVE.with(|a| a.borrow().clone())?;
            forward(&menu, msg, wparam, lparam)
        }));
        if let Ok(Some(result)) = handled {
            return result;
        }
    }
    // SAFETY: the arguments are the ones this window procedure received.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// `IContextMenu3` first, whose answer is returned; then `IContextMenu2`, which cannot answer
/// `WM_MENUCHAR` and so gives 0. These are the same COM object as the menu: `cast` takes its
/// own reference and drops it.
fn forward(menu: &IContextMenu, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    // SAFETY: plain COM calls with the message's own arguments.
    unsafe {
        if let Ok(menu3) = menu.cast::<IContextMenu3>() {
            let mut result = LRESULT(0);
            return menu3
                .HandleMenuMsg2(msg, wparam, lparam, Some(&mut result))
                .ok()
                .map(|()| result);
        }
        let menu2 = menu.cast::<IContextMenu2>().ok()?;
        menu2
            .HandleMenuMsg(msg, wparam, lparam)
            .ok()
            .map(|()| LRESULT(0))
    }
}
