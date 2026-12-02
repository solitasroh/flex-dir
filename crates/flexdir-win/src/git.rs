//! A folder's git repository, read in-process with gix: no git program runs (spec 08).
use std::collections::{HashMap, HashSet};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flexdir_core::git::{GitChanges, GitHead, GitStatus, RowMark, Upstream};
use flexdir_core::item::FolderChange;
use flexdir_core::location::Location;
use flexdir_core::text::WStr;
use gix::bstr::{BStr, BString, ByteSlice};
use gix::dir::entry::{Kind, Status};
use gix::dir::walk::{CollapsedEntriesEmissionMode, EmissionMode};
use gix::status::index_worktree::iter::Summary;
use gix::status::index_worktree::Item as Worktree;
use gix::status::plumbing::index_as_worktree::{Change, EntryStatus};

use crate::{Cancel, Failure, Halt};

/// How often the time limit and the cancel flag are looked at while the status runs.
const TICK: Duration = Duration::from_millis(20);

/// What reading a folder's repository came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not inside a work tree: no repository, a bare one, or the folder is in `.git`.
    NoRepository,
    /// The head went out first; the changed files and the folder's row marks, `None` when
    /// they took more than the limit.
    Changes(Option<GitStatus>),
}

fn failed(e: impl std::fmt::Display) -> Halt {
    Halt::Failed(Failure::Other(e.to_string()))
}

fn path_of(at: &Location) -> PathBuf {
    PathBuf::from(std::ffi::OsString::from_wide(at.display().units()))
}

fn location_of(p: &Path) -> Result<Location, Halt> {
    let units: Vec<u16> = p.as_os_str().encode_wide().collect();
    Location::parse(&units).map_err(|_| failed(format!("not a location: {}", p.display())))
}

fn inside_git_dir(p: &Path) -> bool {
    p.components()
        .any(|c| matches!(c, Component::Normal(n) if n.eq_ignore_ascii_case(".git")))
}

/// Whether a group of changes in a `.git` folder touches what the status shows: the head,
/// the index or a ref (spec 08 §6.1). Objects, logs and lock files alone do not; a lock
/// renamed into place does. A lost group might have, so it counts. A linked work tree's head
/// and index are under `worktrees\<name>`.
pub fn touches_head(changes: &[FolderChange]) -> bool {
    let counts = |name: &WStr| {
        let whole = name.to_display().to_lowercase().replace('/', "\\");
        let path = match whole.strip_prefix("worktrees\\") {
            Some(rest) => rest.split_once('\\').map_or("", |(_, own)| own),
            None => whole.as_str(),
        };
        matches!(path, "head" | "index" | "packed-refs") || path.starts_with("refs\\")
    };
    changes.iter().any(|change| match change {
        FolderChange::Added(n) | FolderChange::Removed(n) | FolderChange::Changed(n) => counts(n),
        FolderChange::Renamed { old, new } => counts(old) || counts(new),
        FolderChange::Overflow => true,
    })
}

/// Reads the repository `folder` is in: `head` gets the branch and upstream first, then the
/// changed files are counted, giving up after `limit`.
pub fn read(
    folder: &Location,
    limit: Duration,
    cancel: &Cancel,
    head: &mut dyn FnMut(GitHead),
) -> Result<Outcome, Halt> {
    cancel.check()?;
    let path = path_of(folder);
    if inside_git_dir(&path) {
        return Ok(Outcome::NoRepository);
    }
    let Ok(repo) = gix::discover(&path) else {
        return Ok(Outcome::NoRepository);
    };
    let Some(workdir) = repo.workdir() else {
        return Ok(Outcome::NoRepository);
    };
    let below = below_root(workdir, &path);
    let root = location_of(workdir)?;
    // The shared git folder: a linked work tree's own head and index lie in it too.
    let git_dir = location_of(repo.common_dir())?;
    cancel.check()?;
    head(read_head(&repo, root, git_dir).map_err(failed)?);
    cancel.check()?;
    Ok(Outcome::Changes(count(
        &repo,
        below.as_deref(),
        limit,
        cancel,
    )?))
}

