//! A desktop of its own for tests that need the real window. Nothing here touches the
//! user's desktop: the app is created on a separate one, and the test reads it from a thread
//! attached to that desktop. `SendInput` only works on the input desktop, so it is not used.
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::core::{BOOL, BSTR, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, HWND, LPARAM, POINT, RECT, WAIT_TIMEOUT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, MonitorFromPoint, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, SetThreadDesktop, DESKTOP_CONTROL_FLAGS, HDESK,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, CreateProcessW, GetCurrentThreadId, GetExitCodeProcess, ResumeThread,
    TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_SUSPENDED,
    CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, STARTUPINFOW,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationInvokePattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, TreeScope_Descendants,
    UIA_AutomationIdPropertyId, UIA_InvokePatternId, UIA_SelectionItemPatternId,
    UIA_TogglePatternId,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardState, SetKeyboardState};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, FindWindowW, GetClientRect, GetWindowRect, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, IsZoomed, PostMessageW, SendMessageW, SetWindowPos, MINMAXINFO,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, WM_CLOSE, WM_GETMINMAXINFO, WM_KEYDOWN, WM_KEYUP,
};

/// GENERIC_ALL: the test creates windows' owner process there and reads them.
const DESKTOP_ACCESS: u32 = 0x1000_0000;
/// PW_RENDERFULLCONTENT: without it a window drawn off the GDI path captures black.
const FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Polls `f` until it yields or `limit` passes.
pub fn wait_for<T>(limit: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if Instant::now() > deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub struct Desktop {
    handle: HDESK,
    name: String,
}

/// The monitors the calling thread's desktop has: rectangle (left, top, width, height) in
/// physical pixels and DPI.
pub fn monitors() -> Vec<((i32, i32, i32, i32), u32)> {
    see_real_pixels();
    unsafe extern "system" fn each(
        monitor: HMONITOR,
        _: HDC,
        rect: *mut RECT,
        found: LPARAM,
    ) -> BOOL {
        // SAFETY: `found` is the vector below and `rect` the OS's, both alive for the call.
        unsafe {
            let found = &mut *(found.0 as *mut Vec<((i32, i32, i32, i32), u32)>);
            let r = *rect;
            let (mut dpi, mut _y) = (0u32, 0u32);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut _y);
            found.push(((r.left, r.top, r.right - r.left, r.bottom - r.top), dpi));
        }
        true.into()
    }
    let mut found: Vec<((i32, i32, i32, i32), u32)> = Vec::new();
    // SAFETY: the callback reads the vector only during the call.
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(each),
            LPARAM(&mut found as *mut Vec<_> as isize),
        );
    }
    found
}

/// The work area (left, top, width, height) of the monitor nearest a point, in physical
/// pixels: what a maximized window fills.
pub fn work_area((x, y): (i32, i32)) -> (i32, i32, i32, i32) {
    see_real_pixels();
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: plain values and a local out structure of the size it names.
    let _ = unsafe {
        GetMonitorInfoW(
            MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
            &mut info,
        )
    };
    let r = info.rcWork;
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// Makes the test process see the pixels the app draws. Without it the OS hands this
/// process every rectangle, capture and DPI of the app's window scaled down to 96 DPI.
fn see_real_pixels() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: takes a constant; set once, before this process asks about any window.
    ONCE.call_once(|| unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            .expect("see real pixels");
    });
}

impl Desktop {
    pub fn new(tag: &str) -> Desktop {
        see_real_pixels();
        let name = format!("flexdir-test-{}-{tag}", std::process::id());
        // SAFETY: the name outlives the call; the handle is closed in `drop`.
        let handle = unsafe {
            CreateDesktopW(
                &HSTRING::from(name.as_str()),
                PCWSTR::null(),
                None,
                DESKTOP_CONTROL_FLAGS(0),
                DESKTOP_ACCESS,
                None,
            )
        }
        .expect("create a desktop");
        Desktop { handle, name }
    }

