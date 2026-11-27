//! UTF-16 text with .NET-identical casing. Spec 01 §0.1, 02 §19.5 (folder keys).
//!
//! Invariant: names and paths are kept as UTF-16 code units end to end. NTFS/SMB can hand
//! us unpaired surrogates; a `String` round trip would silently rename such files.
use std::cmp::Ordering;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

/// UTF-16 code units exactly as Windows reports them. Cheap to clone (shared).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct WStr(Arc<[u16]>);

impl WStr {
    pub fn from_units(units: &[u16]) -> Self {
        WStr(Arc::from(units))
    }
    pub fn from_str(s: &str) -> Self {
        let v: Vec<u16> = s.encode_utf16().collect();
        WStr(Arc::from(v))
    }
    pub fn units(&self) -> &[u16] {
        &self.0
    }
    /// Lossy, for drawing only. Never parse or persist this.
    pub fn to_display(&self) -> String {
        String::from_utf16_lossy(&self.0)
    }
}

/// .NET `ToUpperInvariant` / `OrdinalIgnoreCase` simple 1:1 mapping.
/// Backed by `casemap_table.rs`, generated once by `tools/dump-casemap` running on .NET 9
/// (all 65,536 BMP units plus surrogate pairs), so folder keys in view-state.json match.
pub fn upper(units: &[u16]) -> Vec<u16> {
    todo!("table lookup per code unit; surrogate pairs via the supplementary table")
}

/// .NET `ToLowerInvariant` (extensions). Same generated table, other direction.
pub fn lower(units: &[u16]) -> Vec<u16> {
    todo!()
}

pub fn cmp_ordinal(a: &[u16], b: &[u16]) -> Ordering {
    a.cmp(b)
}

/// Upper-fold both sides, then compare code units; shorter prefix first. Never locale-aware.
pub fn cmp_ignore_case(a: &[u16], b: &[u16]) -> Ordering {
    todo!()
}

/// A file name plus its upper-folded key, computed once when the entry is built.
/// Equality and hashing are case-insensitive (selection, merge, history all need that).
#[derive(Clone, Debug)]
pub struct Name {
    raw: WStr,
    folded: WStr,
}

impl Name {
    pub fn new(raw: WStr) -> Self {
        let folded = WStr::from_units(&upper(raw.units()));
        Name { raw, folded }
    }
    pub fn raw(&self) -> &WStr {
        &self.raw
    }
    pub fn folded(&self) -> &WStr {
        &self.folded
    }
}

impl PartialEq for Name {
    fn eq(&self, other: &Self) -> bool {
        self.folded == other.folded
    }
}
impl Eq for Name {}
impl Hash for Name {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.folded.hash(state)
    }
}
