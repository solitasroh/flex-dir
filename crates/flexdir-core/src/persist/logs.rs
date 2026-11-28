//! Line formats of `usage.log` (spec 02 §19.6), `error.log` (06 §11.5) and `perf.log`
//! (06 §12.1). Times are formatted here, culture-free; the clock and the offset are inputs.
use std::time::Duration;

use super::json::decode_text;
use crate::item::UtcTicks;

const TICKS_PER_SECOND: i64 = 10_000_000;
/// Days from 0001-01-01 to 1970-01-01.
const DAYS_TO_UNIX_EPOCH: i64 = 719_162;

/// Gregorian date of a day count from 1970-01-01 (H. Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// .NET `DateTimeOffset.ToString("yyyy-MM-ddTHH:mm:sszzz", InvariantCulture)`.
pub fn iso_local(utc: UtcTicks, offset_minutes: i32) -> String {
    let local = utc.0 + i64::from(offset_minutes) * 60 * TICKS_PER_SECOND;
    let seconds = local.div_euclid(TICKS_PER_SECOND);
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    let (year, month, day) = civil(days - DAYS_TO_UNIX_EPOCH);
    let sign = if offset_minutes < 0 { '-' } else { '+' };
    let offset = offset_minutes.unsigned_abs();
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}{sign}{:02}:{:02}",
        of_day / 3_600,
        of_day % 3_600 / 60,
        of_day % 60,
        offset / 60,
        offset % 60
    )
}

/// One line per day; the caller writes it only when `usage_last_day` differs from today.
pub fn usage_line(local_iso: &str) -> String {
    format!("{local_iso}\r\n")
}

/// `File.ReadAllLines` line breaks: CRLF, LF or CR; no empty line after the last break.
fn lines(text: &[u16]) -> Vec<&[u16]> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < text.len() {
        match text[i] {
            0x0D | 0x0A => {
                out.push(&text[start..i]);
                if text[i] == 0x0D && text.get(i + 1) == Some(&0x0A) {
                    i += 1;
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}

/// `DateOnly.TryParseExact(text, "yyyy-MM-dd", InvariantCulture)`: ASCII digits only.
fn day(text: &[u16]) -> Option<String> {
    let s = String::from_utf16(text).ok()?;
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let number = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = &b[r];
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0, |n, d| n * 10 + i64::from(d - b'0')))
    };
    let (year, month, date) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    ((1..=9_999).contains(&year) && (1..=days_in_month).contains(&date)).then_some(s)
}

/// The day of the last line at least 10 units long, if its first 10 units are a date.
pub fn usage_last_day(file: &[u8]) -> Option<String> {
    let text = decode_text(file);
    let last = lines(&text).into_iter().rev().find(|l| l.len() >= 10)?;
    day(&last[..10])
}

/// One `error.log` entry, ended by an empty line so multi-line details stay apart.
pub fn error_entry(local_iso: &str, recovered: bool, details: &str) -> String {
    let verdict = if recovered { "recovered" } else { "fatal" };
    format!("{local_iso}\t{verdict}\t{details}\r\n\r\n")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PerfPoint {
    ColdStart,
    WindowShown,
    FirstItem,
}

impl PerfPoint {
    /// (name in the file, budget in ms), spec 06 §12.1.
    fn row(self) -> (&'static str, u64) {
        match self {
            PerfPoint::ColdStart => ("ColdStart", 1_500),
            PerfPoint::WindowShown => ("WindowShown", 100),
            PerfPoint::FirstItem => ("FirstItem", 150),
        }
    }
    pub fn name(self) -> &'static str {
        self.row().0
    }
    pub fn budget(self) -> Duration {
        Duration::from_millis(self.row().1)
    }
}

/// Milliseconds are truncated; the verdict compares the untruncated time.
pub fn perf_line(local_iso: &str, point: PerfPoint, elapsed: Duration) -> String {
    let (name, budget_ms) = point.row();
    let verdict = if elapsed <= point.budget() {
        "ok"
    } else {
        "over"
    };
    format!(
        "{local_iso}\t{name}\t{}\t{budget_ms}\t{verdict}\r\n",
        elapsed.as_millis()
    )
}
