//! flex-dir. The window, the runtime behind it, the executor, the event loop.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod app {
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;
    use std::sync::Arc;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    use flexdir::exec::Exec;
    use flexdir::runtime::{Machine, Now, Runtime};
    use flexdir::ui::Main;
    use flexdir_core::item::UtcTicks;
    use flexdir_win::locale::{self, LocalZone};
    use flexdir_win::storage::{self, KnownKind};
    use flexdir_win::Cancel;
    use slint::ComponentHandle;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG};

    /// .NET ticks (100 ns since 0001-01-01) at the Unix epoch.
    const UNIX_EPOCH_TICKS: i64 = 621_355_968_000_000_000;

    struct Running {
        rt: Rc<Runtime>,
        exec: Arc<Exec>,
    }

    thread_local! {
        /// The UI thread's own: what a wake from an executor thread finds when it lands here.
        static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
    }

    /// One wake of the UI thread: the whole mailbox, then one synchronization.
    fn drain_mail() {
        let running = RUNNING.with(|r| {
            let r = r.borrow();
            r.as_ref().map(|r| (r.rt.clone(), r.exec.clone()))
        });
        if let Some((rt, exec)) = running {
            rt.dispatch_all(exec.take_mail());
        }
    }

    fn machine() -> Machine {
        let started = Instant::now();
        // SAFETY: both calls read a system setting and take no pointers.
        let (double_click_ms, drag) = unsafe {
            (
                GetDoubleClickTime(),
                (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)),
            )
        };
        Machine {
            culture: locale::culture(),
            tz: Box::new(LocalZone),
            clock: Box::new(move || {
                let since_epoch = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default();
                Now {
                    utc: UtcTicks(UNIX_EPOCH_TICKS + (since_epoch.as_nanos() / 100) as i64),
                    mono_ms: started.elapsed().as_millis() as u64,
                }
            }),
            double_click_ms,
            drag_threshold: (drag.0 as f32, drag.1 as f32),
            profile_folder: profile_folder(),
            state_folder: flexdir_win::files::state_dir(),
        }
    }

    /// The user's profile folder, asked once before the window exists.
    fn profile_folder() -> Option<flexdir_core::location::Location> {
        let known = storage::known_folders(&Cancel::new()).ok()?;
        let mut home = known.into_iter().filter(|f| f.kind == KnownKind::Home);
        home.next()?.at
    }

    pub fn run() -> Result<(), slint::PlatformError> {
        let ui = Main::new()?;
        let machine = machine();
        // The loop may be gone by the time a late reply wakes it; that wake has no one to
        // reach and nothing to lose.
        let exec = Arc::new(Exec::new(machine.state_folder.clone(), || {
            let _ = slint::invoke_from_event_loop(drain_mail);
        }));
        let submit = exec.clone();
        let rt = flexdir::start(&ui, machine, move |effect| submit.submit(effect));
        let bridge = rt.bridge().clone();
        RUNNING.with(|r| {
            *r.borrow_mut() = Some(Running {
                rt,
                exec: exec.clone(),
            })
        });

        // The first absolute path among the arguments opens in the tab (spec 06 §4).
        let folder = std::env::args()
            .skip(1)
            .find(|a| Path::new(a).is_absolute());
        if let Some(folder) = folder {
            ui.invoke_address_accepted(folder.into());
        }

        ui.show()?;
        // Hiding the window keeps its handle, so this happens once.
        let (owner, weak) = (exec.clone(), ui.as_weak());
        flexdir::window::attach_when_shown(&ui, &bridge, move |hwnd| {
            owner.set_owner(hwnd);
            if let Some(ui) = weak.upgrade() {
                ui.invoke_focus_list();
            }
        });
        slint::run_event_loop_until_quit()?;
        flexdir::window::detach();
        drop(bridge);
        RUNNING.with(|r| r.borrow_mut().take());
        exec.shutdown(Duration::from_secs(5));
        Ok(())
    }
}

#[cfg(windows)]
fn main() -> Result<(), slint::PlatformError> {
    app::run()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("flex-dir runs on Windows only");
}
