//! Listing entries and the pure transforms over them. Spec 01 §3-§4, §7-§12.
use std::sync::Arc;

use crate::location::Location;
use crate::sort::{ItemOrder, SortKey, SortSpec};
use crate::text::{lower, Name, WStr};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags(u8);
impl Flags {
    pub const NONE: Flags = Flags(0);
    pub const DIRECTORY: Flags = Flags(1 << 0);
    pub const HIDDEN: Flags = Flags(1 << 1);
    pub const SYSTEM: Flags = Flags(1 << 2);
    pub const REPARSE: Flags = Flags(1 << 3);
    pub const OFFLINE: Flags = Flags(1 << 4);
    pub const CLOUD: Flags = Flags(1 << 5);
    pub fn contains(self, f: Flags) -> bool {
        self.0 & f.0 == f.0
    }
    pub const fn with(self, f: Flags) -> Flags {
        Flags(self.0 | f.0)
    }
    /// Win32 attributes -> flags; both recall bits fold into CLOUD (spec 01 §3.3).
    pub fn from_win32(attrs: u32) -> Flags {
        const MAP: &[(u32, Flags)] = &[
            (0x0000_0002, Flags::HIDDEN),
            (0x0000_0004, Flags::SYSTEM),
            (0x0000_0010, Flags::DIRECTORY),
            (0x0000_0400, Flags::REPARSE),
            (0x0000_1000, Flags::OFFLINE),
            (0x0004_0000, Flags::CLOUD),
            (0x0040_0000, Flags::CLOUD),
        ];
        MAP.iter()
            .filter(|&&(bit, _)| attrs & bit != 0)
            .fold(Flags::NONE, |acc, &(_, f)| acc.with(f))
    }
}

/// UTC instant as .NET ticks. `None` = unknown (shares, failed reads); drawn as empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct UtcTicks(pub i64);

/// Display strings frozen when the entry is built (spec 03 §3). Built off the UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowTexts {
    pub size: Arc<str>,
    pub modified: Arc<str>,
    pub type_name: Arc<str>,
}

/// One listing row. Immutable and shared (`Arc<Entry>`): a same-folder reread keeps the old
/// `Arc` when content is equal, which is how "already asked for a thumbnail" survives.
/// Per-row mutable visuals live in `state::Visuals`, keyed by name, never in here.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: Name,
    pub size: i64,
    /// `None` sorts before every known time, as .NET's default `0001-01-01` did.
    pub modified: Option<UtcTicks>,
    pub flags: Flags,
    /// Lowercased, no dot; empty for directories and `.bashrc` (spec 01 §3.1). A `Name` so the
    /// type order compares its folded key without folding per compare. The type group label is
    /// `text::upper(ext.raw())`, not `folded()`: the two tables differ (`ſ`).
    pub ext: Name,
    pub texts: RowTexts,
}

impl Entry {
    /// The extension is always derived from the name, so a rename recomputes it.
    pub fn new(
        name: WStr,
        size: i64,
        modified: Option<UtcTicks>,
        flags: Flags,
        texts: RowTexts,
    ) -> Entry {
        let ext = Name::new(extension(name.units(), flags.contains(Flags::DIRECTORY)));
        Entry {
            name: Name::new(name),
            size,
            modified,
            flags,
            ext,
            texts,
        }
    }
    pub fn is_dir(&self) -> bool {
        self.flags.contains(Flags::DIRECTORY)
    }
    pub fn content_risky(&self) -> bool {
        self.flags.contains(Flags::OFFLINE) || self.flags.contains(Flags::CLOUD)
    }
    pub fn same_content(&self, _other: &Entry) -> bool {
        todo!("name raw, size, modified, flags")
    }
}

/// Index of the extension dot: the last `.`, unless it is the first unit. Directories have none.
fn extension_dot(name: &[u16], is_dir: bool) -> Option<usize> {
    if is_dir {
        return None;
    }
    name.iter()
        .rposition(|&u| u == u16::from(b'.'))
        .filter(|&dot| dot > 0)
}

