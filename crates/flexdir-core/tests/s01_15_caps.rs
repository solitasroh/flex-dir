//! Spec 01 §15.3 (tools at a folder) and 02 §3.3 (no watch on a share list): location caps.
use flexdir_core::location::Location;
use flexdir_core::text::WStr;

fn loc(path: &str) -> Location {
    Location::parse(WStr::from(path).units()).expect("valid path")
}

// "No folder" is not a location, so that row is the caller's `Option` and not applicable here.
/// (location, can run tools, can watch)
#[rustfmt::skip]
const CASES: &[(&str, bool, bool)] = &[
    ("C:\\", true, true),
    ("C:\\Users\\X", true, true),
    ("\\\\10.10.10.23", false, false),
    ("\\\\10.10.10.23\\home", true, true),
    ("\\\\10.10.10.23\\home\\sub", true, true),
];

#[test]
fn s01_15_3_tools_and_watch_skip_only_the_server_root() {
    for &(path, tools, watch) in CASES {
        let caps = loc(path).caps();
        assert_eq!(caps.can_run_tools, tools, "{path} tools");
        assert_eq!(caps.can_watch, watch, "{path} watch");
    }
}

// Derived from code: no command checks the server root before writing or asking for the shell
// menu (spec 03 §25); the shell reports what fails.
#[test]
fn s03_25_write_and_shell_menu_are_never_blocked() {
    for &(path, _, _) in CASES {
        let caps = loc(path).caps();
        assert!(caps.can_write, "{path} write");
        assert!(caps.shell_menu, "{path} shell menu");
    }
}
