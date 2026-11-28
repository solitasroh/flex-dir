mod common;

use std::time::Duration;

use common::{find, launch, print_window, rect_of, uia, App, Opts};
use windows::core::BSTR;
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationValuePattern, UIA_InvokePatternId,
    UIA_ValuePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsWindow, IsWindowVisible, PostMessageW, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE, WM_CHAR,
    WM_CLOSE, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};

const OFF: (i32, i32) = (-12000, -12000);
const T: Duration = Duration::from_secs(10);
const ORANGE: (u8, u8, u8) = (0xff, 0x80, 0x00);

fn root(app: &App) -> (IUIAutomation, IUIAutomationElement) {
    let u = uia();
    let r = common::wait_for(T, || unsafe { u.ElementFromHandle(app.hwnd).ok() }).expect("ElementFromHandle within 10s");
    (u, r)
}

fn invoke(e: &IUIAutomationElement) -> Result<(), String> {
    unsafe {
        e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            .map_err(|x| format!("no Invoke pattern: {x}"))?
            .Invoke()
            .map_err(|x| x.to_string())
    }
}

fn value(e: &IUIAutomationElement) -> Option<String> {
    unsafe { e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|p| p.CurrentValue()).ok().map(|b| b.to_string()) }
}

fn name(e: &IUIAutomationElement) -> Option<String> {
    unsafe { e.CurrentName().ok().map(|b| b.to_string()) }
}

fn fg() -> windows::Win32::Foundation::HWND {
    unsafe { GetForegroundWindow() }
}

#[test]
fn m2_uia_reads_real_window_without_taking_foreground() {
    let before = fg();
    let app = launch(Opts { pos: Some(OFF), ..Default::default() });
    let (u, r) = root(&app);
    let addr = find(&u, &r, "addr", T).expect("addr via AutomationId (accessible-id)");
    assert_eq!(value(&addr).as_deref(), Some("C:/Users"));
    let status = find(&u, &r, "status", T).unwrap();
    let row = find(&u, &r, "row-2", T).unwrap();
    let btn = find(&u, &r, "mode-icons", T).unwrap();
    println!("status name={:?} value={:?}", name(&status), value(&status));
    println!("row-2 name={:?} rect={:?}", name(&row), rect_of(&row));
    println!("button name={:?}", name(&btn));
    assert!(name(&status).unwrap_or_default().starts_with("상태:") || value(&status).unwrap_or_default().starts_with("상태:"));
    assert_eq!(name(&row).as_deref(), Some("파일 2.txt"));
    assert_eq!(name(&btn).as_deref(), Some("큰 아이콘"));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(before, fg(), "launch inactive + UIA reads leave the foreground alone");
}

#[test]
fn m2_uia_actions_drive_app_but_take_foreground() {
    if std::env::var_os("PROBE_DISTURB").is_none() {
        println!("skipped: set PROBE_DISTURB=1 (UIA Invoke/SetValue makes the app the foreground window)");
        return;
    }
    let before = fg();
    let app = launch(Opts { pos: Some(OFF), ..Default::default() });
    let (u, r) = root(&app);
    let addr = find(&u, &r, "addr", T).unwrap();
    assert_eq!(before, fg());
    invoke(&find(&u, &r, "mode-icons", T).unwrap()).unwrap();
    app.wait_state("mode=1", T).unwrap();
    let after_invoke = fg();
    invoke(&find(&u, &r, "row-2", T).unwrap()).unwrap();
    app.wait_state("selected=2", T).unwrap();
    unsafe {
        let vp: IUIAutomationValuePattern = addr.GetCurrentPatternAs(UIA_ValuePatternId).unwrap();
        vp.SetValue(&BSTR::from("D:/uia")).unwrap();
    }
    app.wait_state("(주소칸 edited: D:/uia)", T).unwrap();
    println!("before={before:?} after Invoke={after_invoke:?} app={:?}", app.hwnd);
    assert_eq!(after_invoke, app.hwnd, "observed: a UIA action pattern call makes the app foreground");
}

