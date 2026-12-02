//! What each job does once the executor has put it on a thread: the calls into the OS
//! layer and the shape of the reply. Nothing here knows about threads, keys or the mailbox.
use std::sync::Arc;
use std::time::Duration;

use flexdir_core::effect::{self, Drive, Reply, StoreRead};
use flexdir_core::item::{format, Entry, RowTexts, TimeZone};
use flexdir_core::location::Location;
use flexdir_core::persist::{
    iso_local, usage_last_day, usage_line, Decoded, FolderView, GlobalViewState, ViewStateDoc,
};
use flexdir_core::search::Query;
use flexdir_core::sort::{ItemOrder, SortSpec};
use flexdir_core::state::Pixels;
use flexdir_core::text::WStr;
use flexdir_win::locale::LocalZone;
use flexdir_win::source::walk;
use flexdir_win::sta::StaPool;
use flexdir_win::{files, git, shell_info, source, stat, storage, watch, Cancel, Halt};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{
    GetFileAttributesW, FILE_ATTRIBUTE_DIRECTORY, INVALID_FILE_ATTRIBUTES,
};

use super::{apartment, ended, failed, failure, utc_now};

const VIEW_STATE_FILE: &str = "view-state.json";
pub(super) const SETTINGS_FILE: &str = "settings.json";
pub(super) const FAVORITES_FILE: &str = "favorites.json";
const USAGE_FILE: &str = "usage.log";

pub(super) enum Usage {
    Unread,
    LastDay(Option<String>),
}

/// An icon or thumbnail the shell could not give is no picture, not a failed request: the
/// cell keeps its blank.
pub(super) fn picture(found: Result<Option<Pixels>, Halt>) -> Result<Option<Pixels>, Halt> {
    match found {
        Ok(pixels) => Ok(pixels),
        Err(Halt::Failed(_)) => Ok(None),
        Err(Halt::Cancelled) => Err(Halt::Cancelled),
    }
}

/// The folders this machine has; one that is not set leaves the menu.
pub(super) fn known_places(found: Vec<storage::KnownFolder>) -> Reply {
    let places = found
        .into_iter()
        .filter_map(|f| Some((f.label.to_string(), f.at?)));
    Reply::Places(places.collect())
}

pub(super) fn drives(found: Vec<storage::Drive>) -> Reply {
    let drives = found.into_iter().map(|d| Drive {
        root: d.root,
        label: d.label,
        server: d.server,
    });
    Reply::Drives(drives.collect())
}

/// The folders in `folder` the hidden policy lets through, in no particular order: the tree
/// sorts them. A server's shares are folders too.
pub(super) fn child_folders(
    folder: &Location,
    show_hidden: bool,
    cancel: &Cancel,
) -> Result<Reply, Halt> {
    let blank = |_: &Entry| RowTexts {
        size: Arc::from(""),
        modified: Arc::from(""),
        type_name: Arc::from(""),
    };
    let rows = source::RowPrep {
        show_hidden,
        order: &ItemOrder {
            sort: SortSpec::name_ascending(),
            folders_first: true,
            by_location: None,
        },
        texts: &blank,
    };
    let mut found = Vec::new();
    source::enumerate(folder, &rows, cancel, &mut |batch| {
        for entry in batch.iter().filter(|e| e.is_dir()) {
            if let Some(at) = folder.child_of_listing(&entry.name) {
                found.push((entry.name.raw().to_display(), at));
            }
        }
    })?;
    Ok(Reply::Places(found))
}

/// A file, a missing path and a lookup that failed are all "not a folder".
pub(super) fn is_folder(path: &[u16]) -> bool {
    let wide: Vec<u16> = path.iter().copied().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    let attributes = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    attributes != INVALID_FILE_ATTRIBUTES && attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
}

/// The shell's name for the entry's type, from the process cache; a miss asks the one
/// type-name apartment (spec 02 §5). Blank when the shell has none or the listing was
/// cancelled meanwhile.
pub(super) fn type_name(type_names: &StaPool, e: &Entry, cancel: &Cancel) -> Arc<str> {
    let (ext, dir) = (e.ext.raw().units(), e.is_dir());
    if let Some(known) = shell_info::cached_type_name(ext, dir) {
        return known;
    }
    let ext = ext.to_vec();
    let asked = apartment(type_names, cancel, move |cancel| {
        shell_info::type_name(&ext, dir, cancel)
    });
    asked.unwrap_or_else(|_| Arc::from(""))
}

