//! Natural string order and item order. Spec 01 §5-§6.
use std::cmp::Ordering;
use std::sync::Arc;

use crate::item::Entry;
use crate::text::{cmp_code_points, cmp_ordinal, Name};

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
        SortSpec(vec![Criterion {
            key: SortKey::Name,
            descending: false,
        }])
    }
    pub fn primary(&self) -> Criterion {
        self.0[0]
    }
    pub fn criteria(&self) -> &[Criterion] {
        &self.0
    }
}

fn is_digit(u: u16) -> bool {
    (u16::from(b'0')..=u16::from(b'9')).contains(&u)
}

fn run_len(s: &[u16], digits: bool) -> usize {
    s.iter()
        .position(|&u| is_digit(u) != digits)
        .unwrap_or(s.len())
}

fn without_leading_zeros(digits: &[u16]) -> &[u16] {
    let zeros = digits.iter().take_while(|&&u| u == u16::from(b'0')).count();
    &digits[zeros..]
}

/// Runs over ASCII digits compared by value without parsing; first leading-zero difference
/// kept as last-resort tiebreak; final tiebreak ordinal on UTF-16 units (spec 01 §5).
/// Compares `Name::folded()` for letter runs, so no per-compare allocation.
pub fn natural_cmp(a: &Name, b: &Name) -> Ordering {
    let (ar, af) = (a.raw().units(), a.folded().units());
    let (br, bf) = (b.raw().units(), b.folded().units());
    let (mut i, mut j) = (0, 0);
    let mut zero_padding = Ordering::Equal;
    while i < ar.len() && j < br.len() {
        let digits = is_digit(ar[i]) && is_digit(br[j]);
        let (x, y) = (run_len(&ar[i..], digits), run_len(&br[j..], digits));
        let ord = if digits {
            let (xv, yv) = (
                without_leading_zeros(&ar[i..i + x]),
                without_leading_zeros(&br[j..j + y]),
            );
            let ord = xv.len().cmp(&yv.len()).then_with(|| xv.cmp(yv));
            if ord == Ordering::Equal && zero_padding == Ordering::Equal {
                zero_padding = x.cmp(&y);
            }
            ord
        } else {
            cmp_code_points(&af[i..i + x], &bf[j..j + y])
        };
        i += x;
        j += y;
        if ord != Ordering::Equal {
            return ord;
        }
    }
    (i < ar.len())
        .cmp(&(j < br.len()))
        .then(zero_padding)
        .then_with(|| cmp_ordinal(ar, br))
}

/// Folders first (direction-independent), criteria in order, then name ascending.
#[derive(Clone, Debug)]
pub struct ItemOrder {
    pub sort: SortSpec,
    pub folders_first: bool,
    /// Search results by location first, descending when true (spec 07 §5.3); then `sort`
    /// within a location. Never part of a saved view.
    pub by_location: Option<bool>,
}

impl ItemOrder {
    pub fn cmp(&self, a: &Entry, b: &Entry) -> Ordering {
        if self.folders_first && a.is_dir() != b.is_dir() {
            return if a.is_dir() {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        if let Some(descending) = self.by_location {
            let ord = crate::text::cmp_ignore_case(a.folder_part(), b.folder_part());
            let ord = if descending { ord.reverse() } else { ord };
            if ord != Ordering::Equal {
                return ord;
            }
        }
        let size = |e: &Entry| if e.is_dir() { 0 } else { e.size };
        for c in self.sort.criteria() {
            let ord = match c.key {
                SortKey::Name => natural_cmp(&a.leaf, &b.leaf),
                SortKey::Size => size(a).cmp(&size(b)),
                SortKey::Type => natural_cmp(&a.ext, &b.ext),
                SortKey::Modified => a.modified.cmp(&b.modified),
            };
            let ord = if c.descending { ord.reverse() } else { ord };
            if ord != Ordering::Equal {
                return ord;
            }
        }
        natural_cmp(&a.leaf, &b.leaf).then_with(|| natural_cmp(&a.name, &b.name))
    }
    pub fn sort(&self, entries: &mut [Arc<Entry>]) {
        entries.sort_by(|a, b| self.cmp(a, b))
    }
}