#[test]
fn m2_close_request_hides_and_keeps_hwnd() {
    let app = launch(Opts { pos: Some(OFF), ..Default::default() });
    assert!(unsafe { IsWindowVisible(app.hwnd) }.as_bool());
    unsafe { PostMessageW(Some(app.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).unwrap() };
    app.wait_state("닫기 요청 1회", T).unwrap();
    common::wait_for(T, || (!unsafe { IsWindowVisible(app.hwnd) }.as_bool()).then_some(())).expect("hidden");
    assert!(unsafe { IsWindow(Some(app.hwnd)) }.as_bool(), "same HWND still alive");
}

fn client_center(app: &App, e: &IUIAutomationElement) -> LPARAM {
    let rc = rect_of(e);
    let mut p = POINT { x: (rc.left + rc.right) / 2, y: (rc.top + rc.bottom) / 2 };
    unsafe {
        let _ = ScreenToClient(app.hwnd, &mut p);
    }
    LPARAM(((p.y as u32 as isize) << 16) | (p.x as u32 as isize & 0xffff))
}

fn post(app: &App, msg: u32, w: usize, l: LPARAM) {
    unsafe { PostMessageW(Some(app.hwnd), msg, WPARAM(w), l).unwrap() };
}

fn post_click(app: &App, at: LPARAM) {
    post(app, WM_MOUSEMOVE, 0, at);
    post(app, WM_LBUTTONDOWN, 1, at);
    post(app, WM_LBUTTONUP, 0, at);
}

fn post_key(app: &App, vk: u16, ch: Option<char>) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MapVirtualKeyW, MAPVK_VK_TO_VSC};
    let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) };
    let down = LPARAM(1 | ((scan as isize) << 16));
    let up = LPARAM(1 | ((scan as isize) << 16) | (1 << 30) | (1 << 31));
    post(app, WM_KEYDOWN, vk as usize, down);
    if let Some(c) = ch {
        post(app, WM_CHAR, c as usize, down);
    }
    post(app, WM_KEYUP, vk as usize, up);
}

#[test]
fn m3b_posted_messages_reach_slint_without_focus() {
    let before = fg();
    let app = launch(Opts { pos: Some(OFF), ..Default::default() });
    let (u, r) = root(&app);
    let row3 = find(&u, &r, "row-3", T).unwrap();
    post_click(&app, client_center(&app, &row3));
    let click = app.wait_state("selected=3", T);
    post_key(&app, 0x51, Some('q'));
    let q = app.wait_state("타이핑 검색 'q'", Duration::from_secs(3));
    post_key(&app, 0x75, None);
    let f6 = app.wait_state("F6 [U+F709] : 창 capture", Duration::from_secs(3));
    post_key(&app, 0x11, None);
    post_key(&app, 0x4C, Some('\u{c}'));
    std::thread::sleep(Duration::from_millis(300));
    let ctrl_l = app.state().lines().filter(|l| l.contains("U+000C") || l.contains("'l'") || l.contains("Ctrl+")).map(String::from).collect::<Vec<_>>();
    let at = client_center(&app, &row3);
    post_click(&app, at);
    post_click(&app, at);
    let dbl = app.wait_state("rename-row=3", Duration::from_secs(3));
    std::thread::sleep(Duration::from_millis(300));
    let zone_line = app.state().lines().find(|l| l.starts_with("zone=")).unwrap_or("").to_string();
    post_key(&app, 0x58, Some('x'));
    let typed = app.wait_state("(이름편집 edited: x)", Duration::from_secs(3));
    println!("click -> selected=3: {}", click.is_ok());
    println!("posted 'q' -> typing search: {}", q.is_ok());
    println!("posted F6 -> key event: {}", f6.is_ok());
    println!("posted Ctrl down + L/\\x0c -> {ctrl_l:?}");
    println!("posted double click -> rename: {}", dbl.is_ok());
    println!("after rename opened: {zone_line}");
    println!("posted 'x' in rename -> edited: {}", typed.is_ok());
    println!("--- state ---\n{}", app.state());
    assert!(click.is_ok(), "posted mouse click selects a row");
    assert!(q.is_ok(), "posted WM_KEYDOWN+WM_CHAR arrives as a text key event");
    assert!(f6.is_ok());
    assert!(dbl.is_ok(), "posted double click opens rename");
    assert!(typed.is_ok());
    assert!(zone_line.starts_with("zone=기타"), "real winit app shows the same changed-has-focus gap as headless: {zone_line}");
    assert_eq!(before, fg(), "posted input leaves the foreground alone");
}

