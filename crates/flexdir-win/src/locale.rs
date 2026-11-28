//! The user's culture formats and time zone, read from the OS for `flexdir_core::item::format`.
//!
//! .NET on Windows runs on ICU, but for the current culture it applies the user's NLS
//! overrides, so these are the `GetLocaleInfoEx` user values, reshaped the way .NET's
//! `CultureData` reshapes them. The separators are derived from the patterns, as .NET does,
//! not read from the obsolete `LOCALE_SDATE`/`LOCALE_STIME`.
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    GetLocaleInfoEx, LOCALE_S1159, LOCALE_S2359, LOCALE_SDECIMAL, LOCALE_SSHORTDATE,
    LOCALE_SSHORTTIME, LOCALE_STHOUSAND, LOCALE_STIMEFORMAT,
};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, GetDynamicTimeZoneInformation, SystemTimeToFileTime,
    SystemTimeToTzSpecificLocalTimeEx, DYNAMIC_TIME_ZONE_INFORMATION,
};

use flexdir_core::item::{Culture, TimeZone, UtcTicks};

use crate::until_nul;

/// Read once at startup; .NET caches `CurrentCulture` the same way.
pub fn culture() -> Culture {
    let short_date = reescape(&info(LOCALE_SSHORTDATE));
    let long_time = reescape(&info(LOCALE_STIMEFORMAT));
    Culture {
        group_separator: info(LOCALE_STHOUSAND),
        decimal_separator: info(LOCALE_SDECIMAL),
        date_separator: separator(&short_date, "dyM"),
        time_separator: separator(&long_time, "Hhms"),
        short_time: reescape(&info(LOCALE_SSHORTTIME)),
        short_date,
        am: info(LOCALE_S1159),
        pm: info(LOCALE_S2359),
    }
}

fn info(lctype: u32) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: NULL locale name is LOCALE_NAME_USER_DEFAULT; the buffer length is passed.
    let n = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), lctype, Some(&mut buf)) };
    if n <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(until_nul(&buf))
}

/// .NET `CultureData.ReescapeWin32String`: NLS writes a quote inside quotes as `''`, .NET
/// pattern syntax as `\'`; a backslash, literal in NLS, is an escape in .NET.
pub fn reescape(nls: &str) -> String {
    let mut out = String::with_capacity(nls.len());
    let mut in_quote = false;
    let mut chars = nls.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' if in_quote && chars.peek() == Some(&'\'') => {
                chars.next();
                out.push_str("\\'");
                continue;
            }
            '\'' => in_quote = !in_quote,
            '\\' => {
                out.push_str("\\\\");
                continue;
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

/// .NET `CultureData.GetSeparator`: the unescaped text between the first run of one of
/// `parts` and the next part character; empty when there is no second part.
pub fn separator(pattern: &str, parts: &str) -> String {
    let p: Vec<char> = pattern.chars().collect();
    let Some(first) = index_of_part(&p, 0, parts) else {
        return String::new();
    };
    let start = first + p[first..].iter().take_while(|&&c| c == p[first]).count();
    match index_of_part(&p, start, parts) {
        Some(end) => unescape(&p[start..end]),
        None => String::new(),
    }
}

fn index_of_part(p: &[char], from: usize, parts: &str) -> Option<usize> {
    let mut in_quote = false;
    let mut i = from;
    while i < p.len() {
        if !in_quote && parts.contains(p[i]) {
            return Some(i);
        }
        match p[i] {
            '\\' if matches!(p.get(i + 1), Some('\'') | Some('\\')) => i += 1,
            '\'' => in_quote = !in_quote,
            _ => {}
        }
        i += 1;
    }
    None
}

/// .NET `CultureData.UnescapeNlsString`: quotes dropped, a backslash takes the next char.
fn unescape(s: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            '\'' => {}
            '\\' => {
                i += 1;
                if let Some(&c) = s.get(i) {
                    out.push(c);
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// The machine's time zone with its year-by-year daylight rules, as .NET `TimeZoneInfo.Local`.
pub struct LocalZone;

const FROM_0001_TO_1601: i64 = 504_911_232_000_000_000;
const TICKS_PER_MINUTE: i64 = 600_000_000;
const TICKS_PER_MILLISECOND: i64 = 10_000;

impl TimeZone for LocalZone {
    /// Instants before 1601 (outside `FILETIME`) take the 1601 offset.
    fn offset_minutes_at(&self, utc: UtcTicks) -> i32 {
        // Whole milliseconds, which is all `SYSTEMTIME` holds: the part it would drop must
        // not come out of the difference below as a minute less.
        let ft = (utc.0 - FROM_0001_TO_1601).max(0) / TICKS_PER_MILLISECOND * TICKS_PER_MILLISECOND;
        let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
        let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        let mut local = FILETIME::default();
        let utc_ft = FILETIME {
            dwLowDateTime: ft as u32,
            dwHighDateTime: (ft >> 32) as u32,
        };
        // SAFETY: every pointer is a valid local of the type the call fills.
        let ok = unsafe {
            GetDynamicTimeZoneInformation(&mut zone);
            FileTimeToSystemTime(&utc_ft, &mut u).is_ok()
                && SystemTimeToTzSpecificLocalTimeEx(Some(&zone), &u, &mut l).is_ok()
                && SystemTimeToFileTime(&l, &mut local).is_ok()
        };
        if !ok {
            return 0;
        }
        let local = (i64::from(local.dwHighDateTime) << 32) | i64::from(local.dwLowDateTime);
        ((local - ft) / TICKS_PER_MINUTE) as i32
    }
}
