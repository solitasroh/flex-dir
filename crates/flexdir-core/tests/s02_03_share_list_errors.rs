//! Spec 02 §3.3: the share list (`WNetEnumResourceW`) has its own Win32 code table.
use flexdir_core::error::{classify_share_list, ErrorKind};

use ErrorKind::{AccessDenied, CredentialConflict, NotFound, Unknown};

#[rustfmt::skip]
const CODES: &[(u32, ErrorKind)] = &[
    (5, AccessDenied),
    (1326, AccessDenied),
    (1311, AccessDenied),
    (1219, CredentialConflict),
    (52, NotFound),
    (53, NotFound),
    (64, NotFound),
    (67, NotFound),
    (1231, NotFound),
    (1232, NotFound),
    // Derived from code: anything else, success included, is Unknown here.
    (0, Unknown),
    (2, Unknown),
    (21, Unknown),
    (32, Unknown),
];

#[test]
fn s02_3_3_share_list_codes() {
    for &(code, kind) in CODES {
        assert_eq!(classify_share_list(code), kind, "code {code}");
    }
}
