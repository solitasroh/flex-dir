//! Failure kinds and the status-line wording for them. Spec 01 §9, 02 §0.3 and §3.3, 03 §12.4
//! and §20.
//!
//! Kind and wording share a file: two places phrasing the same failure drift apart.
use crate::location::{ChildNameError, Location, ParseError};

/// Splits reason from subject in every message (U+2014 with spaces, spec 01 §0.2).
const SEP: &str = " \u{2014} ";

/// The point is telling a path problem from a permission problem: the user fixes them
/// differently. Success is not a kind; `classify` returns `None` for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    AccessDenied,
    NotFound,
    /// Empty card reader and the like.
    DeviceNotReady,
    Sharing,
    /// Already connected to the server with other credentials. Not folded into
    /// `AccessDenied`: fixing the password does not help, only dropping the session does.
    CredentialConflict,
    Unknown,
}

/// Directory enumeration and every other path except the share list. Only codes seen in the
/// field are listed; cancellation (1223) is the token's business, so it stays `Unknown`.
const GENERAL: &[(u32, ErrorKind)] = &[
    (2, ErrorKind::NotFound),
    (3, ErrorKind::NotFound),
    (5, ErrorKind::AccessDenied),
    (15, ErrorKind::NotFound),
    (19, ErrorKind::AccessDenied),
    (21, ErrorKind::DeviceNotReady),
    (32, ErrorKind::Sharing),
    (53, ErrorKind::NotFound),
    (67, ErrorKind::NotFound),
    (1219, ErrorKind::CredentialConflict),
    (1314, ErrorKind::AccessDenied),
];

/// `WNetEnumResourceW` reports through other codes than directory enumeration does.
const SHARE_LIST: &[(u32, ErrorKind)] = &[
    (5, ErrorKind::AccessDenied),
    (1326, ErrorKind::AccessDenied),
    (1311, ErrorKind::AccessDenied),
    (1219, ErrorKind::CredentialConflict),
    (52, ErrorKind::NotFound),
    (53, ErrorKind::NotFound),
    (64, ErrorKind::NotFound),
    (67, ErrorKind::NotFound),
    (1231, ErrorKind::NotFound),
    (1232, ErrorKind::NotFound),
];

fn lookup(table: &[(u32, ErrorKind)], code: u32) -> ErrorKind {
    table
        .iter()
        .find(|&&(c, _)| c == code)
        .map_or(ErrorKind::Unknown, |&(_, k)| k)
}

/// Win32 code to kind; `None` only for `ERROR_SUCCESS`.
pub fn classify(code: u32) -> Option<ErrorKind> {
    (code != 0).then(|| lookup(GENERAL, code))
}

/// The share list's own table; its callers only pass failures, so 0 is `Unknown` too.
pub fn classify_share_list(code: u32) -> ErrorKind {
    lookup(SHARE_LIST, code)
}

/// `{reason} — {display path}`. A credential conflict on a network path names the command
/// that fixes it instead, against the server: SMB keeps one session per server, so
/// `net use \\server\share /delete` would fail. The command is not translated.
pub fn describe(kind: ErrorKind, at: &Location) -> String {
    let reason = match kind {
        ErrorKind::AccessDenied => "액세스가 거부되었습니다",
        ErrorKind::NotFound => "경로를 찾을 수 없습니다",
        ErrorKind::DeviceNotReady => "드라이브가 준비되지 않았습니다",
        ErrorKind::Sharing => "다른 프로그램이 사용 중입니다",
        ErrorKind::CredentialConflict => "다른 자격 증명으로 이미 연결돼 있습니다",
        ErrorKind::Unknown => "열 수 없습니다",
    };
    match (kind, at.server()) {
        (ErrorKind::CredentialConflict, Some(server)) => {
            format!(
                "{reason}{SEP}net use {} /delete 후 다시 여세요",
                server.display().to_display()
            )
        }
        _ => format!("{reason}{SEP}{}", at.display().to_display()),
    }
}

/// Deliberately not `describe`'s wording: "path not found" would make the user think their
/// folder vanished. `tool` is what failed to open (`VS Code`, `Windows Terminal`).
pub fn tool_failure(kind: ErrorKind, tool: &str) -> String {
    match kind {
        ErrorKind::NotFound => format!("{tool} 을(를) 찾을 수 없습니다"),
        ErrorKind::AccessDenied => format!("{tool} 을(를) 실행할 권한이 없습니다"),
        ErrorKind::DeviceNotReady
        | ErrorKind::Sharing
        | ErrorKind::CredentialConflict
        | ErrorKind::Unknown => format!("{tool} 을(를) 열지 못했습니다"),
    }
}

/// `{reason} — {subject}`, or the reason alone when the input is blank. `str::trim` is the
/// same white-space rule as .NET's (`char::is_whitespace`).
fn with_subject(reason: &str, input: &str, subject: &str) -> String {
    if input.trim().is_empty() {
        reason.to_string()
    } else {
        format!("{reason}{SEP}{subject}")
    }
}

/// Address bar rejection; the address is shown trimmed.
pub fn parse_error(e: ParseError, input: &str) -> String {
    let reason = match e {
        ParseError::Empty => "경로를 입력하세요",
        ParseError::RelativePath => "전체 경로를 입력하세요",
        ParseError::AlternateDataStream => "경로에 ':' 를 쓸 수 없습니다",
        ParseError::InvalidCharacter => "경로에 쓸 수 없는 문자가 있습니다",
        ParseError::NetworkPathIncomplete => {
            "서버 이름이 없습니다 \u{2014} \\\\서버\\공유 형태로 입력하세요"
        }
    };
    with_subject(reason, input, input.trim())
}

/// Rename or new-folder rejection; the name is shown exactly as typed.
pub fn name_error(e: ChildNameError, input: &str) -> String {
    let reason = match e {
        ChildNameError::Empty => "이름을 입력하세요",
        ChildNameError::Separator => "이름에 '\\' 나 '/' 를 쓸 수 없습니다",
        ChildNameError::RelativeElement => "이름으로 쓸 수 없습니다",
        ChildNameError::InvalidCharacter => {
            "이름에 쓸 수 없는 문자가 있습니다: \\ / : * ? \" < > |"
        }
    };
    with_subject(reason, input, input)
}

/// A failure nothing could classify (executor panic, out-of-contract error).
pub fn operation_failed(detail: &str) -> String {
    format!("작업을 마치지 못했습니다{SEP}{detail}")
}
