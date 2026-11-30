//! Location identifier. Spec 01 §1-§2, 03 §2.7, 06 §4.
//!
//! `Kind` is private: a new location kind (archive view, shell namespace) is added here and
//! in the executor's router only. Callers ask capabilities, never match on the kind.
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};

use crate::text::{cmp_ignore_case, hash_ignore_case, Name, WStr};

#[derive(Clone, Debug)]
pub struct Location {
    kind: Kind,
    /// Internal form: `\\?\C:\a` or `\\?\UNC\server\share\a`. Case kept as typed.
    value: WStr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Local,
    Unc,
    // Archive { container_end: u32 },   // example of a future kind (open question in design.md)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    Empty,
    RelativePath,
    AlternateDataStream,
    InvalidCharacter,
    NetworkPathIncomplete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChildNameError {
    Empty,
    Separator,
    RelativeElement,
    InvalidCharacter,
}

/// What may be done at a location. Commands' enablement reads this, not the kind.
#[derive(Clone, Copy, Debug)]
pub struct Caps {
    pub can_write: bool,
    pub can_watch: bool,
    pub can_run_tools: bool, // false for `\\server` (spec 01 §15.3)
    pub shell_menu: bool,
}

/// One breadcrumb cell (spec 01 §2).
#[derive(Clone, Debug)]
pub struct Segment {
    pub label: WStr,
    pub path: WStr,
    pub is_first: bool,
}

const fn ascii<const N: usize>(s: &[u8; N]) -> [u16; N] {
    let mut out = [0u16; N];
    let mut i = 0;
    while i < N {
        out[i] = s[i] as u16;
        i += 1;
    }
    out
}

const BACKSLASH: u16 = b'\\' as u16;
const SLASH: u16 = b'/' as u16;
const EXTENDED: [u16; 4] = ascii(br"\\?\");
const UNC_PREFIX: [u16; 8] = ascii(br"\\?\UNC\");
const DOT: [u16; 1] = ascii(b".");
const DOT_DOT: [u16; 2] = ascii(b"..");

fn is_separator(u: u16) -> bool {
    u == BACKSLASH || u == SLASH
}

/// .NET `char.IsWhiteSpace`.
fn is_white_space(u: u16) -> bool {
    char::from_u32(u32::from(u)).is_some_and(char::is_whitespace)
}

fn trim(s: &[u16]) -> &[u16] {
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

/// First problem character decides (spec 01 §1.4).
fn classify(text: &[u16]) -> Result<(), ParseError> {
    for &u in text {
        if u == u16::from(b':') {
            return Err(ParseError::AlternateDataStream);
        }
        if u < 0x20 || b"<>\"|?*".iter().any(|&c| u == u16::from(c)) {
            return Err(ParseError::InvalidCharacter);
        }
    }
    Ok(())
}

fn is_unc_element(s: &[u16]) -> bool {
    let unc = ascii(b"UNC");
    cmp_ignore_case(s, &unc) == Ordering::Equal
        || (s.len() > 3 && cmp_ignore_case(&s[..3], &unc) == Ordering::Equal && is_separator(s[3]))
}

/// Drops empty and `.` components; `..` removes the previous one unless only `keep` remain.
fn resolve(body: &[u16], keep: usize) -> Vec<&[u16]> {
    let mut parts: Vec<&[u16]> = Vec::new();
    for part in body.split(|&u| u == BACKSLASH) {
        if part.is_empty() || part == DOT {
            continue;
        }
        if part == DOT_DOT {
            if parts.len() > keep {
                parts.pop();
            }
            continue;
        }
        parts.push(part);
    }
    parts
}

fn joined(prefix: &[u16], parts: &[&[u16]]) -> Vec<u16> {
    let mut v = prefix.to_vec();
    for (i, part) in parts.iter().enumerate() {
        if i > 0 {
            v.push(BACKSLASH);
        }
        v.extend_from_slice(part);
    }
    v
}

impl Location {
    /// Order matters: UNC detection before separator normalization; local checks characters
    /// before `..` resolution, UNC after (spec 01 §1.3, 1.4).
    pub fn parse(input: &[u16]) -> Result<Location, ParseError> {
        let raw = trim(input);
        if raw.is_empty() {
            return Err(ParseError::Empty);
        }
        let (unc, body) = if raw.len() >= 4
            && is_separator(raw[0])
            && is_separator(raw[1])
            && raw[2] == u16::from(b'?')
            && is_separator(raw[3])
        {
            let stripped = &raw[4..];
            if is_unc_element(stripped) {
                (true, stripped.get(4..).unwrap_or(&[]))
            } else {
                (false, stripped)
            }
        } else if raw.len() >= 2 && is_separator(raw[0]) && is_separator(raw[1]) {
            (true, &raw[2..])
        } else {
            (false, raw)
        };
        let body: Vec<u16> = body
            .iter()
            .map(|&u| if u == SLASH { BACKSLASH } else { u })
            .collect();
        if unc {
            Self::parse_unc(&body)
        } else {
            Self::parse_local(&body)
        }
    }

    fn parse_local(body: &[u16]) -> Result<Location, ParseError> {
        let drive_root = body.len() >= 3
            && u8::try_from(body[0]).is_ok_and(|b| b.is_ascii_alphabetic())
            && body[1] == u16::from(b':')
            && body[2] == BACKSLASH;
        if !drive_root {
            return Err(ParseError::RelativePath);
        }
        classify(&body[2..])?;
        let mut prefix = EXTENDED.to_vec();
        prefix.extend_from_slice(&body[..3]);
        let value = joined(&prefix, &resolve(&body[3..], 0));
        Ok(Location {
            kind: Kind::Local,
            value: WStr::from(value),
        })
    }

    fn parse_unc(body: &[u16]) -> Result<Location, ParseError> {
        let parts = resolve(body, 1);
        if parts.is_empty() {
            return Err(ParseError::NetworkPathIncomplete);
        }
        classify(&joined(&[], &parts))?;
        Ok(Location {
            kind: Kind::Unc,
            value: WStr::from(joined(&UNC_PREFIX, &parts)),
        })
    }

    /// `server\share\…` after `\\?\UNC\`. Only meaningful for `Kind::Unc`.
    fn unc_rest(&self) -> &[u16] {
        &self.value.units()[UNC_PREFIX.len()..]
    }

    fn with_value(&self, value: Vec<u16>) -> Location {
        Location {
            kind: self.kind,
            value: WStr::from(value),
        }
    }

    /// The form the address bar shows and accepts back: `C:\a`, `\\server\share`.
    pub fn display(&self) -> WStr {
        match self.kind {
            Kind::Unc => {
                let mut v = vec![BACKSLASH, BACKSLASH];
                v.extend_from_slice(self.unc_rest());
                WStr::from(v)
            }
            Kind::Local => WStr::from_units(&self.value.units()[EXTENDED.len()..]),
        }
    }

    /// Last component; a drive root (`C:\`) and a bare server (`\\server`) name themselves.
    pub fn name(&self) -> WStr {
        let shown = self.display();
        let units = shown.units();
        if units.last() == Some(&BACKSLASH) || self.is_server() {
            return shown;
        }
        let start = units
            .iter()
            .rposition(|&u| u == BACKSLASH)
            .map_or(0, |i| i + 1);
        WStr::from_units(&units[start..])
    }

    /// `None` at a drive root and at a bare server: "Network" above it is not a location.
    pub fn parent(&self) -> Option<Location> {
        match self.kind {
            Kind::Unc => {
                let rest = self.unc_rest();
                let cut = rest.iter().rposition(|&u| u == BACKSLASH)?;
                Some(self.with_value([&UNC_PREFIX[..], &rest[..cut]].concat()))
            }
            Kind::Local => {
                let shown = &self.value.units()[EXTENDED.len()..];
                if shown.last() == Some(&BACKSLASH) {
                    return None;
                }
                let cut = shown.iter().rposition(|&u| u == BACKSLASH)?;
                let end = if cut == 2 { 3 } else { cut };
                Some(self.with_value([&EXTENDED[..], &shown[..end]].concat()))
            }
        }
    }

    /// The `\\server` a network path lives on; `None` for local paths.
    pub fn server(&self) -> Option<Location> {
        if self.kind != Kind::Unc {
            return None;
        }
        let rest = self.unc_rest();
        let end = rest
            .iter()
            .position(|&u| u == BACKSLASH)
            .unwrap_or(rest.len());
        Some(self.with_value([&UNC_PREFIX[..], &rest[..end]].concat()))
    }

    pub fn is_network(&self) -> bool {
        self.kind == Kind::Unc
    }

    /// `\\server` itself: what lives here are shares, not folders.
    pub fn is_server(&self) -> bool {
        self.kind == Kind::Unc && !self.unc_rest().contains(&BACKSLASH)
    }

    /// For names the user typed (rename, new folder): reasons come back as values.
    pub fn child(&self, name: &[u16]) -> Result<Location, ChildNameError> {
        if name.iter().all(|&u| is_white_space(u)) {
            return Err(ChildNameError::Empty);
        }
        if name.iter().any(|&u| is_separator(u)) {
            return Err(ChildNameError::Separator);
        }
        if name == DOT || name == DOT_DOT {
            return Err(ChildNameError::RelativeElement);
        }
        if classify(name).is_err() {
            return Err(ChildNameError::InvalidCharacter);
        }
        let mut value = self.value.units().to_vec();
        if value.last() != Some(&BACKSLASH) {
            value.push(BACKSLASH);
        }
        value.extend_from_slice(name);
        Ok(self.with_value(value))
    }

    /// For names the file system produced. Rejection here means a broken invariant upstream.
    pub fn child_of_listing(&self, name: &Name) -> Option<Location> {
        self.child(name.raw().units()).ok()
    }

    /// `path` below this folder, one backslash-separated name at a time (search results,
    /// spec 07 §5.1). Each name passes `child`'s checks.
    pub fn descendant(&self, path: &[u16]) -> Option<Location> {
        path.split(|&u| u == BACKSLASH)
            .try_fold(self.clone(), |at, name| at.child(name).ok())
    }

    /// `view-state.json` key: the internal value through .NET `ToUpperInvariant`.
    pub fn folder_key(&self) -> WStr {
        WStr::from(crate::text::upper(self.value.units()))
    }

    /// Root first. Built by walking parents, so every `path` parses back to a location.
    pub fn segments(&self) -> Vec<Segment> {
        let mut cells = Vec::new();
        let mut at = Some(self.clone());
        while let Some(l) = at {
            let name = l.name();
            let label = name.units();
            let end = label
                .iter()
                .rposition(|&u| u != BACKSLASH)
                .map_or(0, |i| i + 1);
            cells.push(Segment {
                label: WStr::from_units(&label[..end]),
                path: l.display(),
                is_first: false,
            });
            at = l.parent();
        }
        cells.reverse();
        if let Some(first) = cells.first_mut() {
            first.is_first = true;
        }
        cells
    }

    /// At `\\server` the entries are shares: no working directory for tools, nothing to watch.
    pub fn caps(&self) -> Caps {
        let folder = !self.is_server();
        Caps {
            can_write: true,
            can_watch: folder,
            can_run_tools: folder,
            shell_menu: true,
        }
    }
}

impl PartialEq for Location {
    /// Same kind and case-insensitive equal value (spec 01 §1.10).
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && cmp_ignore_case(self.value.units(), other.value.units()) == Ordering::Equal
    }
}
impl Eq for Location {}
impl Hash for Location {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.kind.hash(state);
        hash_ignore_case(self.value.units(), state);
    }
}