    /// Starts `exe` on this desktop, in a job that dies with the test process.
    pub fn launch(&self, exe: &str, args: &[&str], env: &[(&str, &str)]) -> Process {
        let mut command = format!("\"{exe}\"");
        for arg in args {
            command.push_str(&format!(" \"{arg}\""));
        }
        let mut command = wide(&command);
        let mut desktop = wide(&format!("WinSta0\\{}", self.name));
        let mut block: Vec<u16> = Vec::new();
        let inherited = std::env::vars().filter(|(k, _)| env.iter().all(|(name, _)| name != k));
        let added = env.iter().map(|(k, v)| (k.to_string(), v.to_string()));
        for (k, v) in inherited.chain(added) {
            block.extend(format!("{k}={v}").encode_utf16());
            block.push(0);
        }
        block.push(0);

        let startup = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desktop.as_mut_ptr()),
            ..Default::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: every buffer outlives its call. The process starts suspended so it is in
        // the job before it runs a single instruction.
        unsafe {
            let job = CreateJobObjectW(None, PCWSTR::null()).expect("create a job");
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .expect("set the job to kill on close");
            CreateProcessW(
                &HSTRING::from(exe),
                Some(PWSTR(command.as_mut_ptr())),
                None,
                None,
                false,
                CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
                Some(block.as_ptr().cast()),
                PCWSTR::null(),
                &startup,
                &mut info,
            )
            .expect("start the app");
            AssignProcessToJobObject(job, info.hProcess).expect("put the app in the job");
            ResumeThread(info.hThread);
            let _ = CloseHandle(info.hThread);
            Process {
                handle: info.hProcess,
                job,
                pid: info.dwProcessId,
            }
        }
    }

    /// Runs `f` on a thread attached to this desktop. Panics when it takes longer than
    /// `limit`: a hung window test must fail, not hang the run.
    pub fn on<T: Send + 'static>(
        &self,
        limit: Duration,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let raw = self.handle.0 as isize;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: the desktop handle stays open until `Desktop` drops, after this
            // thread answered or was given up on; the thread has no windows yet.
            unsafe { SetThreadDesktop(HDESK(raw as *mut _)) }.expect("attach to the desktop");
            let _ = tx.send(f());
        });
        match rx.recv_timeout(limit) {
            Ok(v) => v,
            Err(mpsc::RecvTimeoutError::Timeout) => panic!("not done within {limit:?}"),
            Err(mpsc::RecvTimeoutError::Disconnected) => panic!("the desktop thread panicked"),
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // SAFETY: the handle came from `CreateDesktopW` and is closed once.
        let _ = unsafe { CloseDesktop(self.handle) };
    }
}

pub struct Process {
    handle: HANDLE,
    job: HANDLE,
    pub pid: u32,
}

impl Process {
    pub fn is_running(&self) -> bool {
        // SAFETY: our own open process handle.
        unsafe { WaitForSingleObject(self.handle, 0) == WAIT_TIMEOUT }
    }

    /// The exit code once the process has ended by itself; `None` when it has not within
    /// `limit`.
    pub fn wait_exit(&self, limit: Duration) -> Option<u32> {
        let mut code = 0u32;
        // SAFETY: our own open process handle and a local out value.
        unsafe {
            if WaitForSingleObject(self.handle, limit.as_millis() as u32) == WAIT_TIMEOUT {
                return None;
            }
            GetExitCodeProcess(self.handle, &mut code).ok()?;
        }
        Some(code)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: handles from `launch`, closed once; closing the job kills what is left.
        unsafe {
            let _ = TerminateProcess(self.handle, 0);
            WaitForSingleObject(self.handle, 5000);
            let _ = CloseHandle(self.handle);
            let _ = CloseHandle(self.job);
        }
    }
}

/// A window handle as a number, so it can cross threads.
#[derive(Clone, Copy)]
pub struct Window(isize);

impl Window {
    fn hwnd(self) -> HWND {
        HWND(self.0 as *mut _)
    }

    /// The top-level window titled `title` that belongs to process `pid`, on the calling
    /// thread's desktop.
    pub fn of(pid: u32, title: &str) -> Option<Window> {
        // SAFETY: the title outlives the call; the out pointer is a local.
        unsafe {
            let hwnd = FindWindowW(PCWSTR::null(), &HSTRING::from(title)).ok()?;
            let mut owner = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            (owner == pid).then_some(Window(hwnd.0 as isize))
        }
    }

