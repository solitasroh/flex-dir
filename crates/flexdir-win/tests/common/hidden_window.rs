//! A hidden top-level test window, made on the calling thread's desktop.
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WNDCLASSW, WS_CAPTION, WS_POPUP, WS_THICKFRAME,
};

unsafe extern "system" fn plain(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the arguments are the ones this procedure received.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// A hidden top-level window at `(x, y, w, h)` on the calling thread's desktop.
pub struct Window(pub isize);

impl Window {
    /// Borderless: the client area is the whole window.
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Window {
        Window::styled(WS_POPUP, x, y, w, h)
    }

    /// With a caption and a sizing frame: the client area is inset from the window.
    pub fn framed(x: i32, y: i32, w: i32, h: i32) -> Window {
        Window::styled(WS_CAPTION | WS_THICKFRAME, x, y, w, h)
    }

    fn styled(style: WINDOW_STYLE, x: i32, y: i32, w: i32, h: i32) -> Window {
        let class = WNDCLASSW {
            lpfnWndProc: Some(plain),
            lpszClassName: w!("flexdir-win-test-window"),
            ..Default::default()
        };
        // SAFETY: static class name and procedure; registering twice fails harmlessly.
        unsafe {
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("flexdir-win-test-window"),
                w!("flexdir-win-test"),
                style,
                x,
                y,
                w,
                h,
                None,
                None,
                None,
                None,
            )
            .expect("create a test window");
            Window(hwnd.0 as isize)
        }
    }

    pub fn hwnd(&self) -> HWND {
        HWND(self.0 as *mut _)
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: our own window, destroyed on the thread that made it.
        let _ = unsafe { DestroyWindow(self.hwnd()) };
    }
}
