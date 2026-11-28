//! Spec 01 §9: error kinds, Win32 codes, location error wording, external tool wording.
use flexdir_core::error::{classify, describe, tool_failure, ErrorKind};
use flexdir_core::location::Location;
use flexdir_core::text::WStr;

use ErrorKind::{AccessDenied, CredentialConflict, DeviceNotReady, NotFound, Sharing, Unknown};

const ALL: [ErrorKind; 6] = [
    AccessDenied,
    NotFound,
    DeviceNotReady,
    Sharing,
    CredentialConflict,
    Unknown,
];

// `None` (success) is `classify`'s `None`; codes are the unsigned Win32 values, so the spec's
// -1 and int min/max rows are their 32-bit patterns.
#[rustfmt::skip]
const CODES: &[(u32, Option<ErrorKind>)] = &[
    (0, None),
    (2, Some(NotFound)),
    (3, Some(NotFound)),
    (5, Some(AccessDenied)),
    (15, Some(NotFound)),
    (19, Some(AccessDenied)),
    (21, Some(DeviceNotReady)),
    (32, Some(Sharing)),
    (53, Some(NotFound)),
    (67, Some(NotFound)),
    (1219, Some(CredentialConflict)),
    (1314, Some(AccessDenied)),
    (1223, Some(Unknown)),
    (87, Some(Unknown)),
    (-1i32 as u32, Some(Unknown)),
    (i32::MAX as u32, Some(Unknown)),
    (i32::MIN as u32, Some(Unknown)),
    (1326, Some(Unknown)),
    (1311, Some(Unknown)),
    (1231, Some(Unknown)),
    (1232, Some(Unknown)),
];

#[test]
fn s01_9_2_win32_codes() {
    for &(code, kind) in CODES {
        assert_eq!(classify(code), kind, "code {code}");
    }
}

fn loc(path: &str) -> Location {
    Location::parse(WStr::from(path).units()).expect("valid path")
}

const EM: &str = " \u{2014} ";

// `None` and undefined kinds cannot be expressed, so their rows are not applicable.
#[rustfmt::skip]
const DESCRIBE: &[(ErrorKind, &str, &str)] = &[
    (AccessDenied, "C:\\Windows\\System32\\config", "액세스가 거부되었습니다 \u{2014} C:\\Windows\\System32\\config"),
    (NotFound, "C:\\Temp\\gone", "경로를 찾을 수 없습니다 \u{2014} C:\\Temp\\gone"),
    (DeviceNotReady, "E:\\", "드라이브가 준비되지 않았습니다 \u{2014} E:\\"),
    (Sharing, "C:\\Temp\\report.xlsx", "다른 프로그램이 사용 중입니다 \u{2014} C:\\Temp\\report.xlsx"),
    (Unknown, "C:\\Temp", "열 수 없습니다 \u{2014} C:\\Temp"),
    (CredentialConflict, "\\\\10.10.10.23", "다른 자격 증명으로 이미 연결돼 있습니다 \u{2014} net use \\\\10.10.10.23 /delete 후 다시 여세요"),
    (CredentialConflict, "\\\\10.10.10.23\\home\\sub", "다른 자격 증명으로 이미 연결돼 있습니다 \u{2014} net use \\\\10.10.10.23 /delete 후 다시 여세요"),
    (CredentialConflict, "C:\\Temp", "다른 자격 증명으로 이미 연결돼 있습니다 \u{2014} C:\\Temp"),
    (NotFound, "C:\\사진\\2026 여름\\a.jpg", "경로를 찾을 수 없습니다 \u{2014} C:\\사진\\2026 여름\\a.jpg"),
    // Derived from code: the display form, never the `\\?\` internal value.
    (AccessDenied, "\\\\?\\C:\\Users", "액세스가 거부되었습니다 \u{2014} C:\\Users"),
    (NotFound, "\\\\nas\\share\\x", "경로를 찾을 수 없습니다 \u{2014} \\\\nas\\share\\x"),
];

#[test]
fn s01_9_3_location_error_wording() {
    for &(kind, path, expected) in DESCRIBE {
        assert_eq!(describe(kind, &loc(path)), expected, "{kind:?} at {path}");
    }
}

#[test]
fn s01_9_3_reasons_are_distinct_korean_only() {
    let at = loc("C:\\Temp");
    let reasons: Vec<String> = ALL
        .iter()
        .map(|&k| {
            let text = describe(k, &at);
            text.split(EM).next().expect("reason").to_string()
        })
        .collect();
    for (i, r) in reasons.iter().enumerate() {
        assert!(
            !r.chars().any(|c| c.is_ascii_alphabetic()),
            "ASCII letters in {r}"
        );
        assert!(
            reasons[i + 1..].iter().all(|o| o != r),
            "duplicate reason {r}"
        );
    }
}

/// (kind, wording for the tool `VS Code`)
#[rustfmt::skip]
const TOOL: &[(ErrorKind, &str)] = &[
    (NotFound, "VS Code 을(를) 찾을 수 없습니다"),
    (AccessDenied, "VS Code 을(를) 실행할 권한이 없습니다"),
    (DeviceNotReady, "VS Code 을(를) 열지 못했습니다"),
    (Sharing, "VS Code 을(를) 열지 못했습니다"),
    (CredentialConflict, "VS Code 을(를) 열지 못했습니다"),
    (Unknown, "VS Code 을(를) 열지 못했습니다"),
];

#[test]
fn s01_9_5_external_tool_wording() {
    for &(kind, expected) in TOOL {
        assert_eq!(tool_failure(kind, "VS Code"), expected, "{kind:?}");
    }
    assert_eq!(
        tool_failure(NotFound, "Windows Terminal"),
        "Windows Terminal 을(를) 찾을 수 없습니다"
    );
}
