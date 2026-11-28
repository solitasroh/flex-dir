//! Spec 06 §3: one resident process, decided by a named mutex; a second run hands its
//! arguments over a named pipe of the same name. Every test uses a name of its own.
#![cfg(windows)]

#[path = "common/limit.rs"]
mod limit;

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use flexdir_win::instance::{self, Gate};
use flexdir_win::{Cancel, Halt};

fn unique(tag: &str) -> String {
    format!("flexdir-test-{}-{tag}", std::process::id())
}

fn os(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

/// Serves `name` on a thread, sending every activation down the channel until `cancel`.
fn serve(name: &str, cancel: &Cancel) -> (mpsc::Receiver<Vec<String>>, mpsc::Receiver<Halt>) {
    let Gate::Primary(primary) = instance::acquire(name).expect("acquire") else {
        panic!("the first gate of a fresh name is primary");
    };
    let (tx, activations) = mpsc::channel();
    let (end_tx, ended) = mpsc::channel();
    let cancel = cancel.clone();
    std::thread::spawn(move || {
        let halt = primary.serve(&cancel, |args| {
            let _ = tx.send(args);
        });
        let _ = end_tx.send(halt);
    });
    (activations, ended)
}

fn secondary(name: &str) -> instance::Secondary {
    match instance::acquire(name).expect("acquire") {
        Gate::Secondary(s) => s,
        Gate::Primary(_) => panic!("the name is already held, so this gate is secondary"),
    }
}

#[test]
fn s06_03_1_name_and_timeout() {
    assert_eq!(instance::NAME, "flex-dir-single-instance");
    assert_eq!(instance::CONNECT_TIMEOUT, Duration::from_secs(3));
}

#[test]
fn s06_03_1_the_mutex_decides_and_dies_with_its_holder() {
    let name = unique("mutex");
    let first = instance::acquire(&name).expect("acquire");
    assert!(matches!(first, Gate::Primary(_)));
    let second = instance::acquire(&name).expect("acquire");
    assert!(matches!(second, Gate::Secondary(_)));
    drop((first, second));
    assert!(matches!(
        instance::acquire(&name).expect("acquire"),
        Gate::Primary(_)
    ));
}

#[test]
fn s06_03_2_exit_code() {
    assert_eq!(instance::exit_code(true), 0);
    assert_eq!(instance::exit_code(false), 1);
}

/// Bytes the C# client writes, dumped with `tools/instance-probe bytes`.
#[rustfmt::skip]
const WIRE: &[(&[&str], &[u8])] = &[
    (&[], b""),
    (&[r"C:\A"], b"C:\\A\r\n"),
    (
        &[r"C:\A", r"C:\폴더 이름", "", "  pad  "],
        b"\x43\x3A\x5C\x41\x0D\x0A\x43\x3A\x5C\xED\x8F\xB4\xEB\x8D\x94\x20\xEC\x9D\xB4\xEB\xA6\x84\x0D\x0A\x0D\x0A\x20\x20\x70\x61\x64\x20\x20\x0D\x0A",
    ),
];

#[test]
fn s06_03_2_wire_format_matches_the_csharp_client() {
    for &(args, bytes) in WIRE {
        assert_eq!(instance::encode(&os(args)), bytes, "{args:?}");
    }
}

#[test]
fn s06_03_2_lone_surrogate_goes_as_replacement_character() {
    // Derived from code: .NET's UTF8Encoding(false) replaces a lone surrogate with U+FFFD.
    let arg = OsString::from_wide(&[0x0041, 0xD800, 0x0042]);
    assert_eq!(instance::encode(&[arg]), b"A\xEF\xBF\xBDB\r\n");
}

#[rustfmt::skip]
const PARSE: &[(&[u8], &[&str])] = &[
    (b"", &[]),
    (b"C:\\A\r\n", &[r"C:\A"]),
    // An empty argument is a line of its own and is dropped.
    (b"a\r\n\r\nb\r\n", &["a", "b"]),
    // Spaces stay; only the trailing CRs go.
    (b"  pad  \r\n", &["  pad  "]),
    (b"a\r\r\n", &["a"]),
    (b"a\nb", &["a", "b"]),
    (b"a\rb\r\n", &["a\rb"]),
    (b"\r\n\r\n", &[]),
    // Derived from code: StreamReader(Encoding.UTF8) skips a UTF-8 BOM.
    (b"\xEF\xBB\xBFC:\\A\r\n", &[r"C:\A"]),
    // Derived from code: invalid UTF-8 decodes to U+FFFD.
    (b"\xFFx\r\n", &["\u{FFFD}x"]),
];

#[test]
fn s06_03_3_parse_rules() {
    for &(bytes, args) in PARSE {
        assert_eq!(instance::decode(bytes), args, "{bytes:?}");
    }
}

#[test]
fn s06_03_3_second_run_hands_its_arguments_to_the_first() {
    limit::within(Duration::from_secs(20), || {
        let name = unique("roundtrip");
        let cancel = Cancel::new();
        let (got, _ended) = serve(&name, &cancel);
        let args = os(&[r"C:\폴더 이름", "", "  pad  ", "--new-window"]);
        assert_eq!(
            secondary(&name).send(&args, instance::CONNECT_TIMEOUT),
            Ok(true)
        );
        assert_eq!(
            got.recv_timeout(Duration::from_secs(5)).unwrap(),
            [r"C:\폴더 이름", "  pad  ", "--new-window"]
        );
        cancel.cancel();
    });
}

#[test]
fn s06_03_3_no_arguments_is_an_empty_activation() {
    limit::within(Duration::from_secs(20), || {
        let name = unique("empty");
        let cancel = Cancel::new();
        let (got, _ended) = serve(&name, &cancel);
        assert_eq!(
            secondary(&name).send(&[], instance::CONNECT_TIMEOUT),
            Ok(true)
        );
        assert_eq!(
            got.recv_timeout(Duration::from_secs(5)).unwrap(),
            Vec::<String>::new()
        );
        cancel.cancel();
    });
}

#[test]
fn s06_03_3_sends_arrive_in_order() {
    limit::within(Duration::from_secs(20), || {
        let name = unique("order");
        let cancel = Cancel::new();
        let (got, _ended) = serve(&name, &cancel);
        let gate = secondary(&name);
        assert_eq!(
            gate.send(&os(&[r"C:\A"]), instance::CONNECT_TIMEOUT),
            Ok(true)
        );
        assert_eq!(
            gate.send(&os(&[r"C:\B"]), instance::CONNECT_TIMEOUT),
            Ok(true)
        );
        let wait = Duration::from_secs(5);
        assert_eq!(got.recv_timeout(wait).unwrap(), [r"C:\A"]);
        assert_eq!(got.recv_timeout(wait).unwrap(), [r"C:\B"]);
        cancel.cancel();
    });
}

#[test]
fn s06_03_3_fifty_connect_and_drop_in_a_row_all_arrive() {
    limit::within(Duration::from_secs(60), || {
        let name = unique("fifty");
        let cancel = Cancel::new();
        let (got, ended) = serve(&name, &cancel);
        let gate = secondary(&name);
        for i in 0..50 {
            assert_eq!(
                gate.send(&[], instance::CONNECT_TIMEOUT),
                Ok(true),
                "send {i}"
            );
        }
        for i in 0..50 {
            assert!(
                got.recv_timeout(Duration::from_secs(5)).is_ok(),
                "activation {i} arrived"
            );
        }
        assert!(ended.try_recv().is_err(), "the loop is still listening");
        cancel.cancel();
    });
}

#[test]
fn s06_03_3_nobody_listening_is_false_within_the_timeout() {
    limit::within(Duration::from_secs(10), || {
        let name = unique("deaf");
        let _primary = instance::acquire(&name).expect("acquire");
        let started = Instant::now();
        assert_eq!(
            secondary(&name).send(&[], Duration::from_millis(300)),
            Ok(false)
        );
        let took = started.elapsed();
        assert!(
            took >= Duration::from_millis(300) && took < Duration::from_secs(2),
            "{took:?}"
        );
    });
}

#[test]
fn s06_03_2_a_server_that_opens_late_still_gets_the_arguments() {
    limit::within(Duration::from_secs(20), || {
        let name = unique("late");
        let Gate::Primary(primary) = instance::acquire(&name).expect("acquire") else {
            panic!("primary");
        };
        let cancel = Cancel::new();
        let (tx, got) = mpsc::channel();
        let serving = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            primary.serve(&serving, |args| {
                let _ = tx.send(args);
            })
        });
        assert_eq!(
            secondary(&name).send(&os(&[r"C:\late"]), instance::CONNECT_TIMEOUT),
            Ok(true)
        );
        assert_eq!(
            got.recv_timeout(Duration::from_secs(5)).unwrap(),
            [r"C:\late"]
        );
        cancel.cancel();
    });
}

