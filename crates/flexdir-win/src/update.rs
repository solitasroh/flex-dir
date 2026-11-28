//! Velopack: startup hooks, checking, downloading, applying. Spec 02 §18, 06 §14–§15.
//!
//! Only version strings leave this module. Velopack holds what it downloads as an
//! `UpdateInfo`, which cannot cross into core, so the last check's result is kept here and
//! download and apply take only the version that check found.
use std::ffi::OsString;
use std::sync::{Mutex, OnceLock};

use velopack::sources::GithubSource;
use velopack::{UpdateCheck, UpdateInfo, UpdateManager, VelopackApp};

use crate::{Cancel, Failure, Halt};

/// GitHub releases of a public repository: no token, no prereleases. Installs of 0.9.4 and
/// earlier look only here.
pub const FEED: &str = "https://github.com/solitasroh/flex-dir";

const UNKNOWN_VERSION: &str = "알 수 없음";

/// The first call of the process. Install, update and uninstall run this exe with hook
/// arguments; those runs end inside (exit 0) without a window or the instance mutex. A
/// downloaded update waiting from an earlier run is applied here, restarting into it. An
/// exe that is not installed passes straight through. No hook callbacks are registered.
pub fn run_hooks(args: &[OsString]) {
    // `VelopackApp::build` reads `env::args` itself, which panics on an argument that is not
    // valid UTF-16; such a launch (never a hook call) skips Velopack.
    if std::env::args_os().any(|a| a.to_str().is_none()) {
        return;
    }
    let args = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    VelopackApp::build().set_args(args).run();
}

/// What the settings panel shows: the informational version without its `+` build
/// metadata (a `-` prerelease stays), else the assembly version, else `알 수 없음`.
pub fn describe_version(informational: Option<&str>, assembly: Option<&str>) -> String {
    let present = |v: Option<&str>| v.filter(|v| !v.trim().is_empty()).map(str::to_string);
    if let Some(v) = present(informational) {
        return v.split('+').next().unwrap_or_default().to_string();
    }
    present(assembly).unwrap_or_else(|| UNKNOWN_VERSION.to_string())
}

/// The version this build carries: the workspace version, the one packaging stamps.
pub fn current_version() -> String {
    describe_version(Some(env!("CARGO_PKG_VERSION")), None)
}

#[derive(Default)]
pub struct Updater {
    /// Made on first need, not at startup: in a run that is not installed it does not exist.
    manager: OnceLock<Option<UpdateManager>>,
    /// The last check's result; download and apply use it.
    found: Mutex<Option<UpdateInfo>>,
}

impl Updater {
    pub fn new() -> Updater {
        Updater::default()
    }

    /// Velopack finds its install around this exe (`Update.exe` beside or above it).
    pub fn installed(&self) -> bool {
        self.manager().is_some()
    }

    /// `Ok(None)` when not installed (before any network), when nothing newer is on the
    /// feed, and for a downgrade: a release pulled from the feed must not read as new.
    /// Velopack's check cannot be cancelled; a cancel only drops its result.
    pub fn check(&self, cancel: &Cancel) -> Result<Option<String>, Halt> {
        cancel.check()?;
        let Some(manager) = self.manager() else {
            return Ok(None);
        };
        let checked = manager
            .check_for_updates()
            .map_err(|e| Halt::Failed(Failure::Other(e.to_string())))?;
        cancel.check()?;
        let update = match checked {
            UpdateCheck::UpdateAvailable(info) => Some(*info),
            UpdateCheck::RemoteIsEmpty | UpdateCheck::NoUpdateAvailable => None,
        };
        let version = update
            .as_ref()
            .filter(|u| !u.IsDowngrade)
            .map(|u| u.TargetFullRelease.Version.clone());
        *lock(&self.found) = update;
        Ok(version)
    }

    /// Downloads what the last check found, which must be `version`. Velopack's download
    /// takes no cancel; the token is looked at before it starts.
    pub fn download(&self, version: &str, cancel: &Cancel) -> Result<(), Halt> {
        cancel.check()?;
        let pending = self.pending(version)?;
        let manager = self.installed_manager()?;
        manager
            .download_updates(&pending, None)
            .map_err(|e| Halt::Failed(Failure::Other(e.to_string())))
    }

    /// Hands the downloaded package to Velopack's updater and ends the process with exit
    /// code 0; returns only when that could not start. Nothing after this runs, so state
    /// must be saved before.
    pub fn apply_and_restart(&self, version: &str) -> Failure {
        let manager = match self.installed_manager() {
            Ok(m) => m,
            Err(f) => return f,
        };
        let pending = match self.pending(version) {
            Ok(p) => p,
            Err(f) => return f,
        };
        match manager.apply_updates_and_restart(&pending.TargetFullRelease) {
            Ok(()) => Failure::Other("업데이트 적용이 프로세스를 끝내지 않았다".to_string()),
            Err(e) => Failure::Other(e.to_string()),
        }
    }

    /// Starts Velopack's updater and returns: it waits (up to a minute) for this process to
    /// end, then applies the package and starts the new version. The caller ends the app the
    /// way it always ends, so nothing is skipped on the way out.
    pub fn apply_after_exit(&self, version: &str) -> Result<(), Failure> {
        let manager = self.installed_manager()?;
        let pending = self.pending(version)?;
        manager
            .wait_exit_then_apply_updates(
                &pending.TargetFullRelease,
                false,
                true,
                Vec::<String>::new(),
            )
            .map_err(|e| Failure::Other(e.to_string()))
    }

    fn manager(&self) -> Option<&UpdateManager> {
        self.manager
            .get_or_init(|| {
                UpdateManager::new(GithubSource::new(FEED, None, false), None, None).ok()
            })
            .as_ref()
    }

    fn installed_manager(&self) -> Result<&UpdateManager, Failure> {
        self.manager().ok_or_else(|| {
            Failure::Other("설치된 실행이 아니다. 업데이트를 적용할 수 없다.".to_string())
        })
    }

    /// A version the check did not find is refused loudly: passed silently, "지금 설치"
    /// would do nothing or install something else.
    fn pending(&self, version: &str) -> Result<UpdateInfo, Failure> {
        lock(&self.found)
            .as_ref()
            .filter(|u| u.TargetFullRelease.Version == version)
            .cloned()
            .ok_or_else(|| {
                Failure::Other(format!(
                    "확인이 찾은 버전이 아니다: '{version}'. 받기·적용은 CheckAsync 가 낸 것만 받는다."
                ))
            })
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
