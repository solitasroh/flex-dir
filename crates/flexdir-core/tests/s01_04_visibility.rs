//! Spec 01 §4: hidden and system items share one toggle.
use flexdir_core::item::{visible, Flags};

/// (flags, visible with show_hidden = false, visible with show_hidden = true)
#[rustfmt::skip]
const CASES: &[(Flags, bool, bool)] = &[
    (Flags::NONE, true, true),
    (Flags::DIRECTORY, true, true),
    (Flags::HIDDEN, false, true),
    (Flags::SYSTEM, false, true),
    (Flags::HIDDEN.with(Flags::SYSTEM), false, true),
    (Flags::DIRECTORY.with(Flags::HIDDEN).with(Flags::SYSTEM), false, true),
    (Flags::REPARSE, true, true),
    (Flags::OFFLINE, true, true),
    (Flags::CLOUD, true, true),
];

#[test]
fn s01_4_visibility() {
    for &(flags, hidden_off, hidden_on) in CASES {
        assert_eq!(
            visible(flags, false),
            hidden_off,
            "{flags:?} show_hidden=false"
        );
        assert_eq!(
            visible(flags, true),
            hidden_on,
            "{flags:?} show_hidden=true"
        );
    }
}
