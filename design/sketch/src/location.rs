//! Location identifier. Spec 01 §1-§2, 03 §2.7, 06 §4.
//!
//! `Kind` is private: a new location kind (archive view, shell namespace) is added here and
//! in the executor's router only. Callers ask capabilities, never match on the kind.
use crate::text::{Name, WStr};

#[derive(Clone, Debug)]
pub struct Location {
    kind: Kind,
    /// Internal form: `\\?\C:\a` or `\\?\UNC\server\share\a`. Case kept as typed.
    value: WStr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

impl Location {
    /// Order matters: UNC detection before separator normalization; local checks characters
    /// before `..` resolution, UNC after (spec 01 §1.3, 1.4).
    pub fn parse(input: &[u16]) -> Result<Location, ParseError> {
        todo!()
    }
    pub fn display(&self) -> WStr {
        todo!("strip \\\\?\\ (local) or turn \\\\?\\UNC\\ into \\\\")
    }
    pub fn name(&self) -> WStr {
        todo!()
    }
    pub fn parent(&self) -> Option<Location> {
        todo!()
    }
    pub fn server(&self) -> Option<Location> {
        todo!()
    }
    pub fn is_network(&self) -> bool {
        self.kind == Kind::Unc
    }
    pub fn is_server(&self) -> bool {
        todo!()
    }
    /// For names the user typed (rename, new folder): reasons come back as values.
    pub fn child(&self, name: &[u16]) -> Result<Location, ChildNameError> {
        todo!()
    }
    /// For names the file system produced. Rejection here means a broken invariant upstream.
    pub fn child_of_listing(&self, name: &Name) -> Option<Location> {
        self.child(name.raw().units()).ok()
    }
    /// `view-state.json` key: the internal value through .NET `ToUpperInvariant`.
    pub fn folder_key(&self) -> WStr {
        WStr::from_units(&crate::text::upper(self.value.units()))
    }
    pub fn segments(&self) -> Vec<Segment> {
        todo!("walk parents, not string splitting")
    }
    pub fn caps(&self) -> Caps {
        todo!()
    }
}

impl PartialEq for Location {
    /// Same kind and case-insensitive equal value (spec 01 §1.10).
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
            && crate::text::cmp_ignore_case(self.value.units(), other.value.units())
                == std::cmp::Ordering::Equal
    }
}
impl Eq for Location {}