fn pixel_at_row(app: &App, row: &IUIAutomationElement) -> ((u8, u8, u8), usize, bool) {
    let rc = rect_of(row);
    let shot = print_window(app.hwnd);
    if let Ok(dir) = std::env::var("PROBE_DUMP") {
        let mut bytes = format!("P6 {} {} 255\n", shot.w, shot.h).into_bytes();
        for v in &shot.px {
            bytes.extend_from_slice(&[(v >> 16) as u8, (v >> 8) as u8, *v as u8]);
        }
        std::fs::write(format!("{dir}/shot-{}.ppm", app.pid), bytes).unwrap();
    }
    (shot.at_screen(rc.right - 8, (rc.top + rc.bottom) / 2), shot.distinct_colors(), shot.ok)
}

fn select_by_post(app: &App, u: &IUIAutomation, r: &IUIAutomationElement, i: usize) -> IUIAutomationElement {
    let row = find(u, r, &format!("row-{i}"), T).unwrap();
    post_click(app, client_center(app, &row));
    app.wait_state(&format!("selected={i}"), T).unwrap();
    std::thread::sleep(Duration::from_millis(400));
    row
}

fn capture_case(o: Opts) -> String {
    let before = fg();
    let app = launch(o);
    let (u, r) = root(&app);
    let row2 = select_by_post(&app, &u, &r, 2);
    let (c2, colors, ok) = pixel_at_row(&app, &row2);
    let row5 = select_by_post(&app, &u, &r, 5);
    let (c5, _, _) = pixel_at_row(&app, &row5);
    let (c2b, _, _) = pixel_at_row(&app, &row2);
    let tracks = c2 == ORANGE && c5 == ORANGE && c2b != ORANGE;
    let (cloaked, alpha) = unsafe {
        use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
        use windows::Win32::UI::WindowsAndMessaging::{GetLayeredWindowAttributes, LAYERED_WINDOW_ATTRIBUTES_FLAGS};
        let mut c = 0u32;
        let _ = DwmGetWindowAttribute(app.hwnd, DWMWA_CLOAKED, &mut c as *mut _ as *mut _, 4);
        let mut a = 255u8;
        let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
        let _ = GetLayeredWindowAttributes(app.hwnd, None, Some(&mut a), Some(&mut flags));
        (c, if flags.0 & 2 != 0 { a } else { 255 })
    };
    let mut wr = windows::Win32::Foundation::RECT::default();
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(app.hwnd, &mut wr).unwrap() };
    format!(
        "PrintWindow ok={ok} colors={colors} row2={c2:02x?} row5={c5:02x?} row2-after={c2b:02x?} tracks-state={tracks} foreground-kept={} cloaked={cloaked} alpha={alpha} at=({},{})",
        before == fg(),
        wr.left,
        wr.top
    )
}

#[test]
fn m4_printwindow_offscreen_does_not_paint() {
    let sw = capture_case(Opts { pos: Some(OFF), renderer: Some("software"), ..Default::default() });
    let def = capture_case(Opts { pos: Some(OFF), ..Default::default() });
    println!("offscreen software: {sw}\noffscreen default(femtovg): {def}");
    assert!(sw.contains("tracks-state=false") && def.contains("tracks-state=false"));
}

#[test]
fn m4_printwindow_cloaked_onscreen_software() {
    let r = capture_case(Opts { pos: Some(OFF), renderer: Some("software"), ghost: Some("cloak"), ..Default::default() });
    println!("cloaked on-screen software: {r}");
    assert!(r.contains("tracks-state=true") && r.contains("foreground-kept=true") && !r.contains("cloaked=0 "), "{r}");
}

#[test]
fn m4_printwindow_cloaked_onscreen_default_renderer() {
    let r = capture_case(Opts { pos: Some(OFF), ghost: Some("cloak"), ..Default::default() });
    println!("cloaked on-screen default(femtovg): {r}");
    assert!(r.contains("tracks-state=true") && !r.contains("cloaked=0 "), "{r}");
}

