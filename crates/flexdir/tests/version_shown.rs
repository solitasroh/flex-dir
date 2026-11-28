//! Spec 06 §15: the version the settings panel shows.
use flexdir::runtime::shown_version;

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
            shown_version(informational, assembly),
            shown,
            "{informational:?} {assembly:?}"
        );
    }
}