/// `folder`'s parts below the work tree's root, lowercased for matching gix paths without
/// case; `None` when the two paths do not line up (the marks are then left out).
fn below_root(root: &Path, folder: &Path) -> Option<Vec<String>> {
    let parts = |p: &Path| -> Vec<String> {
        p.components()
            .filter_map(|c| match c {
                Component::Normal(n) => Some(n.to_string_lossy().to_lowercase()),
                _ => None,
            })
            .collect()
    };
    let (root, folder) = (parts(root), parts(folder));
    folder.strip_prefix(root.as_slice()).map(<[String]>::to_vec)
}

fn read_head(
    repo: &gix::Repository,
    root: Location,
    git_dir: Location,
) -> Result<GitHead, Box<dyn std::error::Error>> {
    let name = repo.head_name()?;
    let id = repo.head_id().ok().map(|id| id.detach());
    let (branch, detached) = match (&name, id) {
        (Some(name), _) => (name.shorten().to_string(), false),
        (None, Some(id)) => (id.to_hex_with_len(7).to_string(), true),
        (None, None) => (String::new(), true),
    };
    let upstream = match (&name, id) {
        (Some(name), Some(ours)) => upstream(repo, name.as_ref(), ours)?,
        _ => None,
    };
    Ok(GitHead {
        root,
        git_dir,
        branch,
        detached,
        upstream,
    })
}

fn upstream(
    repo: &gix::Repository,
    branch: &gix::refs::FullNameRef,
    ours: gix::ObjectId,
) -> Result<Option<Upstream>, Box<dyn std::error::Error>> {
    let Some(tracking) =
        repo.branch_remote_tracking_ref_name(branch, gix::remote::Direction::Fetch)
    else {
        return Ok(None);
    };
    let tracking = tracking?;
    // A configured upstream that was never fetched has nothing to count against.
    let Ok(mut reference) = repo.find_reference(tracking.as_ref()) else {
        return Ok(None);
    };
    let theirs = reference.peel_to_id()?.detach();
    let walk =
        |from: gix::ObjectId, hidden: gix::ObjectId| -> Result<u32, Box<dyn std::error::Error>> {
            let mut n = 0u32;
            for commit in repo.rev_walk([from]).with_hidden([hidden]).all()? {
                commit?;
                n = n.saturating_add(1);
            }
            Ok(n)
        };
    Ok(Some(Upstream {
        name: tracking.shorten().to_string(),
        ahead: walk(ours, theirs)?,
        behind: walk(theirs, ours)?,
    }))
}

/// Counts changed files across the repository and marks the rows of the folder at `below`;
/// `None` past `limit`.
fn count(
    repo: &gix::Repository,
    below: Option<&[String]>,
    limit: Duration,
    cancel: &Cancel,
) -> Result<Option<GitStatus>, Halt> {
    let stop = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicBool::new(false));
    let deadline = Instant::now() + limit;
    let timer = {
        let (stop, done, cancel) = (stop.clone(), done.clone(), cancel.clone());
        std::thread::Builder::new()
            .name("git-limit".into())
            .spawn(move || {
                while !done.load(Ordering::SeqCst) {
                    if cancel.is_cancelled() || Instant::now() >= deadline {
                        stop.store(true, Ordering::SeqCst);
                        return;
                    }
                    std::thread::sleep(TICK);
                }
            })
            .map_err(failed)?
    };
    let counted = tally(repo, below, stop.clone());
    done.store(true, Ordering::SeqCst);
    let _ = timer.join();
    cancel.check()?;
    if stop.load(Ordering::SeqCst) || Instant::now() > deadline {
        return Ok(None);
    }
    counted.map(Some).map_err(failed)
}

/// What one status item says of its path.
struct Seen {
    /// The mark of the path's own row; `None` for a deleted path, which has no row.
    mark: Option<RowMark>,
    /// A change that puts a dot on the folders above it (spec 08 §5.1).
    change: bool,
    /// An untracked or ignored folder: every row below it has its mark.
    folder: bool,
}

