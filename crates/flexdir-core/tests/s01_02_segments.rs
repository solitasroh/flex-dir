//! Spec 01 §2: path segments for the address bar breadcrumb.
use flexdir_core::location::Location;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn loc(s: &str) -> Location {
    Location::parse(&w(s)).unwrap_or_else(|e| panic!("{s:?} should parse, got {e:?}"))
}

/// (Name, Path, IsFirst)
type Cell = (&'static str, &'static str, bool);

/// (location, cells)
#[rustfmt::skip]
const CASES: &[(&str, &[Cell])] = &[
    (
        r"C:\Projects\flex-dir",
        &[(r"C:", r"C:\", true), (r"Projects", r"C:\Projects", false), (r"flex-dir", r"C:\Projects\flex-dir", false)],
    ),
    (r"C:\", &[(r"C:", r"C:\", true)]),
    (
        r"\\server\share\a",
        &[(r"\\server", r"\\server", true), (r"share", r"\\server\share", false), (r"a", r"\\server\share\a", false)],
    ),
];

#[test]
fn s01_2_segments() {
    for &(input, expected) in CASES {
        let got: Vec<(String, String, bool)> = loc(input)
            .segments()
            .into_iter()
            .map(|s| (s.label.to_display(), s.path.to_display(), s.is_first))
            .collect();
        let expected: Vec<(String, String, bool)> = expected
            .iter()
            .map(|&(n, p, f)| (n.to_string(), p.to_string(), f))
            .collect();
        assert_eq!(got, expected, "segments of {input:?}");
        for (_, path, _) in &got {
            assert_eq!(
                loc(path).display().to_display(),
                *path,
                "{path:?} parses back"
            );
        }
    }
}
