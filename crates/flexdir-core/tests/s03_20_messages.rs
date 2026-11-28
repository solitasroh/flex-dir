//! Spec 03 §20 (with §12.4): address, name and operation failure wording.
use flexdir_core::error::{name_error, operation_failed, parse_error};
use flexdir_core::location::{ChildNameError, ParseError};

/// (reason, typed address, wording)
#[rustfmt::skip]
const ADDRESS: &[(ParseError, &str, &str)] = &[
    (ParseError::Empty, "", "경로를 입력하세요"),
    (ParseError::Empty, "   ", "경로를 입력하세요"),
    (ParseError::RelativePath, "work", "전체 경로를 입력하세요 \u{2014} work"),
    (ParseError::RelativePath, "  work\\a  ", "전체 경로를 입력하세요 \u{2014} work\\a"),
    (ParseError::AlternateDataStream, "C:\\a:b", "경로에 ':' 를 쓸 수 없습니다 \u{2014} C:\\a:b"),
    (ParseError::InvalidCharacter, "C:\\a|b", "경로에 쓸 수 없는 문자가 있습니다 \u{2014} C:\\a|b"),
    (ParseError::NetworkPathIncomplete, "\\\\", "서버 이름이 없습니다 \u{2014} \\\\서버\\공유 형태로 입력하세요 \u{2014} \\\\"),
];

#[test]
fn s03_20_2_address_wording() {
    for &(reason, input, expected) in ADDRESS {
        assert_eq!(parse_error(reason, input), expected, "{reason:?} {input:?}");
    }
}

/// (reason, typed name, wording); the name is shown as typed, not trimmed.
#[rustfmt::skip]
const NAME: &[(ChildNameError, &str, &str)] = &[
    (ChildNameError::Empty, "   ", "이름을 입력하세요"),
    (ChildNameError::Empty, "", "이름을 입력하세요"),
    (ChildNameError::Separator, "a/b", "이름에 '\\' 나 '/' 를 쓸 수 없습니다 \u{2014} a/b"),
    (ChildNameError::Separator, "a\\b", "이름에 '\\' 나 '/' 를 쓸 수 없습니다 \u{2014} a\\b"),
    (ChildNameError::RelativeElement, "..", "이름으로 쓸 수 없습니다 \u{2014} .."),
    (ChildNameError::InvalidCharacter, " a|b ", "이름에 쓸 수 없는 문자가 있습니다: \\ / : * ? \" < > | \u{2014}  a|b "),
];

#[test]
fn s03_12_4_name_wording() {
    for &(reason, input, expected) in NAME {
        assert_eq!(name_error(reason, input), expected, "{reason:?} {input:?}");
    }
}

#[test]
fn s03_20_5_other_failure_wording() {
    assert_eq!(
        operation_failed("disk on fire"),
        "작업을 마치지 못했습니다 \u{2014} disk on fire"
    );
}
