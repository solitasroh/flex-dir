//! Spec 06 §11.5 `error.log` entry: `{time}\t{recovered|fatal}\t{details}` and an empty line.
//!
//! Not applicable here: "the stack names the throwing function" (the details text is the
//! runtime's), the folder being created, a write failure being swallowed (the executor's).
use flexdir_core::persist::error_entry;

const AT: &str = "2026-08-11T14:23:11+09:00";

#[test]
fn s06_11_5_entry() {
    let details = "InvalidOperationException: 우클릭 한 번에 죽었다\r\n   at Menu.Open()";
    assert_eq!(
        error_entry(AT, true, details),
        format!("2026-08-11T14:23:11+09:00\trecovered\t{details}\r\n\r\n")
    );
    assert!(error_entry(AT, false, details).starts_with("2026-08-11T14:23:11+09:00\tfatal\t"));
}

#[test]
fn s06_11_5_two_entries_two_separators() {
    let log = error_entry(AT, true, "first") + &error_entry(AT, false, "second");
    assert_eq!(log.matches("\r\n\r\n").count(), 2);
}