#[test]
fn s06_03_3_cancel_ends_the_loop() {
    limit::within(Duration::from_secs(10), || {
        let name = unique("cancel");
        let cancel = Cancel::new();
        let (_got, ended) = serve(&name, &cancel);
        std::thread::sleep(Duration::from_millis(100));
        cancel.cancel();
        assert_eq!(
            ended.recv_timeout(Duration::from_secs(2)).unwrap(),
            Halt::Cancelled
        );
    });
}

#[test]
fn s06_03_3_already_cancelled_takes_nothing() {
    limit::within(Duration::from_secs(10), || {
        let name = unique("precancelled");
        let cancel = Cancel::new();
        cancel.cancel();
        let (got, ended) = serve(&name, &cancel);
        assert_eq!(
            ended.recv_timeout(Duration::from_secs(2)).unwrap(),
            Halt::Cancelled
        );
        assert!(got.try_recv().is_err());
    });
}

// "A second run trying to receive" and "the resident process sending to itself" are refused
// with exceptions in C#; here `serve` exists only on `Primary` and `send` only on
// `Secondary`, so neither can be written.

/// The C# probe, built from `tools/instance-probe` (see its Program.cs).
fn probe() -> std::path::PathBuf {
    std::env::var_os("FLEXDIR_INSTANCE_PROBE")
        .expect("FLEXDIR_INSTANCE_PROBE names the built InstanceProbe.exe")
        .into()
}