/// Spec 01 §3.1 `Extension`: lowercased (.NET `ToLowerInvariant`), no dot.
fn extension(name: &[u16], is_dir: bool) -> WStr {
    extension_dot(name, is_dir)
        .map_or_else(WStr::default, |dot| WStr::from(lower(&name[dot + 1..])))
}

/// Spec 01 §3.1 `NameWithoutExtension`; the rename editor preselects this (spec 03 §12).
pub fn name_without_extension(name: &[u16], is_dir: bool) -> &[u16] {
    extension_dot(name, is_dir).map_or(name, |dot| &name[..dot])
}

/// Hidden and system share one toggle; list and tree both call this (spec 01 §4).
pub fn visible(flags: Flags, show_hidden: bool) -> bool {
    show_hidden || !(flags.contains(Flags::HIDDEN) || flags.contains(Flags::SYSTEM))
}

/// Raw watcher notification (spec 01 §11.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderChange {
    Added(WStr),
    Removed(WStr),
    Changed(WStr),
    Renamed { old: WStr, new: WStr },
    Overflow,
}

/// What to reread, drop and rename (spec 01 §11.2). Pure.
#[derive(Clone, Debug, Default)]
pub struct ChangeBatch {
    pub reread: Vec<WStr>,
    pub removals: Vec<WStr>,
    pub renames: Vec<(WStr, WStr)>,
    pub full_refresh: bool,
}
impl ChangeBatch {
    pub fn from(_changes: &[FolderChange]) -> ChangeBatch {
        todo!()
    }
}

/// Merge result: the new list plus the minimal edit script for the item-area model.
pub struct Reconciled {
    pub entries: Vec<Arc<Entry>>,
    pub selection: Vec<Name>,
    pub ops: Vec<ListOp>,
}

/// Edit script so the visible window updates without a reset (scroll anchor kept).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListOp {
    Remove(usize),
    Insert(usize),
    Move { from: usize, to: usize },
    Replace(usize),
}

/// renames -> removals -> rereads, then full sort (spec 01 §12). Runs on a worker
/// (`Job::Compute`) because sorting 100k names on the UI thread is a visible stall.
pub fn reconcile(
    _current: &[Arc<Entry>],
    _selection: &[Name],
    _reread: Vec<Arc<Entry>>,
    _removals: &[WStr],
    _renames: &[(WStr, WStr)],
    _order: &ItemOrder,
) -> Reconciled {
    todo!()
}

/// Edit script from old to new order (spec 03 §2.4 merge path). Pure and tested alone.
pub fn diff(_old: &[Arc<Entry>], _new: &[Arc<Entry>]) -> Vec<ListOp> {
    todo!()
}

/// Group header label (spec 01 §7.2). `now` and `tz` are arguments, never read here.
pub fn group_label(_e: &Entry, _key: SortKey, _now: UtcTicks, _tz: &dyn TimeZone) -> WStr {
    todo!()
}

/// Group key becomes the primary sort criterion (spec 01 §7.3).
pub fn with_group_key(_sort: &SortSpec, _group: Option<SortKey>) -> SortSpec {
    todo!()
}

/// Supplied by the platform (Windows time zone), fixed offsets in tests.
pub trait TimeZone {
    fn offset_minutes_at(&self, utc: UtcTicks) -> i32;
}

/// Culture data the .NET formatters used: separators and short date/time patterns.
/// Read once from the OS by the platform crate (open question: ICU vs NLS values).
/// Digit groups are always three wide; month and day names are not carried.
#[derive(Clone, Debug)]
pub struct Culture {
    pub group_separator: String,
    pub decimal_separator: String,
    /// What `/` in a date pattern stands for.
    pub date_separator: String,
    /// What `:` in a time pattern stands for.
    pub time_separator: String,
    pub short_date: String,
    pub short_time: String,
    pub am: String,
    pub pm: String,
}

