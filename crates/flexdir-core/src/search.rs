//! The typed search text as a test on one entry name. Spec 07 §3.
//!
//! Plain mode folds the name with the `OrdinalIgnoreCase` table, as every other name
//! comparison does; regex mode hands a lossy `String` to the `regex` crate, whose matching is
//! linear in the name whatever the pattern.
use crate::text::{code_points, fold};

const STAR: u32 = '*' as u32;
const QUESTION: u32 = '?' as u32;

/// How far a search got: hits handed over, folders read to the end (the start folder
/// included), folders that could not be opened or read (spec 07 §5.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub found: u64,
    pub folders: u64,
    pub skipped: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryError {
    /// Nothing but blanks: Enter does nothing.
    Empty,
    /// The cause line of the crate's message, for the box's tooltip.
    Regex(String),
}

#[derive(Debug)]
pub struct Query(Test);

#[derive(Debug)]
enum Test {
    /// Every word must match.
    Words(Vec<Word>),
    Regex(regex::Regex),
}

#[derive(Debug)]
enum Word {
    /// Folded units found anywhere in the folded name.
    Contains(Vec<u16>),
    /// Folded code points matched against the whole folded name.
    Glob(Vec<u32>),
}

fn blank(c: char) -> bool {
    c == ' ' || c == '\t'
}

impl Query {
    pub fn parse(text: &str, regex: bool) -> Result<Self, QueryError> {
        if text.chars().all(blank) {
            return Err(QueryError::Empty);
        }
        if regex {
            return regex::RegexBuilder::new(text)
                .case_insensitive(true)
                .build()
                .map(|r| Query(Test::Regex(r)))
                .map_err(|e| QueryError::Regex(cause(&e.to_string())));
        }
        let words = text.split(blank).filter(|w| !w.is_empty()).map(word);
        Ok(Query(Test::Words(words.collect())))
    }

    /// Whether every name this query matches is also matched by `wider` (spec 07 §5.5): each
    /// of its words has one here that contains it. Regex is never compared.
    pub fn narrows(&self, wider: &Query) -> bool {
        match (&self.0, &wider.0) {
            (Test::Words(now), Test::Words(was)) => {
                was.iter().all(|w| now.iter().any(|n| n.contains(w)))
            }
            _ => false,
        }
    }

    pub fn matches(&self, name: &[u16]) -> bool {
        match &self.0 {
            Test::Regex(r) => r.is_match(&String::from_utf16_lossy(name)),
            Test::Words(words) => {
                let folded = fold(name);
                words.iter().all(|w| w.matches(&folded))
            }
        }
    }
}

fn word(text: &str) -> Word {
    let units = fold(&text.encode_utf16().collect::<Vec<u16>>());
    if text.contains(['*', '?']) {
        Word::Glob(code_points(units.into_iter()).collect())
    } else {
        Word::Contains(units)
    }
}

impl Word {
    /// A name holding `self` holds `other` too. A glob holds only itself.
    fn contains(&self, other: &Word) -> bool {
        match (self, other) {
            (Word::Contains(a), Word::Contains(b)) => a.windows(b.len()).any(|w| w == b),
            (Word::Glob(a), Word::Glob(b)) => a == b,
            _ => false,
        }
    }

    fn matches(&self, folded: &[u16]) -> bool {
        match self {
            Word::Contains(needle) => folded.windows(needle.len()).any(|w| w == needle),
            Word::Glob(pattern) => {
                let name: Vec<u32> = code_points(folded.iter().copied()).collect();
                glob(pattern, &name)
            }
        }
    }
}

/// `*` any run, `?` one code point, the rest literal; anchored at both ends. Backtracks only
/// to the last `*`, so the cost stays linear in practice.
fn glob(pattern: &[u32], name: &[u32]) -> bool {
    let (mut p, mut n) = (0, 0);
    let mut resume: Option<(usize, usize)> = None;
    while n < name.len() {
        if pattern.get(p) == Some(&STAR) {
            resume = Some((p, n));
            p += 1;
        } else if pattern
            .get(p)
            .is_some_and(|&c| c == QUESTION || c == name[n])
        {
            p += 1;
            n += 1;
        } else if let Some((star, from)) = resume {
            p = star + 1;
            n = from + 1;
            resume = Some((star, from + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == STAR)
}

/// `regex` reports a header, the pattern, a caret, then `error: <cause>`.
fn cause(message: &str) -> String {
    let lines = || message.lines().map(str::trim);
    lines()
        .find_map(|l| l.strip_prefix("error: "))
        .or_else(|| lines().rfind(|l| !l.is_empty()))
        .unwrap_or_default()
        .to_string()
}