/// Size, time and type strings as the list shows them, built on the listing's own thread.
pub(super) fn row_texts<'a>(
    type_names: &'a StaPool,
    prep: &'a effect::RowPrep,
    cancel: &'a Cancel,
) -> impl Fn(&Entry) -> RowTexts + 'a {
    move |e| RowTexts {
        size: Arc::from(format::size(e.size, e.is_dir(), &prep.culture)),
        modified: Arc::from(format::modified(e.modified, &LocalZone, &prep.culture)),
        type_name: type_name(type_names, e, cancel),
    }
}

pub(super) fn enumerate(
    type_names: &StaPool,
    folder: &Location,
    prep: &effect::RowPrep,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Reply),
) -> Option<Reply> {
    let texts = row_texts(type_names, prep, cancel);
    let rows = source::RowPrep {
        show_hidden: prep.show_hidden,
        order: &prep.order,
        texts: &texts,
    };
    match source::enumerate(folder, &rows, cancel, &mut |batch| {
        emit(Reply::Batch(batch))
    }) {
        Ok(()) => Some(Reply::End(Ok(()))),
        Err(halt) => ended(halt),
    }
}

/// Spec 07 §4: the walk's hits as rows keyed by their path below `start`.
pub(super) fn search(
    type_names: &StaPool,
    start: &Location,
    query: &Query,
    show_hidden: bool,
    prep: &effect::RowPrep,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Reply),
) -> Option<Reply> {
    let texts = row_texts(type_names, prep, cancel);
    let rows = source::RowPrep {
        show_hidden,
        order: &prep.order,
        texts: &texts,
    };
    let w = walk::Walk {
        start,
        query,
        show_hidden,
        threads: walk::threads(),
    };
    let found = walk::walk(&w, cancel, &mut |hits, counts| {
        let rows = walk::rows(start, hits, &rows);
        emit(Reply::Found { rows, counts })
    });
    match found {
        Ok(_) => Some(Reply::End(Ok(()))),
        Err(halt) => ended(halt),
    }
}

/// Returns only once the watch is over: cancelled, or it could not start.
pub(super) fn follow(
    folder: &Location,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Reply),
) -> Option<Reply> {
    let result = watch::watch(folder, cancel, &mut |changes| emit(Reply::Changes(changes)));
    Some(Reply::End(result.map_err(failure)))
}

pub(super) fn reread(
    type_names: &StaPool,
    folder: &Location,
    names: &[WStr],
    prep: &effect::RowPrep,
    cancel: &Cancel,
) -> Option<Reply> {
    let texts = row_texts(type_names, prep, cancel);
    let rows = source::RowPrep {
        show_hidden: prep.show_hidden,
        order: &prep.order,
        texts: &texts,
    };
    match stat::stat(folder, names, &rows, cancel) {
        Ok(found) => Some(Reply::Stat(found)),
        Err(halt) => ended(halt),
    }
}

/// How long the changed-file count may take before it is given up (spec 08 §6.3).
const GIT_LIMIT: Duration = Duration::from_secs(3);

/// The head goes out as soon as it is read; a repository that cannot be read shows as none
/// (spec 08 §2).
pub(super) fn git_status(
    at: &Location,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Reply),
) -> Option<Reply> {
    match git::read(at, GIT_LIMIT, cancel, &mut |head| {
        emit(Reply::GitHead(Some(head)))
    }) {
        Ok(git::Outcome::NoRepository) | Err(Halt::Failed(_)) => Some(Reply::GitHead(None)),
        Ok(git::Outcome::Changes(changes)) => Some(Reply::GitChanges(changes)),
        Err(Halt::Cancelled) => None,
    }
}

/// Spec 08 §6.1: the `.git` folder's changes, one `GitTouched` per group that touches the
/// head, index or refs. A watch that cannot start or dies leaves the status as it is.
pub(super) fn git_watch(
    dir: &Location,
    cancel: &Cancel,
    emit: &mut dyn FnMut(Reply),
) -> Option<Reply> {
    let _ = watch::watch_tree(dir, cancel, &mut |changes| {
        if git::touches_head(&changes) {
            emit(Reply::GitTouched);
        }
    });
    None
}

/// A volume that does not answer has no free space to show, which is not a failure.
pub(super) fn free_space(at: &Location, cancel: &Cancel) -> Option<Reply> {
    match storage::free_space(at, cancel) {
        Ok(space) => Some(Reply::FreeSpace(space)),
        Err(Halt::Cancelled) => None,
        Err(Halt::Failed(_)) => Some(Reply::FreeSpace(None)),
    }
}