#[test]
fn m4_printwindow_alpha1_onscreen_software() {
    let r = capture_case(Opts { pos: Some(OFF), renderer: Some("software"), ghost: Some("alpha"), ..Default::default() });
    println!("alpha=1 on-screen software: {r}");
    assert!(r.contains("tracks-state=true") && r.contains("alpha=1 "), "{r}");
}

#[test]
fn m4_printwindow_hidden_window_is_black() {
    let app = launch(Opts { pos: Some(OFF), renderer: Some("software"), ghost: Some("cloak"), ..Default::default() });
    let (u, r) = root(&app);
    let row2 = select_by_post(&app, &u, &r, 2);
    unsafe {
        let _ = ShowWindow(app.hwnd, SW_HIDE);
    }
    std::thread::sleep(Duration::from_millis(300));
    let (c, colors, ok) = pixel_at_row(&app, &row2);
    let row6 = find(&u, &r, "row-6", T);
    unsafe {
        let _ = ShowWindow(app.hwnd, SW_SHOWNOACTIVATE);
    }
    println!("hidden: PrintWindow ok={ok} pixel={c:02x?} colors={colors} UIA still finds row-6 while hidden={}", row6.is_some());
    assert_eq!(colors, 1, "hidden window captures as a single flat color");
}

#[test]
fn m2_uia_actions_and_printwindow_on_a_separate_desktop() {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, SetThreadDesktop, DESKTOP_CONTROL_FLAGS, HDESK};
    let before = fg();
    let name = format!("ui-test-probe-uia-{}", std::process::id());
    let desk = unsafe { CreateDesktopW(&HSTRING::from(name.as_str()), PCWSTR::null(), None, DESKTOP_CONTROL_FLAGS(0), 0x10000000, None).unwrap() };
    let app = launch(Opts { pos: Some((100, 100)), renderer: Some("software"), desktop: Some(format!("WinSta0\\{name}")), active: true, ..Default::default() });
    let (raw, hwnd, dir) = (desk.0 as isize, app.hwnd.0 as isize, app.dir.clone());
    let result = std::thread::spawn(move || -> Result<String, String> {
        unsafe { SetThreadDesktop(HDESK(raw as *mut _)) }.map_err(|e| e.to_string())?;
        let u = uia();
        let r = unsafe { u.ElementFromHandle(windows::Win32::Foundation::HWND(hwnd as *mut _)) }.map_err(|e| e.to_string())?;
        let row = find(&u, &r, "row-2", T).ok_or("row-2 not found")?;
        invoke(&row)?;
        let addr = find(&u, &r, "addr", T).ok_or("addr not found")?;
        unsafe {
            let vp: IUIAutomationValuePattern = addr.GetCurrentPatternAs(UIA_ValuePatternId).map_err(|e| e.to_string())?;
            vp.SetValue(&BSTR::from("D:/desk")).map_err(|e| e.to_string())?;
        }
        let state = common::wait_for(T, || {
            let s = std::fs::read_to_string(dir.join("log.txt")).unwrap_or_default();
            (s.contains("selected=2") && s.contains("D:/desk")).then_some(s)
        })
        .ok_or("state did not change")?;
        std::thread::sleep(Duration::from_millis(400));
        let rc = rect_of(&row);
        let shot = print_window(windows::Win32::Foundation::HWND(hwnd as *mut _));
        let px = shot.at_screen(rc.right - 8, (rc.top + rc.bottom) / 2);
        Ok(format!("pixel={px:02x?} colors={} desk-fg={:?}\n{state}", shot.distinct_colors(), unsafe { GetForegroundWindow() }))
    })
    .join()
    .unwrap();
    let after = fg();
    drop(app);
    unsafe {
        let _ = CloseDesktop(desk);
    }
    println!("{result:?}\nuser foreground kept: {}", before == after);
    let text = result.unwrap();
    assert!(text.starts_with("pixel=[ff, 80, 00]") || text.starts_with("pixel=(ff, 80, 00)"), "{text}");
    assert_eq!(before, after, "UIA actions on another desktop leave the user's foreground alone");
}