fn seen(item: &gix::status::Item) -> Option<Seen> {
    use gix::diff::index::ChangeRef;
    let (mark, folder) = match item {
        gix::status::Item::TreeIndex(change) => match change {
            ChangeRef::Addition { .. } => (Some(RowMark::Added), false),
            ChangeRef::Deletion { .. } => (None, false),
            ChangeRef::Modification { .. } => (Some(RowMark::Staged), false),
            ChangeRef::Rewrite { .. } => (Some(RowMark::Renamed), false),
        },
        gix::status::Item::IndexWorktree(change) => match change {
            Worktree::DirectoryContents { entry, .. } => {
                let folder = entry.disk_kind == Some(Kind::Directory);
                match entry.status {
                    Status::Untracked => (Some(RowMark::Untracked), folder),
                    Status::Ignored(_) => (Some(RowMark::Ignored), folder),
                    _ => return None,
                }
            }
            Worktree::Modification {
                status: EntryStatus::Change(Change::SubmoduleModification(_)),
                ..
            } => (Some(RowMark::Inside), false),
            other => match other.summary()? {
                Summary::Removed => (None, false),
                Summary::Conflict => (Some(RowMark::Conflicted), false),
                Summary::IntentToAdd => (Some(RowMark::Added), false),
                Summary::Renamed | Summary::Copied => (Some(RowMark::Renamed), false),
                Summary::Added => (Some(RowMark::Untracked), false),
                Summary::Modified | Summary::TypeChange => (Some(RowMark::Modified), false),
            },
        },
    };
    Some(Seen {
        change: mark != Some(RowMark::Ignored),
        mark,
        folder,
    })
}

/// The marks of the rows of the folder at `below`, gathered from the repository's paths.
#[derive(Default)]
struct Marks {
    all: Option<RowMark>,
    rows: HashMap<String, (String, RowMark)>,
}

impl Marks {
    fn add(&mut self, below: &[String], path: &BStr, seen: &Seen) {
        let parts: Vec<&BStr> = path.split_str("/").map(|p| p.as_bstr()).collect();
        let lower = |p: &BStr| p.to_str_lossy().to_lowercase();
        let along = parts
            .iter()
            .zip(below)
            .take_while(|(p, b)| lower(p) == **b)
            .count();
        if along == parts.len() {
            // The path is the folder itself or above it.
            if seen.folder {
                self.all = self.all.max(seen.mark);
            }
            return;
        }
        if along < below.len() {
            return;
        }
        let child = parts[along];
        let mark = if parts.len() == along + 1 {
            seen.mark
        } else if seen.change {
            Some(RowMark::Inside)
        } else {
            None
        };
        let Some(mark) = mark else { return };
        let slot = self
            .rows
            .entry(lower(child))
            .or_insert_with(|| (child.to_str_lossy().into_owned(), mark));
        slot.1 = slot.1.max(mark);
    }
}

fn tally(
    repo: &gix::Repository,
    below: Option<&[String]>,
    stop: Arc<AtomicBool>,
) -> Result<GitStatus, Box<dyn std::error::Error>> {
    let status = repo
        .status(gix::progress::Discard)?
        .untracked_files(gix::status::UntrackedFiles::Collapsed)
        // Ignored folders come as one item each, so a big `target` is not walked; untracked
        // folders come as one item and again file by file, for the folder's mark and the count.
        .dirwalk_options(|o| {
            o.emit_ignored(Some(EmissionMode::CollapseDirectory))
                .emit_collapsed(Some(CollapsedEntriesEmissionMode::All))
        })
        .index_worktree_submodules(gix::status::Submodule::AsConfigured { check_dirty: true })
        .should_interrupt_owned(stop.clone())
        .into_iter(None::<BString>)?;
    let mut c = GitChanges::default();
    let mut files: HashSet<BString> = HashSet::new();
    let mut marks = Marks::default();
    for item in status {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let item = item?;
        let Some(seen) = seen(&item) else {
            continue;
        };
        if let Some(below) = below {
            marks.add(below, item.location(), &seen);
        }
        // The counts are of files: an untracked folder's files come on their own.
        if !seen.change || seen.folder {
            continue;
        }
        match (&item, seen.mark) {
            (gix::status::Item::TreeIndex(_), _) => c.staged += 1,
            (_, Some(RowMark::Untracked)) => c.untracked += 1,
            (_, Some(RowMark::Conflicted)) => c.conflicted += 1,
            _ => c.changed += 1,
        }
        files.insert(item.location().to_owned());
    }
    c.total = u32::try_from(files.len()).unwrap_or(u32::MAX);
    Ok(GitStatus {
        changes: c,
        all: marks.all,
        rows: marks
            .rows
            .into_values()
            .map(|(name, mark)| {
                (
                    WStr::from_units(&name.encode_utf16().collect::<Vec<_>>()),
                    mark,
                )
            })
            .collect(),
    })
}