pub(super) fn state_file(dir: Option<&Location>, name: &str) -> Option<Location> {
    let name: Vec<u16> = name.encode_utf16().collect();
    dir?.child(&name).ok()
}

pub(super) fn view_state_file(dir: Option<&Location>) -> Option<Location> {
    state_file(dir, VIEW_STATE_FILE)
}

/// Settings and favorites (spec 02 §19.2): no file is a first run; a file that is not what it
/// should be is moved to `.bak`, since nothing else could bring it back; one that cannot be
/// read is left alone.
pub(super) fn load_store<T>(
    dir: Option<&Location>,
    name: &str,
    decode: impl Fn(&[u8]) -> Decoded<T>,
    first_run: impl Fn() -> T,
) -> StoreRead<T> {
    let Some(file) = state_file(dir, name) else {
        return StoreRead::Ok(first_run());
    };
    match files::read(&file) {
        Ok(None) => StoreRead::Ok(first_run()),
        Ok(Some(bytes)) => match decode(&bytes) {
            Decoded::Ok(read) => StoreRead::Ok(read),
            Decoded::Corrupt => {
                files::quarantine(&file);
                StoreRead::Corrupt
            }
        },
        Err(_) => StoreRead::Unreadable,
    }
}

pub(super) fn save_store(dir: Option<&Location>, name: &str, bytes: &[u8]) -> Reply {
    let Some(file) = state_file(dir, name) else {
        return failed("상태 폴더를 알 수 없습니다".into());
    };
    Reply::End(files::replace(&file, bytes).map_err(failure))
}

/// A state that is not there or does not parse is the default state; only a file that
/// could not be read at all is a failure.
pub(super) fn load_global(dir: Option<&Location>) -> Reply {
    let Some(file) = view_state_file(dir) else {
        return Reply::Global(GlobalViewState::default());
    };
    match files::read(&file) {
        Ok(bytes) => Reply::Global(ViewStateDoc::parse(&bytes.unwrap_or_default()).global()),
        Err(f) => Reply::End(Err(failure(f))),
    }
}

/// `End(Ok)` only once the file holds the state: the core takes that as "saved" and does
/// not write an unchanged state again.
pub(super) fn save_global(dir: Option<&Location>, state: &GlobalViewState) -> Reply {
    let Some(file) = view_state_file(dir) else {
        return failed("상태 폴더를 알 수 없습니다".into());
    };
    let saved = files::read(&file).and_then(|bytes| {
        let mut doc = ViewStateDoc::parse(&bytes.unwrap_or_default());
        doc.set_global(state);
        files::replace(&file, &doc.to_bytes())
    });
    Reply::End(saved.map_err(failure))
}

/// One line a day (spec 02 §19.6). The file is read once per process; after that the day
/// written last is remembered, a failed write included.
pub(super) fn record_usage(dir: Option<&Location>, known: &mut Usage) {
    let Some(file) = state_file(dir, USAGE_FILE) else {
        return;
    };
    let now = utc_now();
    let stamp = iso_local(now, LocalZone.offset_minutes_at(now));
    let today = &stamp[..10];
    if matches!(known, Usage::Unread) {
        let read = files::read(&file).ok().flatten();
        *known = Usage::LastDay(read.and_then(|bytes| usage_last_day(&bytes)));
    }
    if matches!(known, Usage::LastDay(Some(day)) if day == today) {
        return;
    }
    files::append(&file, usage_line(&stamp).as_bytes());
    *known = Usage::LastDay(Some(today.to_string()));
}

pub(super) fn load_view(dir: Option<&Location>, folder: &Location) -> Reply {
    let Some(file) = view_state_file(dir) else {
        return Reply::FolderView(None);
    };
    match files::read(&file) {
        Ok(Some(bytes)) => Reply::FolderView(ViewStateDoc::parse(&bytes).folder(folder)),
        Ok(None) => Reply::FolderView(None),
        Err(f) => Reply::End(Err(failure(f))),
    }
}

/// The whole file is read again each time: other folders' records must survive the write.
pub(super) fn save_view(dir: Option<&Location>, folder: &Location, view: &FolderView) -> Reply {
    let Some(file) = view_state_file(dir) else {
        return failed("상태 폴더를 알 수 없습니다".into());
    };
    let saved = files::read(&file).and_then(|bytes| {
        let mut doc = ViewStateDoc::parse(&bytes.unwrap_or_default());
        doc.set_folder(folder, view);
        files::replace(&file, &doc.to_bytes())
    });
    Reply::End(saved.map_err(failure))
}
