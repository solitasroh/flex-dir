//! The JSON the C# app reads and writes, byte for byte (System.Text.Json defaults).
//!
//! Hand-written instead of `serde_json`: that crate rejects a lone-surrogate escape anywhere
//! in the document (STJ skips one inside an ignored member), has no 64-deep limit, folds the
//! number text (`2` vs `2.0` decides an STJ int read), and its writer escapes differently.
use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(Number),
    /// UTF-16 so `\uD800`-style escapes and non-UTF-8 names survive parsing.
    String(Vec<u16>),
    Array(Vec<Value>),
    /// Members in file order, duplicates kept; readers take the last (STJ does).
    Object(Vec<(Vec<u16>, Value)>),
}

/// The number's JSON text, kept so integer reads can reject `2.0` and `1e1` like STJ.
#[derive(Clone, Debug, PartialEq)]
pub struct Number(String);

/// Not JSON, or JSON of the wrong shape for the record being read. STJ throws `JsonException`
/// for both and the stores treat them alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

const MAX_DEPTH: usize = 64;

impl Number {
    /// .NET `double.ToString("R")` shape: shortest round-trip digits, exponent form outside
    /// 1e-4 <= |v| < 1e17 (`1E+17`, `1E-05`), `-0` kept.
    pub fn from_f64(v: f64) -> Number {
        debug_assert!(v.is_finite(), "STJ cannot write {v}");
        if v == 0.0 {
            return Number(if v.is_sign_negative() { "-0" } else { "0" }.to_string());
        }
        let sci = format!("{:e}", v.abs());
        let (mantissa, exp) = sci.split_once('e').expect("{:e} has an exponent");
        let exp: i32 = exp.parse().expect("{:e} exponent is an integer");
        let digits: String = mantissa.chars().filter(|&c| c != '.').collect();
        let mut out = String::from(if v < 0.0 { "-" } else { "" });
        if !(-4..17).contains(&exp) {
            out.push_str(&digits[..1]);
            if digits.len() > 1 {
                out.push('.');
                out.push_str(&digits[1..]);
            }
            let sign = if exp < 0 { '-' } else { '+' };
            write!(out, "E{sign}{:02}", exp.abs()).expect("write to String");
        } else if exp < 0 {
            out.push_str("0.");
            out.extend(std::iter::repeat_n('0', (-exp - 1) as usize));
            out.push_str(&digits);
        } else {
            let int_len = exp as usize + 1;
            if digits.len() <= int_len {
                out.push_str(&digits);
                out.extend(std::iter::repeat_n('0', int_len - digits.len()));
            } else {
                out.push_str(&digits[..int_len]);
                out.push('.');
                out.push_str(&digits[int_len..]);
            }
        }
        Number(out)
    }
    pub fn from_i64(v: i64) -> Number {
        Number(v.to_string())
    }
    pub fn text(&self) -> &str {
        &self.0
    }
    /// STJ `GetDouble`: out-of-range text reads as infinity, not an error.
    pub fn as_f64(&self) -> f64 {
        self.0.parse().expect("validated JSON number")
    }
    /// STJ `GetInt32`: integer text only, no fraction or exponent, within range.
    pub fn as_i32(&self) -> Option<i32> {
        if self.0.contains(['.', 'e', 'E']) {
            return None;
        }
        self.0.parse().ok()
    }
}

