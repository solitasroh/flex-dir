//! What a folder's git repository says, and the status bar's chip made from it (spec 08).
use std::collections::HashMap;

use crate::item::{format, Culture};
use crate::location::Location;
use crate::text::{Name, WStr};

/// The repository's head, read first (spec 08 §6.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitHead {
    /// The work tree's root.
    pub root: Location,
    /// The repository's shared git folder (`.git`), watched for a changed head, index or refs
    /// (§6.1); a linked work tree's own head and index lie in it too.
    pub git_dir: Location,
    /// The branch's short name, or the first 7 hex digits of the commit when detached.
    pub branch: String,
    pub detached: bool,
    pub upstream: Option<Upstream>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upstream {
    /// Short name, `origin/main`.
    pub name: String,
    pub ahead: u32,
    pub behind: u32,
}

/// Changed files across the whole repository, ignored ones left out (spec 08 §3.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GitChanges {
    /// The index differs from HEAD.
    pub staged: u32,
    /// The work tree differs from the index: modified, deleted, type changed.
    pub changed: u32,
    pub untracked: u32,
    pub conflicted: u32,
    /// Files with any of the above, each once.
    pub total: u32,
}

/// How one row stands in its repository (spec 08 §5.1). Where a row has two, the later
/// variant wins: the work tree's side over the index's, a conflict over everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RowMark {
    Ignored,
    /// A folder with a change somewhere below it, or a submodule with changes of its own.
    Inside,
    Untracked,
    /// The index differs from HEAD and the work tree does not differ from the index.
    Staged,
    /// A new file in the index.
    Added,
    Renamed,
    /// The work tree differs from the index.
    Modified,
    Conflicted,
}

impl RowMark {
    /// What stands right of the name; nothing for an ignored row, which is only dimmed.
    pub fn letter(self) -> &'static str {
        match self {
            RowMark::Ignored => "",
            RowMark::Inside => "\u{25CF}",
            RowMark::Untracked => "U",
            RowMark::Staged | RowMark::Modified => "M",
            RowMark::Added => "A",
            RowMark::Renamed => "R",
            RowMark::Conflicted => "!",
        }
    }
}

/// What the file status read found: the counts across the repository, and the marks of the
/// rows of the folder it was asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitStatus {
    pub changes: GitChanges,
    /// Every row's mark: the folder itself lies in an untracked or ignored folder.
    pub all: Option<RowMark>,
    /// The folder's rows that have a mark of their own, by file name.
    pub rows: Vec<(WStr, RowMark)>,
}

/// One folder's row marks, looked up by row name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitMarks {
    /// The folder the marks were read for; rows of any other listing get none.
    pub folder: Location,
    all: Option<RowMark>,
    rows: HashMap<WStr, RowMark>,
}

impl GitMarks {
    pub fn new(folder: Location, status: &GitStatus) -> GitMarks {
        let mut rows: HashMap<WStr, RowMark> = HashMap::new();
        for (name, mark) in &status.rows {
            let key = Name::new(name.clone()).folded().clone();
            let slot = rows.entry(key).or_insert(*mark);
            *slot = (*slot).max(*mark);
        }
        GitMarks {
            folder,
            all: status.all,
            rows,
        }
    }

    /// The mark of the row called `name`; names compare without case, as the file system does.
    pub fn of(&self, name: &Name) -> Option<RowMark> {
        self.rows.get(name.folded()).copied().max(self.all)
    }
}

/// Where the file status read stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitCount {
    Reading,
    Known(GitChanges),
    /// Not done within the time limit (spec 08 §6.3).
    GaveUp,
}

/// What a tab knows of its folder's repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitShown {
    pub head: GitHead,
    pub count: GitCount,
}

/// The chip's parts; the screen joins them, dropping parts as room runs out (spec 08 §4).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitChipView {
    pub branch: String,
    /// ` ↑2 ↓1`, a zero side left out; empty without an upstream or with both zero.
    pub arrows: String,
    /// `· 변경 3`, `· 변경 …` while reading, `· 변경 ?` after giving up, empty with nothing changed.
    pub changes: String,
    pub tooltip: String,
}

const DOT: &str = "\u{00B7}";

pub fn chip(shown: &GitShown, c: &Culture) -> GitChipView {
    let head = &shown.head;
    let n = |v: u32| format::count(u64::from(v), c);
    let arrows = head.upstream.as_ref().map_or_else(String::new, |u| {
        let mut s = String::new();
        if u.ahead > 0 {
            s.push_str(&format!(" \u{2191}{}", n(u.ahead)));
        }
        if u.behind > 0 {
            s.push_str(&format!(" \u{2193}{}", n(u.behind)));
        }
        s
    });
    let changes = match shown.count {
        GitCount::Reading => format!("{DOT} 변경 \u{2026}"),
        GitCount::GaveUp => format!("{DOT} 변경 ?"),
        GitCount::Known(k) if k.total == 0 => String::new(),
        GitCount::Known(k) => format!("{DOT} 변경 {}", n(k.total)),
    };
    let mut lines = vec![if head.detached {
        format!("커밋 {}", head.branch)
    } else {
        format!("브랜치 {}", head.branch)
    }];
    if let Some(u) = &head.upstream {
        lines.push(format!(
            "upstream {} {DOT} \u{2191}{} \u{2193}{}",
            u.name,
            n(u.ahead),
            n(u.behind)
        ));
    }
    lines.push(match shown.count {
        GitCount::Reading => "변경 읽는 중\u{2026}".to_string(),
        GitCount::GaveUp => "변경을 3초 안에 다 읽지 못했습니다 \u{2014} 새로 고침(F5)".to_string(),
        GitCount::Known(k) => format!(
            "stage 됨 {} {DOT} 수정됨 {} {DOT} 새 파일 {} {DOT} 충돌 {}",
            n(k.staged),
            n(k.changed),
            n(k.untracked),
            n(k.conflicted)
        ),
    });
    lines.push(format!("저장소 {}", head.root.display().to_display()));
    GitChipView {
        branch: head.branch.clone(),
        arrows,
        changes,
        tooltip: lines.join("\n"),
    }
}
