//! The test in the executor's seat for a whole desk: it answers every open, the tree's
//! roots and the pictures the way a machine would, from a folder table of its own.
use std::sync::Arc;

use flexdir_core::effect::{CancelKey, Drive, Effect, Job, Reply, Slot, StoreRead};
use flexdir_core::item::{Entry, Flags, RowTexts};
use flexdir_core::location::Location;
use flexdir_core::msg::{Life, Msg};
use flexdir_core::persist::GlobalViewState;
use flexdir_core::settings::{Settings, Theme};
use flexdir_core::state::Pixels;
use flexdir_core::testing::loc;
use flexdir_core::text::WStr;
use slint::platform::PointerEventButton;
use slint::{ComponentHandle, LogicalPosition, LogicalSize};

use crate::screen::{screen_on_machine, tick, Screen};

pub const LEFT: PointerEventButton = PointerEventButton::Left;

/// A row with the texts a machine would have made for it.
pub fn row(name: &str, kind: &str, size: &str, modified: &str) -> Arc<Entry> {
    let folder = kind == "파일 폴더";
    let flags = if folder {
        Flags::DIRECTORY
    } else {
        Flags::NONE
    };
    let texts = RowTexts {
        size: Arc::from(size),
        modified: Arc::from(modified),
        type_name: Arc::from(kind),
    };
    Arc::new(Entry::new(WStr::from(name), 1024, None, flags, texts))
}

/// What the folders of the desk hold. A folder not named here is empty.
pub fn listing(path: &str) -> Vec<Arc<Entry>> {
    match path {
        "D:\\측정\\로그\\2026-11" => {
            let mut rows = vec![
                row("원본", "파일 폴더", "", "2026-11-26 오후 6:40"),
                row("정리본", "파일 폴더", "", "2026-11-25 오전 9:12"),
                row("캡처 모음", "파일 폴더", "", "2026-11-21 오후 2:03"),
            ];
            for day in 1..=30 {
                rows.push(row(
                    &format!("meter-01_2026-11-{day:02}.csv"),
                    "Microsoft Excel 쉼표로 구분된 값 파일",
                    &format!("{} KB", 368 + (day * 37 + 53) % 57),
                    &format!("2026-11-{day:02} 오후 11:59"),
                ));
            }
            rows.push(row(
                "README.txt",
                "텍스트 문서",
                "2 KB",
                "2026-11-02 오전 10:05",
            ));
            rows.push(row(
                "분석 메모.md",
                "MD 파일",
                "6 KB",
                "2026-11-26 오후 5:02",
            ));
            rows.push(row(
                "측정 조건.xlsx",
                "Microsoft Excel 워크시트",
                "48 KB",
                "2026-11-03 오전 9:30",
            ));
            rows
        }
        "D:\\측정\\캡처" => {
            let mut rows = vec![
                row("보고서용", "파일 폴더", "", "2026-11-26 오전 9:00"),
                row("원본", "파일 폴더", "", "2026-11-26 오전 9:00"),
                row(
                    "harmonics-report.pdf",
                    "Microsoft Edge PDF 문서",
                    "1.8 MB",
                    "2026-11-25 오후 3:48",
                ),
            ];
            for shot in 0..24 {
                rows.push(row(
                    &format!(
                        "scope_2026-11-{:02}_{:02}-{:02}.png",
                        20 + shot / 4,
                        9 + shot % 9,
                        shot * 2
                    ),
                    "PNG 파일",
                    &format!("{} KB", 180 + shot * 3),
                    "2026-11-24 오후 4:22",
                ));
            }
            rows
        }
        "C:\\dev\\flex-dir" => vec![
            row("crates", "파일 폴더", "", "2026-11-20 오전 10:00"),
            row("design", "파일 폴더", "", "2026-11-21 오전 11:07"),
            row("spec", "파일 폴더", "", "2026-11-22 오후 12:14"),
            row("Cargo.lock", "LOCK 파일", "38 KB", "2026-11-23 오후 1:21"),
            row("Cargo.toml", "TOML 파일", "1 KB", "2026-11-24 오후 2:28"),
            row("CLAUDE.md", "MD 파일", "5 KB", "2026-11-25 오후 3:35"),
            row("README.md", "MD 파일", "3 KB", "2026-11-26 오후 4:42"),
        ],
        "\\\\nas01\\공유\\펌웨어" => vec![
            row("archive", "파일 폴더", "", "2026-11-10 오후 2:00"),
            row("v2.3.1", "파일 폴더", "", "2026-11-11 오후 2:06"),
            row(
                "checksums.txt",
                "텍스트 문서",
                "1 KB",
                "2026-11-14 오후 2:24",
            ),
            row(
                "flash-tool.zip",
                "압축(ZIP) 폴더",
                "14.6 MB",
                "2026-11-15 오후 2:30",
            ),
            row(
                "fw_v2.4.0-rc1.bin",
                "BIN 파일",
                "1.8 MB",
                "2026-11-16 오후 2:36",
            ),
        ],
        "C:\\work" => vec![
            row("sub", "파일 폴더", "", "2026-11-01 오전 9:00"),
            row("alpha.txt", "텍스트 문서", "1 KB", "2026-11-02 오전 9:00"),
            row("beta.png", "PNG 파일", "20 KB", "2026-11-03 오전 9:00"),
        ],
        _ => Vec::new(),
    }
}

