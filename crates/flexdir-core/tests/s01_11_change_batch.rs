//! Spec 01 §11.2: watcher notifications to rereads, removals and renames.
use flexdir_core::item::{ChangeBatch, FolderChange};
use flexdir_core::text::WStr;

/// Shorthand: `+a` added, `-a` removed, `~a` changed, `a>b` renamed, `!` overflow.
fn change(s: &str) -> FolderChange {
    let w = |t: &str| WStr::from(t);
    if s == "!" {
        return FolderChange::Overflow;
    }
    if let Some((old, new)) = s.split_once('>') {
        return FolderChange::Renamed {
            old: w(old),
            new: w(new),
        };
    }
    let (kind, name) = s.split_at(1);
    match kind {
        "+" => FolderChange::Added(w(name)),
        "-" => FolderChange::Removed(w(name)),
        "~" => FolderChange::Changed(w(name)),
        _ => panic!("bad shorthand {s}"),
    }
}

// An unknown change kind cannot be expressed (closed enum), so that rule is not applicable.
type Names = &'static [&'static str];

/// (notifications, reread, removals, renames as `old>new`, full refresh)
#[rustfmt::skip]
const CASES: &[(Names, Names, Names, Names, bool)] = &[
    (&["+new.txt", "~old.txt"], &["new.txt", "old.txt"], &[], &[], false),
    (&["-gone.txt"], &[], &["gone.txt"], &[], false),
    (&[], &[], &[], &[], false),
    (&["old.txt>new.txt"], &["new.txt"], &[], &["old.txt>new.txt"], false),
    (&["report.txt>report.md"], &["report.md"], &[], &["report.txt>report.md"], false),
    (&["a.txt>b.txt", "b.txt>c.txt"], &["b.txt", "c.txt"], &[], &["a.txt>b.txt", "b.txt>c.txt"], false),
    (&["old.txt>new.txt", "OLD.txt>NEW.txt"], &["new.txt"], &[], &["old.txt>new.txt"], false),
    (&["~busy.txt", "~busy.txt", "+busy.txt"], &["busy.txt"], &[], &[], false),
    (&["+Report.txt", "~REPORT.TXT"], &["Report.txt"], &[], &[], false),
    (&["+temp.tmp", "-temp.tmp"], &[], &["temp.tmp"], &[], false),
    (&["-doc.txt", "+doc.txt"], &["doc.txt"], &[], &[], false),
    (&["+c.txt", "+a.txt", "~c.txt"], &["c.txt", "a.txt"], &[], &[], false),
    (&["+a", "-b", "c>d", "!", "~e"], &[], &[], &[], true),
    // Derived from code: an empty old name only rereads the new one.
    (&[">new.txt"], &["new.txt"], &[], &[], false),
    // Spec 01 uncertain 11, kept as is: the old name of a rename keeps its earlier state.
    (&["+old", "old>new"], &["old", "new"], &[], &["old>new"], false),
    // Derived from code: a rename's new name is a reread, so a later removal wins.
    (&["a>b", "-b"], &[], &["b"], &["a>b"], false),
    // Derived from code: order is first appearance across reread and removal.
    (&["-x", "+y", "~z", "-y"], &["z"], &["x", "y"], &[], false),
];

fn shown(v: &[WStr]) -> Vec<String> {
    v.iter().map(WStr::to_display).collect()
}

#[test]
fn s01_11_2_change_batch() {
    for &(input, reread, removals, renames, full) in CASES {
        let changes: Vec<FolderChange> = input.iter().map(|s| change(s)).collect();
        let b = ChangeBatch::from(&changes);
        assert_eq!(shown(&b.reread), reread, "{input:?} reread");
        assert_eq!(shown(&b.removals), removals, "{input:?} removals");
        let got: Vec<String> = b
            .renames
            .iter()
            .map(|(o, n)| format!("{}>{}", o.to_display(), n.to_display()))
            .collect();
        assert_eq!(got, renames, "{input:?} renames");
        assert_eq!(b.full_refresh, full, "{input:?} full");
    }
}