#[test]
#[ignore = "needs the .NET probe; run with FLEXDIR_INSTANCE_PROBE set"]
fn s06_03_csharp_second_run_to_rust_resident() {
    limit::within(Duration::from_secs(30), || {
        let name = unique("cs-to-rust");
        let cancel = Cancel::new();
        let (got, _ended) = serve(&name, &cancel);
        let status = std::process::Command::new(probe())
            .args(["send", &name, r"C:\폴더 이름", "", "  pad  "])
            .status()
            .expect("run the probe");
        assert_eq!(status.code(), Some(0));
        assert_eq!(
            got.recv_timeout(Duration::from_secs(5)).unwrap(),
            [r"C:\폴더 이름", "  pad  "]
        );
        cancel.cancel();
    });
}

#[test]
#[ignore = "needs the .NET probe; run with FLEXDIR_INSTANCE_PROBE set"]
fn s06_03_rust_second_run_to_csharp_resident() {
    use std::io::{BufRead, BufReader};
    limit::within(Duration::from_secs(30), || {
        let name = unique("rust-to-cs");
        let mut child = std::process::Command::new(probe())
            .args(["serve", &name, "2"])
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("run the probe");
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        assert_eq!(lines.next().unwrap().unwrap(), "ready");
        let gate = secondary(&name);
        let args = os(&[r"C:\폴더 이름", "", "  pad  "]);
        assert_eq!(gate.send(&args, instance::CONNECT_TIMEOUT), Ok(true));
        assert_eq!(gate.send(&[], instance::CONNECT_TIMEOUT), Ok(true));
        assert_eq!(
            lines.next().unwrap().unwrap(),
            r#"["C:\\\uD3F4\uB354 \uC774\uB984","  pad  "]"#
        );
        assert_eq!(lines.next().unwrap().unwrap(), "[]");
        assert!(child.wait().unwrap().success());
    });
}
