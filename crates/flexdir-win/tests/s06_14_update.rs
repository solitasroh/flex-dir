//! Spec 06 §14 and 02 §18: the update feed and what a run that is not installed does.
//! Nothing here reaches the network: the test process is not installed.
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
        Updater::new().apply_after_exit("0.9.5"),
        Err(Failure::Other(
            "설치된 실행이 아니다. 업데이트를 적용할 수 없다.".to_string()
        ))
    );
}

#[test]
fn s06_14_1_hooks_pass_through_when_not_installed() {
    limit::within(Duration::from_secs(10), || update::run_hooks(&[]));
}
