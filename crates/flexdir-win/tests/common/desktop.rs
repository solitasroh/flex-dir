//! A desktop of its own, so windows a test makes never reach the user's: they are created
//! hidden on a separate desktop, from a thread attached to it, and messages go to them
//! directly. Nothing here shows a window on the user's desktop or takes the foreground.
use std::sync::mpsc;
use std::time::Duration;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, CreateDesktopW, SetThreadDesktop, DESKTOP_CONTROL_FLAGS, HDESK,
};

/// GENERIC_ALL: the test makes windows there and reads them.
const DESKTOP_ACCESS: u32 = 0x1000_0000;

pub struct Desktop {
    handle: HDESK,
}

impl Desktop {
    pub fn new(tag: &str) -> Desktop {
        let name = format!("flexdir-win-test-{}-{tag}", std::process::id());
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
        Desktop { handle }
    }

    /// Runs `f` on a thread attached to this desktop; panics when it takes longer than
    /// `limit`, so a hung window test fails instead of hanging the run.
    pub fn on<T: Send + 'static>(
        &self,
        limit: Duration,
        f: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        let raw = self.handle.0 as isize;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: the desktop stays open until `Desktop` drops, after this thread
            // answered or was given up on; the thread has no windows yet.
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