/// `File.ReadAllText`: honors a UTF-8, UTF-16 or UTF-32 byte order mark, otherwise UTF-8;
/// invalid sequences become U+FFFD rather than failing.
pub fn decode_text(bytes: &[u8]) -> Vec<u16> {
    fn units16(body: &[u8], read: fn([u8; 2]) -> u16) -> Vec<u16> {
        let (pairs, odd) = body.as_chunks::<2>();
        // .NET's decoder, like the UTF-8 one, turns an unpaired surrogate into U+FFFD.
        let mut out: Vec<u16> = char::decode_utf16(pairs.iter().map(|&c| read(c)))
            .flat_map(|c| {
                let mut buf = [0u16; 2];
                c.unwrap_or('\u{FFFD}').encode_utf16(&mut buf).to_vec()
            })
            .collect();
        if !odd.is_empty() {
            out.push(0xFFFD);
        }
        out
    }
    fn units32(body: &[u8], read: fn([u8; 4]) -> u32) -> Vec<u16> {
        let (quads, odd) = body.as_chunks::<4>();
        let mut out = Vec::new();
        for &c in quads {
            let ch = char::from_u32(read(c)).unwrap_or('\u{FFFD}');
            let mut buf = [0u16; 2];
            out.extend_from_slice(ch.encode_utf16(&mut buf));
        }
        if !odd.is_empty() {
            out.push(0xFFFD);
        }
        out
    }
    match bytes {
        [0xFF, 0xFE, 0, 0, rest @ ..] => units32(rest, u32::from_le_bytes),
        [0, 0, 0xFE, 0xFF, rest @ ..] => units32(rest, u32::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).encode_utf16().collect(),
        [0xFF, 0xFE, rest @ ..] => units16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => units16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).encode_utf16().collect(),
    }
}

/// System.Text.Json reader defaults: one value, whitespace around it, no comments, no
/// trailing commas, at most 64 nested containers.
pub fn parse(bytes: &[u8]) -> Result<Value, Malformed> {
    let text = decode_text(bytes);
    let mut p = Parser { s: &text, i: 0 };
    p.skip_ws();
    let v = p.value(0)?;
    p.skip_ws();
    if p.i == text.len() {
        Ok(v)
    } else {
        Err(Malformed)
    }
}

struct Parser<'a> {
    s: &'a [u16],
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u16> {
        self.s.get(self.i).copied()
    }
    fn eat(&mut self, c: u8) -> bool {
        if self.peek() == Some(u16::from(c)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, c: u8) -> Result<(), Malformed> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(Malformed)
        }
    }
    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(0x20 | 0x09 | 0x0A | 0x0D)) {
            self.i += 1;
        }
    }
    fn literal(&mut self, word: &str, v: Value) -> Result<Value, Malformed> {
        for b in word.bytes() {
            self.expect(b)?;
        }
        Ok(v)
    }
    fn value(&mut self, depth: usize) -> Result<Value, Malformed> {
        match self.peek().ok_or(Malformed)? {
            0x7B => self.object(depth + 1),
            0x5B => self.array(depth + 1),
            0x22 => self.string().map(Value::String),
            0x74 => self.literal("true", Value::Bool(true)),
            0x66 => self.literal("false", Value::Bool(false)),
            0x6E => self.literal("null", Value::Null),
            _ => self.number().map(Value::Number),
        }
    }
    fn object(&mut self, depth: usize) -> Result<Value, Malformed> {
        if depth > MAX_DEPTH {
            return Err(Malformed);
        }
        self.expect(b'{')?;
        let mut members = Vec::new();
        self.skip_ws();
        if self.eat(b'}') {
            return Ok(Value::Object(members));
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            self.expect(b':')?;
            self.skip_ws();
            members.push((key, self.value(depth)?));
            self.skip_ws();
            if self.eat(b'}') {
                return Ok(Value::Object(members));
            }
            self.expect(b',')?;
        }
    }
    fn array(&mut self, depth: usize) -> Result<Value, Malformed> {
        if depth > MAX_DEPTH {
            return Err(Malformed);
        }
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.eat(b']') {
            return Ok(Value::Array(items));
        }
        loop {
            self.skip_ws();
            items.push(self.value(depth)?);
            self.skip_ws();
            if self.eat(b']') {
                return Ok(Value::Array(items));
            }
            self.expect(b',')?;
        }
    }
    fn hex4(&mut self) -> Result<u16, Malformed> {
        let digits = self.s.get(self.i..self.i + 4).ok_or(Malformed)?;
        let text = String::from_utf16(digits).map_err(|_| Malformed)?;
        if !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Malformed);
        }
        self.i += 4;
        u16::from_str_radix(&text, 16).map_err(|_| Malformed)
    }
    fn string(&mut self) -> Result<Vec<u16>, Malformed> {
        self.expect(b'"')?;
        let mut out = Vec::new();
        loop {
            let u = self.peek().ok_or(Malformed)?;
            self.i += 1;
            match u {
                0x22 => return Ok(out),
                0x5C => {
                    let e = self.peek().ok_or(Malformed)?;
                    self.i += 1;
                    out.push(match e {
                        0x22 | 0x5C | 0x2F => e,
                        0x62 => 0x08,
                        0x66 => 0x0C,
                        0x6E => 0x0A,
                        0x72 => 0x0D,
                        0x74 => 0x09,
                        0x75 => self.hex4()?,
                        _ => return Err(Malformed),
                    });
                }
                0x00..=0x1F => return Err(Malformed),
                _ => out.push(u),
            }
        }
    }
    fn digits(&mut self) -> usize {
        let start = self.i;
        while matches!(self.peek(), Some(0x30..=0x39)) {
            self.i += 1;
        }
        self.i - start
    }
    fn number(&mut self) -> Result<Number, Malformed> {
        let start = self.i;
        self.eat(b'-');
        if self.eat(b'0') {
            if matches!(self.peek(), Some(0x30..=0x39)) {
                return Err(Malformed);
            }
        } else if self.digits() == 0 {
            return Err(Malformed);
        }
        if self.eat(b'.') && self.digits() == 0 {
            return Err(Malformed);
        }
        if self.eat(b'e') || self.eat(b'E') {
            let _ = self.eat(b'+') || self.eat(b'-');
            if self.digits() == 0 {
                return Err(Malformed);
            }
        }
        let text = String::from_utf16(&self.s[start..self.i]).map_err(|_| Malformed)?;
        Ok(Number(text))
    }
}

