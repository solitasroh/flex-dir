//! The window, the reducer and the real executor together against folders under the temp
//! directory: what a key or a drop does to the disk, and what the disk then shows on screen.
//! Still no native window: the Slint test backend draws, the test thread is the UI thread.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flexdir::exec::Exec;
use flexdir_core::command::Vk;
use flexdir_core::location::Location;
use flexdir_win::dragdrop;
use slint::platform::{Key, PointerEventButton};
use slint::Model;
use windows::Win32::Foundation::POINTL;
use windows::Win32::System::Ole::{OleInitialize, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;

use crate::screen::{screen_on, tick, Screen};

const LIMIT: Duration = Duration::from_secs(20);
const MK_LBUTTON: u32 = 0x1;
const MK_CONTROL: u32 = 0x8;

struct TempDir(PathBuf);

impl TempDir {
    fn new(test: &str) -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::SeqCst);
        let name = format!("flexdir-wired-{}-{n}-{test}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).expect("create temp dir");
        TempDir(path)
    }

    fn text(&self) -> String {
        self.0.display().to_string()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn location(p: &Path) -> Location {
    use std::os::windows::ffi::OsStrExt;
    let units: Vec<u16> = p.as_os_str().encode_wide().collect();
    Location::parse(&units).expect("temp paths parse")
}

/// The screen with the executor behind it; `pump` is one wake of the UI thread.
struct Wired {
    s: Screen,
    exec: Arc<Exec>,
    woke: Receiver<()>,
}

impl Wired {
    fn new() -> Wired {
        let (tx, woke) = mpsc::channel();
        let exec = Arc::new(Exec::new(None, move || {
            let _ = tx.send(());
        }));
        let submit = exec.clone();
        let s = screen_on(move |effect| submit.submit(effect));
        Wired { s, exec, woke }
    }

    fn pump_until(&self, what: &str, done: impl Fn(&Screen) -> bool) {
        let deadline = Instant::now() + LIMIT;
        while !done(&self.s) {
            assert!(
                Instant::now() < deadline,
                "{what}: not within {LIMIT:?}; rows {:?}, status {:?}",
                self.s.rows(),
                self.s.status()
            );
            let _ = self.woke.recv_timeout(Duration::from_millis(50));
            self.s.rt.dispatch_all(self.exec.take_mail());
            tick();
        }
    }

    fn open(&self, dir: &TempDir, rows: usize) {
        self.s.submit_address(&dir.text());
        let listed = format!("항목 {rows}개");
        self.pump_until("the listing completes", |s| s.status() == listed);
    }

    fn close(self) {
        drop(self.s);
        assert!(
            self.exec.shutdown(Duration::from_secs(5)),
            "every executor thread ends within the limit"
        );
    }
}

#[test]
fn a_real_folder_shows_its_types_and_f2_enter_renames_the_file_on_disk() {
    let dir = TempDir::new("rename");
    std::fs::create_dir(dir.0.join("sub")).expect("create");
    std::fs::write(dir.0.join("old.txt"), b"x").expect("write");
    let w = Wired::new();
    w.open(&dir, 2);
    assert_eq!(w.s.rows(), ["sub", "old.txt"]);
    let kinds: Vec<String> = w.s.pane().cells.iter().map(|c| c.kind.into()).collect();
    assert_eq!(kinds.len(), 2);
    assert!(kinds.iter().all(|k| !k.trim().is_empty()), "{kinds:?}");
    assert_ne!(kinds[0], kinds[1]);

    w.s.click_row("old.txt", &[], PointerEventButton::Left);
    w.s.press(&[], Vk::f(2), Key::F2);
    w.s.type_text("new");
    w.s.press(&[], Vk::RETURN, Key::Return);
    w.pump_until("the renamed file is listed", |s| {
        s.rows() == ["sub", "new.txt"]
    });
    assert!(dir.0.join("new.txt").exists() && !dir.0.join("old.txt").exists());
    assert_eq!(w.s.selected(), ["new.txt"]);
    w.close();
}

#[test]
fn files_dropped_from_a_shell_data_object_are_copied_or_moved_into_the_folder() {
    // SAFETY: first COM call of this test thread; the data object needs an apartment.
    unsafe { OleInitialize(None).expect("OLE initializes") };
    let source = TempDir::new("drop-source");
    for name in ["copied.txt", "moved.txt"] {
        std::fs::write(source.0.join(name), b"x").expect("write");
    }
    let dest = TempDir::new("drop-dest");
    std::fs::write(dest.0.join("there.txt"), b"x").expect("write");
    let w = Wired::new();
    w.open(&dest, 1);

    // No native window here, so screen points are window points.
    let target = flexdir::window::drop_target(w.s.rt.bridge(), |(x, y)| (x as f32, y as f32));
    let over_list = w.s.in_items(300.0, 300.0);
    let over_list = POINTL {
        x: over_list.x as i32,
        y: over_list.y as i32,
    };
    let drag = |file: &str, keys: u32, at: POINTL| -> (u32, u32) {
        let data = dragdrop::data_object(&[location(&source.0.join(file))]).expect("data");
        let keys = MODIFIERKEYS_FLAGS(keys);
        let (mut entered, mut dropped) = (DROPEFFECT_COPY | DROPEFFECT_MOVE, DROPEFFECT(0));
        // SAFETY: a live target and data object; the effect pointers are locals.
        unsafe {
            target
                .DragEnter(&data, keys, at, &mut entered)
                .expect("DragEnter");
            dropped = DROPEFFECT(dropped.0 | DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0);
            target.Drop(&data, keys, at, &mut dropped).expect("Drop");
        }
        (entered.0, dropped.0)
    };

    let on_tabs = POINTL { x: 500, y: 40 };
    assert_eq!(
        drag("copied.txt", MK_LBUTTON, on_tabs),
        (0, 0),
        "the tab row takes no files"
    );

    let copy = DROPEFFECT_COPY.0;
    assert_eq!(
        drag("copied.txt", MK_LBUTTON | MK_CONTROL, over_list),
        (copy, copy),
        "Ctrl copies"
    );
    w.pump_until("the copy is listed", |s| {
        s.rows() == ["copied.txt", "there.txt"]
    });
    assert!(dest.0.join("copied.txt").exists() && source.0.join("copied.txt").exists());

    let moved = DROPEFFECT_MOVE.0;
    assert_eq!(
        drag("moved.txt", MK_LBUTTON, over_list),
        (moved, moved),
        "with no key, a file on the same volume moves"
    );
    w.pump_until("the moved file is listed", |s| s.rows().len() == 3);
    assert!(dest.0.join("moved.txt").exists() && !source.0.join("moved.txt").exists());
    w.close();
}