    /// A window of class `class` that belongs to process `pid`, hidden ones included.
    pub fn of_class(pid: u32, class: &str) -> Option<Window> {
        let class = HSTRING::from(class);
        let mut after = None;
        loop {
            // SAFETY: the class name outlives the calls; the out pointer is a local.
            unsafe {
                let hwnd = FindWindowExW(None, after, &class, PCWSTR::null()).ok()?;
                let mut owner = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut owner));
                if owner == pid {
                    return Some(Window(hwnd.0 as isize));
                }
                after = Some(hwnd);
            }
        }
    }

    /// The handle's value: the same window has the same one.
    pub fn id(self) -> isize {
        self.0
    }

    /// Left, top, width and height on the screen, in physical pixels.
    pub fn rect(self) -> (i32, i32, i32, i32) {
        let mut rect = RECT::default();
        // SAFETY: a local out structure.
        unsafe { GetWindowRect(self.hwnd(), &mut rect) }.expect("the window has a rectangle");
        (
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
        )
    }

    /// A message with no pointers, put in the window's own queue.
    pub fn post(self, msg: u32, lparam: isize) {
        // SAFETY: a posted message with no pointers.
        unsafe { PostMessageW(Some(self.hwnd()), msg, WPARAM(0), LPARAM(lparam)) }
            .expect("post a message");
    }

    /// A message with no pointers, answered by the window's own procedure before this
    /// returns.
    pub fn send(self, msg: u32, wparam: usize, lparam: isize) -> isize {
        // SAFETY: a sent message with no pointers.
        unsafe { SendMessageW(self.hwnd(), msg, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
    }

    /// The least size the window lets a drag of its edge make it: its own answer to
    /// `WM_GETMINMAXINFO`, whose structure the OS carries to the window's process and back.
    pub fn least_size(self) -> (i32, i32) {
        let mut info = MINMAXINFO::default();
        self.send(WM_GETMINMAXINFO, 0, &mut info as *mut MINMAXINFO as isize);
        (info.ptMinTrackSize.x, info.ptMinTrackSize.y)
    }

    pub fn dpi(self) -> u32 {
        // SAFETY: takes a handle value only.
        unsafe { GetDpiForWindow(self.hwnd()) }
    }

    /// A key pressed and let go while another is held, as the window's procedure gets them
    /// from the keyboard. The held key is put down in the key state this thread shares with
    /// the window's for the length of the call, on this desktop only; nothing is sent to
    /// the input desktop.
    pub fn chord(self, held: u16, vk: u16, scan_code: u8) {
        let down = 1 | isize::from(scan_code) << 16;
        let up = down | 1 << 30 | 1 << 31;
        // SAFETY: both threads are on this desktop; the buffers are locals of the size the
        // calls want; the threads are detached again before returning.
        unsafe {
            let (me, ui) = (
                GetCurrentThreadId(),
                GetWindowThreadProcessId(self.hwnd(), None),
            );
            assert!(
                AttachThreadInput(me, ui, true).as_bool(),
                "share the key state"
            );
            let mut keys = [0u8; 256];
            GetKeyboardState(&mut keys).expect("read the key state");
            let rest = keys[usize::from(held)];
            keys[usize::from(held)] = 0x80;
            SetKeyboardState(&keys).expect("hold the key");
            self.send(WM_KEYDOWN, usize::from(held), 1);
            self.send(WM_KEYDOWN, usize::from(vk), down);
            self.send(WM_KEYUP, usize::from(vk), up);
            keys[usize::from(held)] = rest;
            SetKeyboardState(&keys).expect("let the key go");
            self.send(WM_KEYUP, usize::from(held), 1 | 1 << 30 | 1 << 31);
            let _ = AttachThreadInput(me, ui, false);
        }
    }

    /// What `PrintWindow` captures of a rectangle of the screen (left, top, width, height),
    /// row by row; the part outside the window is left out.
    pub fn pixels(self, rect: (i32, i32, i32, i32)) -> Vec<u32> {
        let (left, top, _, _) = self.rect();
        let (w, h, pixels) = self.capture();
        let (x0, y0) = (rect.0 - left, rect.1 - top);
        let rows = y0.max(0)..(y0 + rect.3).min(h);
        let columns = x0.max(0)..(x0 + rect.2).min(w);
        rows.flat_map(|y| columns.clone().map(move |x| (y * w + x) as usize))
            .map(|at| pixels[at])
            .collect()
    }

    /// The colour `PrintWindow` captures at a point of the screen.
    pub fn colour_at(self, x: i32, y: i32) -> Option<u32> {
        let (left, top, _, _) = self.rect();
        let (w, h, pixels) = self.capture();
        let (x, y) = (x - left, y - top);
        let inside = x >= 0 && y >= 0 && x < w && y < h;
        inside.then(|| pixels[(y * w + x) as usize])
    }

    pub fn is_maximized(self) -> bool {
        // SAFETY: takes a handle value only.
        unsafe { IsZoomed(self.hwnd()) }.as_bool()
    }

    pub fn exists(self) -> bool {
        // SAFETY: takes a handle value only.
        unsafe { IsWindow(Some(self.hwnd())) }.as_bool()
    }

    pub fn is_visible(self) -> bool {
        // SAFETY: takes a handle value only.
        unsafe { IsWindowVisible(self.hwnd()) }.as_bool()
    }

    pub fn post_close(self) {
        // SAFETY: a posted message with no pointers.
        unsafe { PostMessageW(Some(self.hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0)) }
            .expect("post WM_CLOSE");
    }

    /// A key press and release as messages in the window's own queue, the way its window
    /// procedure gets them from the keyboard. Not `SendInput`: nothing reaches the input
    /// desktop.
    pub fn post_key(self, vk: u16, scan_code: u8) {
        let down = 1 | isize::from(scan_code) << 16;
        let up = down | 1 << 30 | 1 << 31;
        // SAFETY: posted messages with no pointers.
        unsafe {
            for (msg, lparam) in [(WM_KEYDOWN, down), (WM_KEYUP, up)] {
                PostMessageW(
                    Some(self.hwnd()),
                    msg,
                    WPARAM(usize::from(vk)),
                    LPARAM(lparam),
                )
                .expect("post a key message");
            }
        }
    }

    /// How many different colours `PrintWindow` captures: 1 means nothing was painted.
    pub fn distinct_colors(self) -> usize {
        let (_, _, mut pixels) = self.capture();
        pixels.sort_unstable();
        pixels.dedup();
        pixels.len()
    }

    /// The colour (`0xRRGGBB`) `PrintWindow` captures at a point counted from the window's
    /// bottom-right corner.
    pub fn colour_from_corner(self, left_of: i32, above: i32) -> Option<u32> {
        let (w, h, pixels) = self.capture();
        let (x, y) = (w - left_of, h - above);
        let inside = x >= 0 && y >= 0 && x < w && y < h;
        inside.then(|| pixels[(y * w + x) as usize])
    }

    /// The client area on the screen: left, top, width, height in physical pixels.
    pub fn client(self) -> (i32, i32, i32, i32) {
        let mut rect = RECT::default();
        let mut origin = POINT::default();
        // SAFETY: locals as out pointers.
        unsafe {
            GetClientRect(self.hwnd(), &mut rect).expect("the window has a client area");
            let _ = ClientToScreen(self.hwnd(), &mut origin);
        }
        (origin.x, origin.y, rect.right, rect.bottom)
    }

    /// Moves the window's top-left corner to a point of the screen, its size untouched.
    pub fn move_to(self, x: i32, y: i32) {
        // SAFETY: a window handle and plain values.
        unsafe {
            SetWindowPos(
                self.hwnd(),
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )
        }
        .expect("move the window");
    }

    /// Width, height and the pixels of the window as `PrintWindow` draws it, row by row.
    fn capture(self) -> (i32, i32, Vec<u32>) {
        let (w, h, pixels) = self.argb();
        (w, h, pixels.into_iter().map(|p| p & 0x00ff_ffff).collect())
    }

    /// Saves what `PrintWindow` draws as `name`.png in the folder `FLEXDIR_SHOTS` names, when
    /// the run names one.
    pub fn save(self, name: &str) {
        let Some(dir) = std::env::var_os("FLEXDIR_SHOTS") else {
            return;
        };
        let (w, h, pixels) = self.argb();
        let rgba: Vec<u8> = pixels
            .iter()
            .flat_map(|p| {
                let [b, g, r, a] = p.to_le_bytes();
                [r, g, b, a]
            })
            .collect();
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("the pictures' directory");
        let png = crate::png::encode(w as u32, h as u32, &rgba);
        std::fs::write(dir.join(format!("{name}.png")), png).expect("the picture");
    }

    /// Width, height and the pixels of the window as `PrintWindow` draws it, row by row, as
    /// `0xAARRGGBB`.
    pub fn argb(self) -> (i32, i32, Vec<u32>) {
        // SAFETY: GDI objects made here are released here; `bits` is valid for `w * h`
        // pixels while the bitmap lives.
        unsafe {
            let mut rect = RECT::default();
            GetWindowRect(self.hwnd(), &mut rect).expect("the window has a rectangle");
            let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .expect("a bitmap to print into");
            let previous = SelectObject(dc, bitmap.into());
            let _ = PrintWindow(self.hwnd(), dc, FULL_CONTENT);
            let pixels = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
            SelectObject(dc, previous);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            (w, h, pixels)
        }
    }
}

/// UI Automation, read-only: names of elements found by `accessible-id`.
pub struct Uia {
    automation: IUIAutomation,
    root: IUIAutomationElement,
}

impl Uia {
    pub fn of(window: Window) -> Option<Uia> {
        // SAFETY: COM calls on this thread's apartment with live arguments.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let automation: IUIAutomation =
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let root = automation.ElementFromHandle(window.hwnd()).ok()?;
            Some(Uia { automation, root })
        }
    }

    /// Every element whose AutomationId is `id` with its name, top to bottom on screen.
    fn found(&self, id: &str) -> Vec<(String, IUIAutomationElement)> {
        // SAFETY: COM calls with live arguments; a failed call reads as "nothing there".
        unsafe {
            let wanted = VARIANT::from(BSTR::from(id));
            let Ok(condition) = self
                .automation
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, &wanted)
            else {
                return Vec::new();
            };
            let Ok(found) = self.root.FindAll(TreeScope_Descendants, &condition) else {
                return Vec::new();
            };
            let mut named: Vec<(i32, String, IUIAutomationElement)> =
                (0..found.Length().unwrap_or(0))
                    .filter_map(|i| found.GetElement(i).ok())
                    .filter_map(|e| {
                        let top = e.CurrentBoundingRectangle().ok()?.top;
                        Some((top, e.CurrentName().ok()?.to_string(), e))
                    })
                    .collect();
            named.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
            named.into_iter().map(|(_, name, e)| (name, e)).collect()
        }
    }

    /// Names of every element whose AutomationId is `id`, top to bottom on screen.
    pub fn names(&self, id: &str) -> Vec<String> {
        self.found(id).into_iter().map(|(name, _)| name).collect()
    }

    /// Where the element `id` named `name` is on the screen: left, top, width, height in
    /// physical pixels.
    pub fn rect(&self, id: &str, name: &str) -> Option<(i32, i32, i32, i32)> {
        let (_, element) = self.found(id).into_iter().find(|(n, _)| n == name)?;
        // SAFETY: a COM call on a live element.
        let r = unsafe { element.CurrentBoundingRectangle() }.ok()?;
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }

    /// The default action of the element `id` named `name`, with no input sent: UI
    /// Automation's Invoke, or Toggle for an element that can be checked, or Select for a
    /// choice among several. False when there is no such element or it takes none of them.
    pub fn invoke(&self, id: &str, name: &str) -> bool {
        let Some((_, element)) = self.found(id).into_iter().find(|(n, _)| n == name) else {
            return false;
        };
        // SAFETY: COM calls on a live element.
        unsafe {
            let invoke = element
                .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .and_then(|pattern| pattern.Invoke());
            let toggle = || {
                element
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .and_then(|pattern| pattern.Toggle())
            };
            let select = || {
                let id = UIA_SelectionItemPatternId;
                element
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(id)
                    .and_then(|pattern| pattern.Select())
            };
            invoke.or_else(|_| toggle()).or_else(|_| select()).is_ok()
        }
    }
}
