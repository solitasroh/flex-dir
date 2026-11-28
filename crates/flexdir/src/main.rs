//! flex-dir. One resident process: the first run stays, later runs hand it their arguments
//! and end. The order of `main` and of `resident` is behavior (spec 06 §2, §10.2).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod app {
    use std::cell::RefCell;
    use std::ffi::OsString;
    use std::rc::Rc;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use flexdir::exec::{utc_now, Exec};
    use flexdir::runtime::{Machine, Now, Runtime};
    use flexdir::ui::Main;
    use flexdir::window::Host;
    use flexdir_core::command::{Command, MenuId};
    use flexdir_core::location::Location;
    use flexdir_core::msg::{Input, Life, Msg, Target};
    use flexdir_core::persist::PerfPoint;
    use flexdir_win::instance::{self, Gate, Primary};
    use flexdir_win::locale::{self, LocalZone};
    use flexdir_win::storage::{self, KnownKind};
    use flexdir_win::tray::{Tray, TrayEvent};
    use flexdir_win::{files, update, Cancel};
    use slint::ComponentHandle;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, FILETIME, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        CreateEventW, GetCurrentProcess, GetProcessTimes, WaitForSingleObject,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG};

    /// Switches for the automated tests only. They start this very executable on a desktop
    /// of their own, and it must not read or write the user's state folder, wake or feed
    /// the flex-dir the user is running, or put an icon in the user's notification area.
    /// Nothing but the tests sets them.
    mod test_only {
        /// The state folder to use instead of `%APPDATA%\flex-dir`; an absolute path.
        pub const STATE_DIR: &str = "FLEXDIR_TEST_STATE_DIR";
        /// The single-instance name (mutex and pipe) to use instead of the product's.
        pub const INSTANCE_NAME: &str = "FLEXDIR_TEST_INSTANCE_NAME";
        /// Any value: the tray's window is made, its icon is not put up.
        pub const NO_TRAY_ICON: &str = "FLEXDIR_TEST_NO_TRAY_ICON";
        /// The name of an event; setting it is the tray menu's `완전 종료`.
        pub const QUIT_EVENT: &str = "FLEXDIR_TEST_QUIT_EVENT";

        pub fn value(name: &str) -> Option<String> {
            std::env::var(name).ok().filter(|v| !v.is_empty())
        }
    }

    const ICON: &[u8] = include_bytes!("../../../assets/flex-dir.ico");
    /// .NET ticks (100 ns since 0001-01-01) at the `FILETIME` epoch, 1601-01-01.
    const FILETIME_EPOCH_TICKS: i64 = 504_911_232_000_000_000;
    /// How long each step of ending may take before the next one starts anyway.
    const END_LIMIT: Duration = Duration::from_secs(5);
    /// A run that failed before it could be the resident process or reach it.
    const ABNORMAL_EXIT: i32 = 2;

    struct Running {
        rt: Rc<Runtime>,
        exec: Arc<Exec>,
    }

    thread_local! {
        /// The UI thread's own: what a wake from another thread finds when it lands here.
        static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
    }

    fn runtime() -> Option<Rc<Runtime>> {
        RUNNING.with(|r| r.borrow().as_ref().map(|r| r.rt.clone()))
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

    /// A message from a thread that is not the UI's. The loop may be gone by then; such a
    /// message has no one to reach and nothing to lose.
    fn post(msg: impl FnOnce() -> Msg + Send + 'static) {
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(rt) = runtime() {
                rt.dispatch(msg());
            }
        });
    }

    fn command(cmd: Command) -> Msg {
        Msg::Command {
            cmd,
            target: Target::Active,
        }
    }

    fn state_folder() -> Option<Location> {
        match test_only::value(test_only::STATE_DIR) {
            Some(path) => Location::parse(&path.encode_utf16().collect::<Vec<_>>()).ok(),
            None => files::state_dir(),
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
            clock: Box::new(move || Now {
                utc: utc_now(),
                mono_ms: started.elapsed().as_millis() as u64,
            }),
            double_click_ms,
            drag_threshold: (drag.0 as f32, drag.1 as f32),
            profile_folder: profile_folder(),
            state_folder: state_folder(),
        }
    }

    /// The user's profile folder, asked once before the window exists.
    fn profile_folder() -> Option<Location> {
        let known = storage::known_folders(&Cancel::new()).ok()?;
        let mut home = known.into_iter().filter(|f| f.kind == KnownKind::Home);
        home.next()?.at
    }

    /// How long this process has existed, by the creation time the OS recorded: what was
    /// spent before `main` counts too.
    fn since_process_start() -> Option<Duration> {
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        // SAFETY: the pseudo handle of this process and four local out structures.
        unsafe { GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user) }.ok()?;
        let filetime = (i64::from(created.dwHighDateTime) << 32) | i64::from(created.dwLowDateTime);
        let ticks = utc_now().0 - (filetime + FILETIME_EPOCH_TICKS);
        Some(Duration::from_nanos(u64::try_from(ticks).ok()? * 100))
    }

    /// The instance's mutex, held by `main` to its very end and lent to the thread that
    /// serves it.
    type Held = Arc<Mutex<Primary>>;

    /// Takes the second runs' arguments for as long as the process lives. A server that
    /// cannot be made ends the thread; later runs then find nobody listening.
    fn serve(primary: &Held, lifetime: &Cancel) -> Option<std::thread::JoinHandle<()>> {
        let (primary, lifetime) = (primary.clone(), lifetime.clone());
        let thread = std::thread::Builder::new().name("flex-dir instance".into());
        let serving = thread.spawn(move || {
            let primary = primary
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            primary.serve(&lifetime, |args| {
                post(move || Msg::Life(Life::Activate { args }))
            });
        });
        serving.ok()
    }

    /// The tests' stand-in for picking `완전 종료` in the tray menu, which no test can do
    /// without the user's desktop.
    fn quit_when_signalled(lifetime: &Cancel) {
        let Some(name) = test_only::value(test_only::QUIT_EVENT) else {
            return;
        };
        let lifetime = lifetime.clone();
        let thread = std::thread::Builder::new().name("flex-dir test quit".into());
        let _ = thread.spawn(move || {
            // SAFETY: the name outlives the call; the handle is closed below.
            let Ok(event) = (unsafe { CreateEventW(None, true, false, &HSTRING::from(name)) })
            else {
                return;
            };
            while !lifetime.is_cancelled() {
                // SAFETY: our own open event handle.
                if unsafe { WaitForSingleObject(event, 50) } == WAIT_OBJECT_0 {
                    post(|| command(Command::Quit));
                    break;
                }
            }
            // SAFETY: opened above, closed once.
            let _ = unsafe { CloseHandle(event) };
        });
    }

    /// The tray icon: a double click opens the window, the right button shows the core's
    /// tray menu. The icon stays up until the process has finished ending.
    fn tray_icon(host: &Host, rt: &Rc<Runtime>) -> Rc<RefCell<Option<Tray>>> {
        let weak = Rc::downgrade(rt);
        let made = Tray::create(ICON, move |event| {
            let Some(rt) = weak.upgrade() else {
                return;
            };
            rt.dispatch(match event {
                TrayEvent::Open => command(Command::OpenWindow),
                TrayEvent::Menu => Msg::Input(Input::OpenMenu {
                    menu: MenuId::Tray,
                    target: Target::Active,
                    at: (0, 0),
                }),
            });
        });
        let tray = match made {
            Ok(tray) => Some(tray),
            Err(e) => {
                eprintln!("flex-dir: tray: {e:?}");
                None
            }
        };
        if let Some(tray) = &tray {
            if test_only::value(test_only::NO_TRAY_ICON).is_none() {
                if let Err(e) = tray.show() {
                    eprintln!("flex-dir: tray: {e:?}");
                }
            }
        }
        let tray = Rc::new(RefCell::new(tray));
        let shown = tray.clone();
        host.set_tray_menu(move |rows| shown.borrow().as_ref()?.popup(rows));
        // A fatal exit runs no destructors, and an icon left behind stays in the
        // notification area until the pointer passes over it.
        let left = tray.clone();
        host.set_before_fatal_exit(move || {
            if let Ok(mut tray) = left.try_borrow_mut() {
                tray.take();
            }
        });
        tray
    }

    /// The resident process, from its first activation to the end of its teardown.
    fn resident(primary: &Held, args: &[OsString]) -> Result<(), slint::PlatformError> {
        let ui = Main::new()?;
        let machine = machine();
        let state_folder = machine.state_folder.clone();
        let exec = Arc::new(Exec::new(state_folder.clone(), || {
            let _ = slint::invoke_from_event_loop(drain_mail);
        }));
        let submit = exec.clone();
        let rt = flexdir::start(&ui, machine, move |effect| submit.submit(effect));
        let host = Host::install(&ui, &rt, exec.clone(), state_folder);
        RUNNING.with(|r| {
            *r.borrow_mut() = Some(Running {
                rt: rt.clone(),
                exec: exec.clone(),
            })
        });

        // Not waited for: the loop is not running yet. The restore it starts shows the
        // window once the layout stands, before any folder has opened.
        let args = args.iter().map(|a| a.to_string_lossy().into_owned());
        rt.dispatch(Msg::Life(Life::Activate {
            args: args.collect(),
        }));
        let lifetime = Cancel::new();
        let serving = serve(primary, &lifetime);
        quit_when_signalled(&lifetime);
        let tray = tray_icon(&host, &rt);
        if let Some(elapsed) = since_process_start() {
            exec.record_perf(PerfPoint::ColdStart, elapsed);
        }

        slint::run_event_loop_until_quit()?;

        // Spec 06 §10.2. The window goes at once; the tray icon stays until the state is
        // saved and every thread has ended; the caller lets go of the mutex after that.
        let _ = ui.hide();
        lifetime.cancel();
        if let Some(serving) = serving {
            let _ = serving.join();
        }
        host.detach();
        RUNNING.with(|r| r.borrow_mut().take());
        if !exec.shutdown(END_LIMIT) {
            eprintln!("flex-dir: some work did not end within {END_LIMIT:?}");
        }
        tray.borrow_mut().take();
        Ok(())
    }

    pub fn main() -> i32 {
        let args: Vec<OsString> = std::env::args_os().skip(1).collect();
        // First of all: an install, update or uninstall runs this executable for its hooks,
        // and such a run must end here, without a window and without the instance mutex.
        update::run_hooks(&args);

        let name = test_only::value(test_only::INSTANCE_NAME);
        let gate = match instance::acquire(name.as_deref().unwrap_or(instance::NAME)) {
            Ok(gate) => gate,
            Err(e) => {
                eprintln!("flex-dir: {e:?}");
                return ABNORMAL_EXIT;
            }
        };
        match gate {
            // Nothing is shown either way: no error box, no promotion to resident.
            Gate::Secondary(second) => match second.send(&args, instance::CONNECT_TIMEOUT) {
                Ok(delivered) => instance::exit_code(delivered),
                Err(e) => {
                    eprintln!("flex-dir: {e:?}");
                    ABNORMAL_EXIT
                }
            },
            Gate::Primary(primary) => {
                let primary = Arc::new(Mutex::new(primary));
                let code = match resident(&primary, &args) {
                    Ok(()) => 0,
                    Err(e) => {
                        eprintln!("flex-dir: {e}");
                        ABNORMAL_EXIT
                    }
                };
                // Last: a run started while this one is still ending must find the mutex
                // held and end as a second run, not become resident beside it.
                drop(primary);
                code
            }
        }
    }
}

#[cfg(windows)]
fn main() {
    std::process::exit(app::main());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("flex-dir runs on Windows only");
}
