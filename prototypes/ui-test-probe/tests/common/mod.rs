#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use windows::core::{BSTR, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Threading::{
    CreateProcessW, OpenProcess, ResumeThread, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW,
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, PROCESS_TERMINATE, STARTUPINFOW,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, TreeScope_Descendants, UIA_AutomationIdPropertyId,
};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::Win32::System::Variant::VARIANT;

pub const EXE: &str = env!("CARGO_BIN_EXE_ui-test-probe");

static DPI: Once = Once::new();

pub fn dpi_aware() {
    DPI.call_once(|| unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    });
}

#[derive(Default, Clone)]
pub struct Opts {
    pub renderer: Option<&'static str>,
    pub pos: Option<(i32, i32)>,
    pub desktop: Option<String>,
    pub active: bool,
    pub ghost: Option<&'static str>,
}

pub struct App {
    pub hwnd: HWND,
    pub pid: u32,
    pub dir: PathBuf,
    process: HANDLE,
    job: HANDLE,
    done: Arc<AtomicBool>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn launch(o: Opts) -> App {
    dpi_aware();
    let dir = std::env::temp_dir().join(format!(
        "ui-test-probe-{}-{}",
        std::process::id(),
        Instant::now().elapsed().as_nanos() + rand_suffix()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let hwnd_file = dir.join("hwnd.txt");
    let log_file = dir.join("log.txt");
    let mut vars: Vec<(String, String)> = std::env::vars().filter(|(k, _)| !k.starts_with("PROBE_") && k != "SLINT_BACKEND").collect();
    vars.push(("PROBE_HWND_FILE".into(), hwnd_file.display().to_string()));
    vars.push(("PROBE_LOG_FILE".into(), log_file.display().to_string()));
    vars.push(("PROBE_SKIP_TASKBAR".into(), "1".into()));
    vars.push(("PROBE_FOCUS_LIST".into(), "1".into()));
    if !o.active {
        vars.push(("PROBE_INACTIVE".into(), "1".into()));
    }
    if let Some(r) = o.renderer {
        vars.push(("PROBE_RENDERER".into(), r.into()));
    }
    if let Some(g) = o.ghost {
        vars.push(("PROBE_GHOST".into(), g.into()));
    }
    if let Some((x, y)) = o.pos {
        vars.push(("PROBE_POS".into(), format!("{x},{y}")));
    }
    let mut env: Vec<u16> = Vec::new();
    for (k, v) in &vars {
        env.extend(format!("{k}={v}").encode_utf16());
        env.push(0);
    }
    env.push(0);

    let mut cmd = wide(&format!("\"{EXE}\""));
    let mut desk = o.desktop.as_deref().map(wide);
    let si = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        lpDesktop: desk.as_mut().map(|d| PWSTR(d.as_mut_ptr())).unwrap_or(PWSTR::null()),
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).unwrap();
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
        .unwrap();
        CreateProcessW(
            &HSTRING::from(EXE),
            Some(PWSTR(cmd.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            Some(env.as_ptr() as *const _),
            PCWSTR::null(),
            &si,
            &mut pi,
        )
        .unwrap();
        AssignProcessToJobObject(job, pi.hProcess).unwrap();
        ResumeThread(pi.hThread);
        let _ = CloseHandle(pi.hThread);

        let done = Arc::new(AtomicBool::new(false));
        let (flag, pid) = (done.clone(), pi.dwProcessId);
        std::thread::spawn(move || {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(90) {
                if flag.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(h, 9);
                let _ = CloseHandle(h);
            }
        });

        let mut app = App { hwnd: HWND::default(), pid: pi.dwProcessId, dir, process: pi.hProcess, job, done };
        let line = wait_for(Duration::from_secs(20), || std::fs::read_to_string(&hwnd_file).ok()).expect("app wrote its HWND");
        let hex = line.split_whitespace().next().unwrap().trim_start_matches("HWND=0x");
        app.hwnd = HWND(usize::from_str_radix(hex, 16).unwrap() as *mut _);
        app
    }
}

fn rand_suffix() -> u128 {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut h = RandomState::new().build_hasher();
    h.write_u8(0);
    h.finish() as u128
}

pub fn wait_for<T>(timeout: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return Some(v);
        }
        if start.elapsed() > timeout {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl App {
    pub fn state(&self) -> String {
        std::fs::read_to_string(self.dir.join("log.txt")).unwrap_or_default()
    }

    pub fn wait_state(&self, what: &str, timeout: Duration) -> Result<String, String> {
        wait_for(timeout, || {
            let s = self.state();
            s.contains(what).then_some(s)
        })
        .ok_or_else(|| self.state())
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        unsafe {
            let _ = TerminateProcess(self.process, 0);
            WaitForSingleObject(self.process, 5000);
            let _ = CloseHandle(self.process);
            let _ = CloseHandle(self.job);
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn uia() -> IUIAutomation {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap()
    }
}

pub fn find(u: &IUIAutomation, root: &IUIAutomationElement, id: &str, timeout: Duration) -> Option<IUIAutomationElement> {
    unsafe {
        let cond = u.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from(id))).unwrap();
        wait_for(timeout, || root.FindFirst(TreeScope_Descendants, &cond).ok())
    }
}

pub fn rect_of(e: &IUIAutomationElement) -> RECT {
    unsafe { e.CurrentBoundingRectangle().unwrap() }
}

pub struct Shot {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
    pub origin: (i32, i32),
    pub ok: bool,
}

impl Shot {
    pub fn at_screen(&self, x: i32, y: i32) -> (u8, u8, u8) {
        let (lx, ly) = (x - self.origin.0, y - self.origin.1);
        let v = self.px[(ly * self.w + lx) as usize];
        (((v >> 16) & 0xff) as u8, ((v >> 8) & 0xff) as u8, (v & 0xff) as u8)
    }

    pub fn distinct_colors(&self) -> usize {
        let mut v: Vec<u32> = self.px.iter().map(|p| p & 0xffffff).collect();
        v.sort_unstable();
        v.dedup();
        v.len()
    }
}

pub fn print_window(hwnd: HWND) -> Shot {
    unsafe {
        let mut wr = RECT::default();
        GetWindowRect(hwnd, &mut wr).unwrap();
        let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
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
        let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        let old = SelectObject(dc, bmp.into());
        let ok = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(2)).as_bool();
        let px = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec();
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        Shot { w, h, px, origin: (wr.left, wr.top), ok }
    }
}
