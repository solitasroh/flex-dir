//! Spec 03 §6.2: the headers of a grouped list stay what a fresh labelling of the whole list
//! would give, although only the rows a change brought are labelled.
use std::sync::Arc;

use flexdir_core::command::Command;
use flexdir_core::item::{Entry, Flags, FolderChange, RowTexts, UtcTicks};
use flexdir_core::msg::Target;
use flexdir_core::persist::FolderView;
use flexdir_core::sort::{SortKey, SortSpec};
use flexdir_core::testing::{dir, file, Harness};
use flexdir_core::text::WStr;
use flexdir_core::viewmode::ViewMode;

/// The harness starts at this instant, UTC midnight.
const NOW: i64 = 639_028_224_000_000_000;
const HOUR: i64 = 36_000_000_000;

fn dated(name: &str, hours_ago: i64) -> Arc<Entry> {
    let blank: Arc<str> = Arc::from("");
    let texts = RowTexts {
        size: blank.clone(),
        modified: blank.clone(),
        type_name: blank,
    };
    let modified = Some(UtcTicks(NOW - hours_ago * HOUR));
    Arc::new(Entry::new(
        WStr::from(name),
        1,
        modified,
        Flags::NONE,
        texts,
    ))
}

fn grouped_by(key: SortKey) -> Option<FolderView> {
    Some(FolderView::new(
        ViewMode::Details,
        SortSpec::name_ascending(),
        Some(key),
        Vec::new(),
    ))
}

fn open_grouped(h: &mut Harness, key: SortKey, entries: Vec<Arc<Entry>>) {
    let tab = h.active_tab();
    h.input(flexdir_core::msg::Input::AddressSubmit {
        tab,
        text: "C:\\g".into(),
    });
    let en = h.answer_view(grouped_by(key));
    h.list(en, entries);
    h.settle();
}

fn headers(h: &Harness) -> Vec<(String, usize)> {
    h.headers().into_iter().map(|(l, n, _)| (l, n)).collect()
}

fn header(label: &str, count: usize) -> (String, usize) {
    (label.to_string(), count)
}

/// A watch update labels the row it brought and keeps the others; a new sort order carries
/// every label along with its row.
#[test]
fn s03_6_2_headers_follow_updates() {
    let mut h = Harness::new();
    let listing = vec![
        dir("sub"),
        file("a.txt", 1),
        file("b.txt", 1),
        file("c.png", 1),
    ];
    open_grouped(&mut h, SortKey::Type, listing);
    assert_eq!(
        headers(&h),
        [header("폴더", 1), header("PNG", 1), header("TXT", 2)]
    );

    h.change(
        vec![FolderChange::Added("d.md".into())],
        vec![file("d.md", 1)],
    );
    assert_eq!(
        headers(&h),
        [
            header("폴더", 1),
            header("MD", 1),
            header("PNG", 1),
            header("TXT", 2)
        ]
    );
    h.change(
        vec![FolderChange::Renamed {
            old: "b.txt".into(),
            new: "b.png".into(),
        }],
        vec![file("b.png", 1)],
    );
    assert_eq!(
        headers(&h),
        [
            header("폴더", 1),
            header("MD", 1),
            header("PNG", 2),
            header("TXT", 1)
        ]
    );

    h.command(Command::SortBy(SortKey::Type), Target::Active);
    h.settle();
    h.command(Command::SortBy(SortKey::Type), Target::Active);
    h.settle();
    assert_eq!(
        headers(&h),
        [
            header("폴더", 1),
            header("TXT", 1),
            header("PNG", 2),
            header("MD", 1)
        ],
        "descending by type: the groups turn round with their rows"
    );

    h.command(Command::GroupBy(Some(SortKey::Name)), Target::Active);
    h.settle();
    assert_eq!(
        headers(&h),
        [
            header("폴더", 1),
            header("A", 1),
            header("B", 1),
            header("C", 1),
            header("D", 1)
        ],
        "another key labels everything anew"
    );
    h.toggle_group("B");
    assert_eq!(h.names(), ["sub", "a.txt", "c.png", "d.md"]);
    h.change(
        vec![FolderChange::Added("bb.txt".into())],
        vec![file("bb.txt", 1)],
    );
    assert_eq!(
        headers(&h)[2],
        header("B", 2),
        "a folded group still counts its rows"
    );
    assert_eq!(h.names(), ["sub", "a.txt", "c.png", "d.md"]);
}

/// `오늘` moves at midnight: a reread on another day labels the same files again, though
/// none of them changed.
#[test]
fn s03_6_2_modified_groups_follow_the_day() {
    let mut h = Harness::new();
    let listing = || vec![dated("new.txt", 0), dated("old.txt", 30 * 24)];
    open_grouped(&mut h, SortKey::Modified, listing());
    assert_eq!(headers(&h), [header("지난달", 1), header("오늘", 1)]);

    h.advance_ms(25 * 3_600 * 1_000);
    h.command(Command::Refresh, Target::Active);
    let en = h.answer_view(grouped_by(SortKey::Modified));
    h.list(en, listing());
    h.settle();
    assert_eq!(headers(&h), [header("지난달", 1), header("어제", 1)]);
}

/// While a folder fills, batches are sorted only within themselves: a header falls wherever
/// the label changes along the list as it stands, then the final sort gathers the groups.
#[test]
fn s03_6_2_headers_while_the_folder_fills() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.input(flexdir_core::msg::Input::AddressSubmit {
        tab,
        text: "C:\\g".into(),
    });
    let en = h.answer_view(grouped_by(SortKey::Type));
    let batch = |names: &[&str]| -> flexdir_core::effect::Reply {
        flexdir_core::effect::Reply::Batch(names.iter().map(|n| file(n, 1)).collect())
    };
    h.reply(en, batch(&["z.txt"]));
    h.reply(en, batch(&["a.png", "b.txt"]));
    assert_eq!(
        headers(&h),
        [header("TXT", 1), header("PNG", 1), header("TXT", 1)],
        "not gathered yet"
    );
    h.reply(en, batch(&["c.txt", "d.png"]));
    assert_eq!(
        headers(&h),
        [
            header("TXT", 1),
            header("PNG", 1),
            header("TXT", 2),
            header("PNG", 1)
        ],
        "the last group goes on with the rows that carry its label"
    );
    h.reply(en, flexdir_core::effect::Reply::End(Ok(())));
    h.settle();
    assert_eq!(headers(&h), [header("PNG", 2), header("TXT", 3)]);
}