const TICKS_PER_SECOND: i64 = 10_000_000;
const TICKS_PER_DAY: i64 = 86_400 * TICKS_PER_SECOND;
/// 0001-01-01 (tick 0) counted from 1970-01-01.
const DAYS_BEFORE_UNIX: i64 = 719_162;

/// UTC ticks moved into the zone's wall clock, as .NET `TimeZoneInfo.ConvertTime` does.
fn local_ticks(t: UtcTicks, tz: &dyn TimeZone) -> i64 {
    t.0 + i64::from(tz.offset_minutes_at(t)) * 60 * TICKS_PER_SECOND
}

/// Proleptic Gregorian date of a day number (day 0 = 0001-01-01).
fn civil(day: i64) -> (i64, u32, u32) {
    let z = day - DAYS_BEFORE_UNIX + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

pub mod format {
    use super::{civil, local_ticks, Culture, TimeZone, UtcTicks, TICKS_PER_DAY, TICKS_PER_SECOND};

    const KB: i64 = 1024;
    const MB: i64 = KB * 1024;
    const GB: i64 = MB * 1024;

    /// .NET `N0` with three-wide groups.
    fn grouped(n: u64, c: &Culture) -> String {
        let digits = n.to_string();
        let mut out = String::new();
        for (i, ch) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push_str(&c.group_separator);
            }
            out.push(ch);
        }
        out
    }

    /// 1024-based like Explorer. Below 1 MiB the KB count rounds up, so a 1-byte file is not
    /// `0 KB` like an empty one. MB/GB round to one decimal, half away from zero, in exact
    /// integers; the unit is picked before rounding, hence `1,024.0 MB`. Folders are blank.
    /// A negative size is a broken computation upstream and panics.
    pub fn size(bytes: i64, is_dir: bool, c: &Culture) -> String {
        if is_dir {
            return String::new();
        }
        assert!(bytes >= 0, "negative size {bytes}");
        if bytes < MB {
            return format!("{} KB", grouped(((bytes + KB - 1) / KB) as u64, c));
        }
        let (unit, suffix) = if bytes < GB { (MB, "MB") } else { (GB, "GB") };
        let unit = i128::from(unit);
        let tenths = (i128::from(bytes) * 20 + unit) / (2 * unit);
        format!(
            "{}{}{} {suffix}",
            grouped((tenths / 10) as u64, c),
            c.decimal_separator,
            tenths % 10
        )
    }

    /// Short date, one space, short time; never .NET's `g` (seconds and designators would
    /// not fit the column). Unknown is blank, not `0001-01-01`.
    pub fn modified(t: Option<UtcTicks>, tz: &dyn TimeZone, c: &Culture) -> String {
        let Some(t) = t else {
            return String::new();
        };
        let at = WallClock::new(local_ticks(t, tz));
        let mut out = String::new();
        render(&c.short_date, &at, c, &mut out);
        out.push(' ');
        render(&c.short_time, &at, c, &mut out);
        out
    }

    pub fn count(n: u64, c: &Culture) -> String {
        grouped(n, c)
    }

    /// The one status-line separator (U+00B7 with spaces, spec 01 §0.2).
    const DOT: &str = " \u{00B7} ";

    pub const EMPTY_FOLDER: &str = "빈 폴더";

    /// Zero is `항목 0개` too; choosing `EMPTY_FOLDER` is the caller's call.
    pub fn items(n: u64, c: &Culture) -> String {
        format!("항목 {}개", grouped(n, c))
    }

    /// Nothing selected reads as the item count. Sizes go through `size`, so the bar never
    /// mixes 1024-based and SI units.
    pub fn selection(total: u64, selected: u64, selected_bytes: i64, c: &Culture) -> String {
        if selected == 0 {
            return items(total, c);
        }
        format!(
            "{}개 중 {}개 선택{DOT}{}",
            grouped(total, c),
            grouped(selected, c),
            size(selected_bytes, false, c)
        )
    }

    /// Differs from `items` so a partial count does not read as final (U+2026).
    pub fn reading(so_far: u64, c: &Culture) -> String {
        format!("항목 {}개 읽는 중\u{2026}", grouped(so_far, c))
    }

    pub fn free_space(bytes: i64, c: &Culture) -> String {
        format!("여유 공간 {}", size(bytes, false, c))
    }

    struct WallClock {
        year: i64,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
        second: u32,
    }

    impl WallClock {
        fn new(ticks: i64) -> WallClock {
            let (year, month, day) = civil(ticks.div_euclid(TICKS_PER_DAY));
            let secs = ticks.rem_euclid(TICKS_PER_DAY) / TICKS_PER_SECOND;
            WallClock {
                year,
                month,
                day,
                hour: (secs / 3600) as u32,
                minute: (secs / 60 % 60) as u32,
                second: (secs % 60) as u32,
            }
        }
    }

    fn digits(out: &mut String, value: i64, width: usize) {
        out.push_str(&format!("{value:0width$}"));
    }

    /// The .NET custom date/time specifiers short patterns use. Name tokens (`MMM`, `ddd`),
    /// fractions, era and offset have no culture data here and are copied as written.
    fn render(pattern: &str, at: &WallClock, c: &Culture, out: &mut String) {
        let p: Vec<char> = pattern.chars().collect();
        let mut i = 0;
        while i < p.len() {
            let ch = p[i];
            let run = p[i..].iter().take_while(|&&x| x == ch).count();
            i += match ch {
                'd' | 'M' | 'y' | 'h' | 'H' | 'm' | 's' | 't' => {
                    field(ch, run, at, c, out);
                    run
                }
                '/' => {
                    out.push_str(&c.date_separator);
                    1
                }
                ':' => {
                    out.push_str(&c.time_separator);
                    1
                }
                '\'' | '"' => quoted(&p[i + 1..], ch, out) + 1,
                '%' => match p.get(i + 1) {
                    Some(&next) => {
                        render(&next.to_string(), at, c, out);
                        2
                    }
                    None => 1,
                },
                '\\' => {
                    if let Some(&next) = p.get(i + 1) {
                        out.push(next);
                    }
                    2
                }
                _ => {
                    out.push(ch);
                    1
                }
            };
        }
    }

    /// Copies up to the closing quote (a backslash escapes); returns the units consumed.
    fn quoted(rest: &[char], quote: char, out: &mut String) -> usize {
        let mut i = 0;
        while i < rest.len() && rest[i] != quote {
            if rest[i] == '\\' && i + 1 < rest.len() {
                i += 1;
            }
            out.push(rest[i]);
            i += 1;
        }
        (i + 1).min(rest.len())
    }

    fn field(ch: char, run: usize, at: &WallClock, c: &Culture, out: &mut String) {
        let two = run.min(2);
        match ch {
            'd' | 'M' if run > 2 => out.extend(std::iter::repeat_n(ch, run)),
            'd' => digits(out, at.day.into(), two),
            'M' => digits(out, at.month.into(), two),
            'y' if run <= 2 => digits(out, at.year.rem_euclid(100), run),
            'y' => digits(out, at.year, run),
            'h' => digits(out, ((at.hour + 11) % 12 + 1).into(), two),
            'H' => digits(out, at.hour.into(), two),
            'm' => digits(out, at.minute.into(), two),
            's' => digits(out, at.second.into(), two),
            _ => {
                let designator = if at.hour < 12 { &c.am } else { &c.pm };
                if run == 1 {
                    out.extend(designator.chars().next());
                } else {
                    out.push_str(designator);
                }
            }
        }
    }
}

/// Parent of an entry's location, for activation and shell calls.
pub fn entry_location(folder: &Location, e: &Entry) -> Option<Location> {
    folder.child_of_listing(&e.name)
}
