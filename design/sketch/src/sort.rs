//! Natural string order and item order. Spec 01 §5-§6.
use std::cmp::Ordering;
use std::sync::Arc;

use crate::item::Entry;
use crate::text::Name;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortKey {
    Name,
    Size,
    Type,
    Modified,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Criterion {
    pub key: SortKey,
    pub descending: bool,
}

/// Never empty: the constructor rejects `[]` (spec 01 §13.1), so no comparer can be built
/// from an empty list and the error stays next to its cause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortSpec(Vec<Criterion>);

impl SortSpec {
    pub fn new(criteria: Vec<Criterion>) -> Option<SortSpec> {
        if criteria.is_empty() {
            None
        } else {
            Some(SortSpec(criteria))
        }
    }
    pub fn name_ascending() -> SortSpec {
        SortSpec(vec![Criterion { key: SortKey::Name, descending: false }])
    }
    pub fn primary(&self) -> Criterion {
        self.0[0]
    }
    pub fn criteria(&self) -> &[Criterion] {
        &self.0
    }
}

/// Runs over ASCII digits compared by value without parsing; first leading-zero difference
/// kept as last-resort tiebreak; final tiebreak ordinal on UTF-16 units (spec 01 §5).
/// Compares `Name::folded()` for letter runs, so no per-compare allocation.
pub fn natural_cmp(a: &Name, b: &Name) -> Ordering {
    todo!()
}

/// Folders first (direction-independent), criteria in order, then name ascending.
#[derive(Clone, Debug)]
pub struct ItemOrder {
    pub sort: SortSpec,
    pub folders_first: bool,
}

impl ItemOrder {
    pub fn cmp(&self, a: &Entry, b: &Entry) -> Ordering {
        todo!()
    }
    pub fn sort(&self, entries: &mut [Arc<Entry>]) {
        entries.sort_by(|a, b| self.cmp(a, b))
    }
}