/// System.Text.Json `WriteIndented` with the default encoder: two spaces, CRLF, `": "`,
/// non-ASCII and `"&'+<>`` ` `` as `\uXXXX`, no trailing newline.
pub fn write(v: &Value) -> Vec<u8> {
    let mut out = String::new();
    write_value(&mut out, v, 0);
    out.into_bytes()
}

fn newline(out: &mut String, depth: usize) {
    out.push_str("\r\n");
    out.extend(std::iter::repeat_n(' ', depth * 2));
}

fn write_value(out: &mut String, v: &Value, depth: usize) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(n.text()),
        Value::String(s) => write_string(out, s),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Object(members) if members.is_empty() => out.push_str("{}"),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, depth + 1);
                write_value(out, item, depth + 1);
            }
            newline(out, depth);
            out.push(']');
        }
        Value::Object(members) => {
            out.push('{');
            for (i, (key, item)) in members.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                newline(out, depth + 1);
                write_string(out, key);
                out.push_str(": ");
                write_value(out, item, depth + 1);
            }
            newline(out, depth);
            out.push('}');
        }
    }
}

fn write_string(out: &mut String, s: &[u16]) {
    out.push('"');
    let mut i = 0;
    while i < s.len() {
        let u = s[i];
        i += 1;
        match u {
            0xD800..=0xDBFF if matches!(s.get(i), Some(0xDC00..=0xDFFF)) => {
                write!(out, "\\u{u:04X}\\u{:04X}", s[i]).expect("write to String");
                i += 1;
            }
            // The C# writer replaces an unpaired surrogate; its reader rejects the escape.
            0xD800..=0xDFFF => out.push_str("\\uFFFD"),
            0x08 => out.push_str("\\b"),
            0x09 => out.push_str("\\t"),
            0x0A => out.push_str("\\n"),
            0x0C => out.push_str("\\f"),
            0x0D => out.push_str("\\r"),
            0x5C => out.push_str("\\\\"),
            0x20..=0x7E if !b"\"&'+<>`".contains(&(u as u8)) => out.push(char::from(u as u8)),
            _ => write!(out, "\\u{u:04X}").expect("write to String"),
        }
    }
    out.push('"');
}

pub fn string(s: &str) -> Value {
    Value::String(s.encode_utf16().collect())
}

pub fn object(members: Vec<(&str, Value)>) -> Value {
    Value::Object(
        members
            .into_iter()
            .map(|(k, v)| (k.encode_utf16().collect(), v))
            .collect(),
    )
}