/// A square picture of one opaque colour.
pub fn swatch(px: u32, rgb: (u8, u8, u8)) -> Pixels {
    let pixel = [rgb.0, rgb.1, rgb.2, 0xff];
    let rgba: Vec<u8> = (0..px * px).flat_map(|_| pixel).collect();
    Pixels {
        w: px,
        h: px,
        rgba: Arc::from(rgba),
    }
}

/// The icon a type gets on the desk: folders amber, the rest by their extension's first
/// letter, so pictures of different types differ.
pub fn type_icon(ext: &str, folder: bool, px: u32) -> Pixels {
    if folder {
        return swatch(px, (0xf2, 0xb6, 0x30));
    }
    let seed = ext.bytes().next().unwrap_or(b'f');
    swatch(px, (0x40 + seed % 0x60, 0x70, 0x90 + seed % 0x50))
}

impl Screen {
    pub fn resize(&self, width: f32, height: f32) {
        self.ui.window().set_size(LogicalSize::new(width, height));
        tick();
        tick();
    }

    /// A request the core made, taken out of what it asked.
    fn take_request(&self, is: impl Fn(&CancelKey, &Job) -> bool) -> Option<(CancelKey, Job)> {
        let mut asked = self.asked.borrow_mut();
        let at = asked
            .iter()
            .position(|e| matches!(e, Effect::Io(r) if is(&r.key, &r.job)))?;
        match asked.remove(at) {
            Effect::Io(r) => Some((r.key, r.job)),
            _ => None,
        }
    }

    /// Answers every open the core is waiting on, with what `list` says the folder holds.
    pub fn serve_opens(&self, list: impl Fn(&str) -> Vec<Arc<Entry>>) {
        while let Some((view, job)) =
            self.take_request(|_, job| matches!(job, Job::LoadFolderView(_)))
        {
            let Job::LoadFolderView(folder) = job else {
                continue;
            };
            self.reply(view, Reply::FolderView(None));
            let listed = self.take_request(|key, job| {
                key.owner == view.owner && matches!(job, Job::Enumerate { .. })
            });
            let Some((listed, _)) = listed else {
                continue;
            };
            let entries = list(&folder.display().to_display());
            let mut rest = entries.as_slice();
            let mut size = 1;
            while !rest.is_empty() {
                let (batch, tail) = rest.split_at(size.min(rest.len()));
                self.reply(listed, Reply::Batch(batch.to_vec()));
                rest = tail;
                size = 256;
            }
            self.reply(listed, Reply::End(Ok(())));
            self.finish_work();
        }
    }

    /// Runs the pure jobs the core handed to a worker and ends its view-state saves. Unlike
    /// `settle`, everything else the core asked for stays asked.
    pub fn finish_work(&self) {
        let work = |job: &Job| matches!(job, Job::Compute(_) | Job::SaveFolderView(..));
        while let Some((key, job)) = self.take_request(|_, job| work(job)) {
            match job {
                Job::Compute(job) => self.reply(key, job.run()),
                _ => self.reply(key, Reply::End(Ok(()))),
            }
        }
    }

    /// The first run's activation on a machine whose state file held `global`.
    pub fn restore(&self, global: GlobalViewState) {
        self.rt
            .dispatch(Msg::Life(Life::Activate { args: Vec::new() }));
        let (state, _) = self.take_job(|j| matches!(j, Job::LoadGlobal));
        let (stored, _) = self.take_job(|j| matches!(j, Job::LoadSettings));
        let (theme, _) = self.take_job(|j| matches!(j, Job::SystemTheme));
        self.reply(state, Reply::Global(global));
        self.reply(stored, Reply::Settings(StoreRead::Ok(Settings::default())));
        self.reply(theme, Reply::Bool(false));
    }

    /// Every watch the core let go of has ended; the tab waiting for one opens.
    pub fn release_watches(&self) {
        let let_go = |e: &Effect| matches!(e, Effect::Cancel(k) if k.slot == Slot::Watch);
        let ended: Vec<CancelKey> = {
            let mut asked = self.asked.borrow_mut();
            let (watches, rest) = asked.drain(..).partition(let_go);
            *asked = rest;
            let keys = watches.into_iter().filter_map(|e: Effect| match e {
                Effect::Cancel(key) => Some(key),
                _ => None,
            });
            keys.collect()
        };
        for key in ended {
            self.reply(key, Reply::Released);
        }
    }

