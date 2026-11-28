//! Typed member reads with System.Text.Json deserialization rules, shared by the codecs.
//!
//! A nullable member reads `null` as `None`. A non-nullable one (`.ok_or(Malformed)` at the
//! call) fails the whole file on `null` but reads a missing member as its default. A wrong
//! JSON type fails the whole file either way.
use super::json::{Malformed, Value};

/// One object member as the parser keeps it: UTF-16 name and value.
pub(crate) type Member = (Vec<u16>, Value);

/// Every occurrence of `name`, in file order. STJ reads each one; the last wins.
pub(crate) fn named<'a>(members: &'a [Member], name: &'a str) -> impl Iterator<Item = &'a Value> {
    members
        .iter()
        .filter(move |(k, _)| k.iter().copied().eq(name.encode_utf16()))
        .map(|(_, v)| v)
}

pub(crate) fn object_of(v: &Value) -> Result<Option<&[Member]>, Malformed> {
    match v {
        Value::Object(m) => Ok(Some(m)),
        Value::Null => Ok(None),
        _ => Err(Malformed),
    }
}

pub(crate) fn array_of(v: &Value) -> Result<Option<&[Value]>, Malformed> {
    match v {
        Value::Array(a) => Ok(Some(a)),
        Value::Null => Ok(None),
        _ => Err(Malformed),
    }
}

/// A .NET string cannot come from an escaped unpaired surrogate: STJ fails the read.
pub(crate) fn is_dotnet_string(s: &[u16]) -> bool {
    char::decode_utf16(s.iter().copied()).all(|c| c.is_ok())
}

pub(crate) fn text_of(v: &Value) -> Result<Option<&[u16]>, Malformed> {
    match v {
        Value::String(s) if is_dotnet_string(s) => Ok(Some(s)),
        Value::Null => Ok(None),
        _ => Err(Malformed),
    }
}

pub(crate) fn bool_of(v: &Value) -> Result<Option<bool>, Malformed> {
    match v {
        Value::Bool(b) => Ok(Some(*b)),
        Value::Null => Ok(None),
        _ => Err(Malformed),
    }
}

/// STJ `GetDouble`: out-of-range text reads as infinity, not an error.
pub(crate) fn f64_of(v: &Value) -> Result<Option<f64>, Malformed> {
    match v {
        Value::Number(n) => Ok(Some(n.as_f64())),
        Value::Null => Ok(None),
        _ => Err(Malformed),
    }
}

pub(crate) fn i32_of(v: &Value) -> Result<Option<i32>, Malformed> {
    match v {
        Value::Number(n) => n.as_i32().map(Some).ok_or(Malformed),
        Value::Null => Ok(None),
        _ => Err(Malformed),
    }
}

/// `JsonStringEnumConverter` (view-state): a name as `Enum.TryParse` reads it, or a JSON
/// integer; anything else (an unknown name, `""`) fails the whole file.
pub(crate) fn enum_of(v: &Value, names: &[&str]) -> Result<Option<i32>, Malformed> {
    match v {
        Value::String(s) => parse_enum(s, names).map(Some).ok_or(Malformed),
        Value::Number(n) => n.as_i32().map(Some).ok_or(Malformed),
        Value::Null => Ok(None),
        _ => Err(Malformed),
    }
}

/// .NET `char.IsWhiteSpace` (`string.Trim`, `IsNullOrWhiteSpace`).
fn is_white_space(u: u16) -> bool {
    char::from_u32(u32::from(u)).is_some_and(char::is_whitespace)
}

pub(crate) fn trim(s: &[u16]) -> &[u16] {
    let start = s
        .iter()
        .position(|&u| !is_white_space(u))
        .unwrap_or(s.len());
    let end = s
        .iter()
        .rposition(|&u| !is_white_space(u))
        .map_or(start, |i| i + 1);
    &s[start..end]
}

/// .NET `Enum.TryParse(text, ignoreCase: true)` over an enum whose values are `0..names.len()`:
/// trimmed; a leading digit or sign means an `int`; otherwise comma-separated names OR-ed.
/// Undefined values pass, as in .NET.
pub(crate) fn parse_enum(text: &[u16], names: &[&str]) -> Option<i32> {
    let t = trim(text);
    let first = *t.first()?;
    if (u16::from(b'0')..=u16::from(b'9')).contains(&first)
        || first == u16::from(b'-')
        || first == u16::from(b'+')
    {
        return String::from_utf16(t).ok()?.parse().ok();
    }
    let mut value = 0;
    for part in t.split(|&u| u == u16::from(b',')) {
        let part = trim(part);
        let index = names.iter().position(|n| {
            crate::text::cmp_ignore_case(part, &n.encode_utf16().collect::<Vec<u16>>()).is_eq()
        })?;
        value |= index as i32;
    }
    Some(value)
}
