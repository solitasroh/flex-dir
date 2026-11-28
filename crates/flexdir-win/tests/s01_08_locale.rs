//! Spec 01 §8 display formats fed from the OS: the culture values and the time zone read
//! here must make `flexdir_core::item::format` print what .NET prints on this machine.
//! The reference is `pwsh`, a .NET runtime reading the same user settings.
#![cfg(windows)]

use std::collections::HashMap;
use std::process::Command;
use std::sync::OnceLock;

use flexdir_core::item::{format, TimeZone, UtcTicks};
use flexdir_win::locale::{culture, reescape, separator, LocalZone};

/// Unix seconds: AM and PM, single- and double-digit hours, both ends of the year, a
/// pre-2000 date, and Korea's 1988 summer (DST then, per the OS's zone data).
const INSTANTS: &[i64] = &[
    1_772_600_767, // 2026-03-04 05:06:07Z
    1_772_640_000, // 2026-03-04 16:00Z
    1_767_225_599, // 2025-12-31 23:59:59Z
    1_735_689_600, // 2025-01-01 00:00Z
    946_684_800,   // 2000-01-01 00:00Z
    583_718_400,   // 1988-07-01 00:00Z
    0,
];
const NUMBERS: &[i64] = &[0, 7, 999, 1_000, 1_234_567, 9_876_543_210];

fn unix_to_ticks(s: i64) -> UtcTicks {
    UtcTicks(621_355_968_000_000_000 + s * 10_000_000)
}

/// One pwsh run for every reference value, as `key=value` lines.
fn dotnet() -> &'static HashMap<String, String> {
    static VALUES: OnceLock<HashMap<String, String>> = OnceLock::new();
    VALUES.get_or_init(|| {
        let instants = INSTANTS
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let numbers = NUMBERS
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let script = format!(
            r#"[Console]::OutputEncoding = [Text.Encoding]::UTF8
$c = [cultureinfo]::CurrentCulture; $d = $c.DateTimeFormat; $n = $c.NumberFormat
"ShortDatePattern=$($d.ShortDatePattern)"
"ShortTimePattern=$($d.ShortTimePattern)"
"DateSeparator=$($d.DateSeparator)"
"TimeSeparator=$($d.TimeSeparator)"
"AMDesignator=$($d.AMDesignator)"
"PMDesignator=$($d.PMDesignator)"
"NumberGroupSeparator=$($n.NumberGroupSeparator)"
"NumberDecimalSeparator=$($n.NumberDecimalSeparator)"
foreach ($s in @({instants})) {{
  $u = [DateTimeOffset]::FromUnixTimeSeconds($s)
  $l = [TimeZoneInfo]::ConvertTime($u, [TimeZoneInfo]::Local)
  "offset$s=$([TimeZoneInfo]::Local.GetUtcOffset($u).TotalMinutes)"
  "time$s=$($l.ToString($d.ShortDatePattern, $c) + ' ' + $l.ToString($d.ShortTimePattern, $c))"
}}
foreach ($v in @({numbers})) {{
  "N0$v=$($v.ToString('N0', $c))"
  "N1$v=$(($v / 1048576.0).ToString('N1', $c))"
}}"#
        );
        let out = Command::new("pwsh")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .expect("pwsh runs");
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout)
            .expect("UTF-8 output")
            .lines()
            .filter_map(|l| {
                l.split_once('=')
                    .map(|(k, v)| (k.to_string(), v.to_string()))
            })
            .collect()
    })
}

fn net(key: &str) -> &'static str {
    dotnet()
        .get(key)
        .unwrap_or_else(|| panic!("pwsh gave no {key}"))
}

#[test]
fn s01_8_culture_values_match_dotnet() {
    let c = culture();
    assert_eq!(c.short_date, net("ShortDatePattern"));
    assert_eq!(c.short_time, net("ShortTimePattern"));
    assert_eq!(c.date_separator, net("DateSeparator"));
    assert_eq!(c.time_separator, net("TimeSeparator"));
    assert_eq!(c.am, net("AMDesignator"));
    assert_eq!(c.pm, net("PMDesignator"));
    assert_eq!(c.group_separator, net("NumberGroupSeparator"));
    assert_eq!(c.decimal_separator, net("NumberDecimalSeparator"));
}

#[test]
fn s01_8_zone_offsets_match_dotnet() {
    for &s in INSTANTS {
        let ours = LocalZone.offset_minutes_at(unix_to_ticks(s));
        assert_eq!(ours.to_string(), net(&format!("offset{s}")), "at {s}");
    }
}

/// A file's time has parts of a millisecond; the offset is that of its whole second.
#[test]
fn s01_8_zone_offset_does_not_depend_on_the_part_of_a_second() {
    for &s in INSTANTS {
        let whole = unix_to_ticks(s);
        for part in [1, 9_999, 10_000, 1_234_567, 9_999_999] {
            assert_eq!(
                LocalZone.offset_minutes_at(UtcTicks(whole.0 + part)),
                LocalZone.offset_minutes_at(whole),
                "{s} and {part} ticks"
            );
        }
    }
}

#[test]
fn s01_8_modified_column_matches_dotnet() {
    let c = culture();
    for &s in INSTANTS {
        let ours = format::modified(Some(unix_to_ticks(s)), &LocalZone, &c);
        assert_eq!(ours, net(&format!("time{s}")), "at {s}");
    }
}

#[test]
fn s01_8_digit_groups_and_decimals_match_dotnet() {
    let c = culture();
    for &v in NUMBERS {
        assert_eq!(
            format::count(v as u64, &c),
            net(&format!("N0{v}")),
            "N0 {v}"
        );
        if v >= 1 << 20 {
            // `size` picks MB below 1 GiB and GB above; compare the MB-sized numbers only.
            if v < 1 << 30 {
                assert_eq!(
                    format::size(v, false, &c),
                    format!("{} MB", net(&format!("N1{v}"))),
                    "N1 {v}"
                );
            }
        }
    }
}

// .NET `CultureData.ReescapeWin32String`: NLS quotes with '' inside quotes, .NET with \'.
#[rustfmt::skip]
const REESCAPE: &[(&str, &str)] = &[
    ("yyyy-MM-dd", "yyyy-MM-dd"),
    ("tt h:mm", "tt h:mm"),
    ("d' de 'MMMM", "d' de 'MMMM"),
    // Derived from code: a doubled quote inside quotes, and a backslash.
    ("'o''clock' h", "'o\\'clock' h"),
    ("h\\m", "h\\\\m"),
];

#[test]
fn s01_8_nls_patterns_are_reescaped_as_dotnet_does() {
    for &(nls, dotnet) in REESCAPE {
        assert_eq!(reescape(nls), dotnet, "{nls}");
    }
}

// .NET `CultureData.GetSeparator`: the text between the first field run and the next field.
#[rustfmt::skip]
const SEPARATORS: &[(&str, &str, &str)] = &[
    ("yyyy-MM-dd", "dyM", "-"),
    ("dd.MM.yyyy", "dyM", "."),
    ("yyyy'년 'M'월 'd'일'", "dyM", "년 "),
    ("tt h:mm:ss", "Hhms", ":"),
    ("HH.mm.ss", "Hhms", "."),
    // Derived from code: no second field, no separator.
    ("yyyy", "dyM", ""),
];

#[test]
fn s01_8_separators_come_from_the_pattern() {
    for &(pattern, parts, sep) in SEPARATORS {
        assert_eq!(separator(pattern, parts), sep, "{pattern}");
    }
}