    /// Answers the lists the tree's groups are built from: these drives, no network places and
    /// no WSL distributions.
    pub fn serve_roots(&self, drives: &[(&str, &str)]) {
        let drives = drives.iter().map(|(label, root)| Drive {
            root: loc(root),
            label: (*label).to_string(),
            server: None,
        });
        let drives: Vec<Drive> = drives.collect();
        if let Some((key, _)) = self.take_request(|_, job| matches!(job, Job::Drives)) {
            self.reply(key, Reply::Drives(drives));
        }
        let none = |_: &_, job: &Job| matches!(job, Job::NetworkPlaces | Job::WslDistros);
        while let Some((key, _)) = self.take_request(none) {
            self.reply(key, Reply::Places(Vec::new()));
        }
    }

    /// Answers the request for a tree node's children, when one is out.
    pub fn serve_children(&self, children: &[(&str, &str)]) -> Option<Location> {
        let (key, job) = self.take_request(|_, job| matches!(job, Job::TreeChildren { .. }))?;
        let Job::TreeChildren { folder, .. } = job else {
            return None;
        };
        let places = children
            .iter()
            .map(|(label, at)| ((*label).to_string(), loc(at)));
        self.reply(key, Reply::Places(places.collect()));
        Some(folder)
    }

    pub fn serve_favorites(&self, favorites: &[(&str, &str)]) {
        let list = favorites
            .iter()
            .map(|(label, at)| (loc(at), (*label).to_string()));
        let list: Vec<(Location, String)> = list.collect();
        if let Some((key, _)) = self.take_request(|_, job| matches!(job, Job::LoadFavorites)) {
            self.reply(key, Reply::Favorites(StoreRead::Ok(list)));
        }
    }

    /// Answers every picture the core asked for: a type's icon, and for a `.png` a
    /// thumbnail; other files have none.
    pub fn serve_pictures(&self) {
        loop {
            let asked = self
                .take_request(|_, job| matches!(job, Job::TypeIcon { .. } | Job::Thumbnail { .. }));
            match asked {
                Some((key, Job::TypeIcon { ext, dir, px })) => {
                    let icon = type_icon(&ext.to_display(), dir, px);
                    self.reply(key, Reply::Image(Some(icon)));
                }
                Some((key, Job::Thumbnail { at, px })) => {
                    let name = at.display().to_display();
                    let image = name
                        .ends_with(".png")
                        .then(|| swatch(px, (0x0f, 0x16, 0x20)));
                    self.reply(key, Reply::Thumbnail { at, image });
                }
                _ => break,
            }
        }
    }

    pub fn middle_of(e: &i_slint_backend_testing::ElementHandle) -> LogicalPosition {
        let (at, size) = (e.absolute_position(), e.size());
        LogicalPosition::new(at.x + size.width / 2.0, at.y + size.height / 2.0)
    }

    /// A press and release of the right button on the middle of an element.
    pub fn right_click(&self, e: &i_slint_backend_testing::ElementHandle) {
        let at = Self::middle_of(e);
        self.mouse_down(at, PointerEventButton::Right);
        self.mouse_up(at, PointerEventButton::Right);
    }

    /// A press and release on the middle of the first element with `id` in a pane.
    pub fn click_in(&self, place: usize, id: &str) {
        self.one_in(place, id).mock_single_click(LEFT);
        tick();
    }

    /// The titles of the tabs of the pane at a place, in drawing order.
    pub fn tabs(&self, place: usize) -> Vec<String> {
        let mut tabs = self.within(place, "tab");
        tabs.sort_by(|a, b| a.absolute_position().x.total_cmp(&b.absolute_position().x));
        let titles = tabs.into_iter();
        titles
            .map(|t| t.accessible_label().unwrap_or_default().to_string())
            .collect()
    }
}

/// The window at 1000x600 with one pane showing `C:\work`.
pub fn work() -> Screen {
    let s = crate::screen::screen();
    s.submit_address("C:\\work");
    s.serve_opens(listing);
    s
}

/// The window at 1440x900 after its first activation on a machine with no saved state,
/// in the dark theme, showing `D:\측정\로그\2026-11` with the tree's drives read.
pub fn desk() -> Screen {
    desk_in(Theme::Dark)
}

/// `desk` in `theme`.
pub fn desk_in(theme: Theme) -> Screen {
    let s = screen_on_machine(|m| m.profile_folder = Some(loc("D:\\측정\\로그\\2026-11")));
    s.resize(1440.0, 900.0);
    s.activate(Settings {
        theme,
        ..Settings::default()
    });
    s.serve_roots(&[("로컬 디스크 (C:)", "C:\\"), ("데이터 (D:)", "D:\\")]);
    s.serve_favorites(&[
        ("flex-dir", "C:\\dev\\flex-dir"),
        ("캡처", "D:\\측정\\캡처"),
    ]);
    s.serve_opens(listing);
    s.serve_pictures();
    s
}
