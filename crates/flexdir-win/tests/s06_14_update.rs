//! Spec 06 §14–§15 and 02 §18: the update feed, what a run that is not installed does, and
//! the version shown. Nothing here reaches the network: the test process is not installed.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;

use std::time::{Duration, Instant};

use flexdir_win::update::{self, Updater};
use flexdir_win::{Cancel, Failure, Halt};

#[test]
fn s06_14_2_feed_is_the_github_repository() {
    assert_eq!(update::FEED, "https://github.com/solitasroh/flex-dir");
    // Velopack panics on a feed it cannot parse, and only an installed run would get there.
    let _ = velopack::sources::GithubSource::new(update::FEED, None, false);
}

#[rustfmt::skip]
const VERSIONS: &[(Option<&str>, Option<&str>, &str)] = &[
    (Some("0.3.1"), Some("1.2.3.4"), "0.3.1"),
    (Some("0.3.1+7f2c9a1e0b5d4c3a2b1908f7e6d5c4b3a2910fed"), Some("1.2.3.4"), "0.3.1"),
    (Some("0.4.0-rc.1"), Some("1.2.3.4"), "0.4.0-rc.1"),
    (None, Some("1.2.3.4"), "1.2.3.4"),
    (Some("   "), Some("1.2.3.4"), "1.2.3.4"),
    (None, None, "알 수 없음"),
    // Derived from code: only the first '+' counts.
    (Some("1.0.0+a+b"), None, "1.0.0"),
    // Derived from code: a blank assembly version is no version.
    (None, Some(" "), "알 수 없음"),
];

#[test]
fn s06_15_version_shown() {
    for &(informational, assembly, shown) in VERSIONS {
        assert_eq!(
            update::describe_version(informational, assembly),
            shown,
            "{informational:?} {assembly:?}"
        );
    }
}

#[test]
fn s06_15_current_version_is_the_workspace_version() {
    assert_eq!(update::current_version(), env!("CARGO_PKG_VERSION"));
}

#[test]
fn s06_14_5_the_test_process_is_not_installed() {
    assert!(!Updater::new().installed());
}

#[test]
fn s06_14_3_check_without_an_install_is_none_without_the_network() {
    limit::within(Duration::from_secs(10), || {
        let started = Instant::now();
        assert_eq!(Updater::new().check(&Cancel::new()), Ok(None));
        assert!(started.elapsed() < Duration::from_secs(2));
    });
}

#[test]
fn s06_14_3_check_cancelled_first_is_cancelled() {
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(Updater::new().check(&cancel), Err(Halt::Cancelled));
}

const NOT_FOUND: &str =
    "확인이 찾은 버전이 아니다: '0.9.5'. 받기·적용은 CheckAsync 가 낸 것만 받는다.";

#[test]
fn s06_14_3_download_of_an_unchecked_version_is_refused() {
    assert_eq!(
        Updater::new().download("0.9.5", &Cancel::new()),
        Err(Halt::Failed(Failure::Other(NOT_FOUND.to_string())))
    );
}

#[test]
fn s06_14_4_apply_without_an_install_is_refused_first() {
    // C# evaluates `Installed()` before `Pending(update)` here, the other way round from
    // the download.
    assert_eq!(
        Updater::new().apply_and_restart("0.9.5"),
        Failure::Other("설치된 실행이 아니다. 업데이트를 적용할 수 없다.".to_string())
    );
}

#[test]
fn s06_14_1_hooks_pass_through_when_not_installed() {
    limit::within(Duration::from_secs(10), || update::run_hooks(&[]));
}
