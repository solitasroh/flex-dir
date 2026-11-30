//! Spec 02 §19.3 `settings.json`. Expectations come from `JsonSettingsStore` itself
//! (`tools/persist-probe` at tag v1.0.1, System.Text.Json 10.0): `fixtures/persist/settings`; `cs-*` cases
//! are the inputs of `JsonSettingsStoreTests`.
//!
//! Not applicable here (the executor's file handling): a missing file, the `.tmp` replace, the
//! folder being created, a locked file, a cancelled token.
use std::fs;
use std::path::Path;

use flexdir_core::location::Location;
use flexdir_core::persist::{decode_settings, encode_settings, Decoded};
use flexdir_core::settings::{Settings, StartMode, TerminalPreset, Theme, PRESETS};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/persist");

fn esc(units: &[u16]) -> String {
    let mut out = String::from("\"");
    for &u in units {
        if (0x20..0x7F).contains(&u) && u != 0x22 && u != 0x5C {
            out.push(char::from(u as u8));
        } else {
            out.push_str(&format!("\\u{u:04X}"));
        }
    }
    out.push('"');
    out
}

fn esc_str(s: Option<&str>) -> String {
    s.map_or("null".to_string(), |s| {
        esc(&s.encode_utf16().collect::<Vec<u16>>())
    })
}

/// The probe's dump line for what the store hands the app.
fn dump(d: &Decoded<Settings>) -> String {
    let (s, bak) = match d {
        Decoded::Ok(s) => (s.clone(), false),
        Decoded::Corrupt => (Settings::default(), true),
    };
    format!(
        "startMode={:?} startFolder={} hidden={} theme={:?} preset={:?} exe={} args={} bak={}",
        s.start_mode,
        s.start_folder
            .as_ref()
            .map_or("null".to_string(), |l| esc(l.display().units())),
        s.show_hidden,
        s.theme,
        s.terminal,
        esc_str(s.terminal_exe.as_deref()),
        esc_str(s.terminal_args.as_deref()),
        bak
    )
}

fn decode(json: &str) -> Settings {
    match decode_settings(json.as_bytes()) {
        Decoded::Ok(s) => s,
        Decoded::Corrupt => panic!("{json} read as corrupt"),
    }
}

fn at(path: &str) -> Location {
    let units: Vec<u16> = path.encode_utf16().collect();
    Location::parse(&units).expect("valid path")
}

/// §19.3 항목별 판정 (file, start mode, start folder, hidden, theme, preset, `.bak`).
/// The "파일 없음" row is the caller's: there are no bytes to decode.
type Item = (
    &'static str,
    StartMode,
    Option<&'static str>,
    bool,
    Theme,
    TerminalPreset,
    bool,
);

#[rustfmt::skip]
const ITEMS: &[Item] = &[
    (r#"{ "theme": "Blah", "showHiddenItems": true }"#, StartMode::LastFolder, None, true, Theme::System, TerminalPreset::WindowsTerminal, false),
    (r#"{ "terminalPreset": "Nonsense", "theme": "Dark", "showHiddenItems": true }"#, StartMode::LastFolder, None, true, Theme::Dark, TerminalPreset::WindowsTerminal, false),
    (r#"{ "terminalPreset": "99" }"#, StartMode::LastFolder, None, false, Theme::System, TerminalPreset::WindowsTerminal, false),
    (r#"{ "startMode": "Blah", "showHiddenItems": true }"#, StartMode::LastFolder, None, true, Theme::System, TerminalPreset::WindowsTerminal, false),
    (r#"{ "startMode": "Fixed", "startFolder": "||이건 경로가 아니다||", "showHiddenItems": true }"#, StartMode::Fixed, None, true, Theme::System, TerminalPreset::WindowsTerminal, false),
    ("{ 이건 JSON 이 아니다", StartMode::LastFolder, None, false, Theme::System, TerminalPreset::WindowsTerminal, true),
    // §19.3 버전 처리: files from before the theme and the terminal settings, and `{}`.
    (r#"{"startMode": "Fixed", "showHiddenItems": true}"#, StartMode::Fixed, None, true, Theme::System, TerminalPreset::WindowsTerminal, false),
    (r#"{"startMode": "Fixed", "startFolder": "C:\\work", "showHiddenItems": true, "theme": "Dark"}"#, StartMode::Fixed, Some(r"C:\work"), true, Theme::Dark, TerminalPreset::WindowsTerminal, false),
    ("{}", StartMode::LastFolder, None, false, Theme::System, TerminalPreset::WindowsTerminal, false),
];

#[test]
fn s02_19_3_item_by_item() {
    for &(json, mode, folder, hidden, theme, preset, bak) in ITEMS {
        let (s, corrupt) = match decode_settings(json.as_bytes()) {
            Decoded::Ok(s) => (s, false),
            Decoded::Corrupt => (Settings::default(), true),
        };
        assert_eq!(corrupt, bak, ".bak for {json}");
        assert_eq!(s.start_mode, mode, "start mode of {json}");
        assert_eq!(s.start_folder, folder.map(at), "start folder of {json}");
        assert_eq!(s.show_hidden, hidden, "hidden of {json}");
        assert_eq!(s.theme, theme, "theme of {json}");
        assert_eq!(s.terminal, preset, "preset of {json}");
        assert_eq!(
            (s.terminal_exe.clone(), s.terminal_args.clone()),
            (None, None),
            "custom of {json}"
        );
    }
}

/// §19.3 예시 (기본값을 저장한 파일), byte for byte.
#[test]
fn s02_19_3_default_example() {
    let example = "{\r\n  \"startMode\": \"LastFolder\",\r\n  \"startFolder\": null,\r\n  \
        \"showHiddenItems\": false,\r\n  \"theme\": \"System\",\r\n  \
        \"terminalPreset\": \"WindowsTerminal\",\r\n  \"terminalExecutable\": null,\r\n  \
        \"terminalArguments\": null\r\n}";
    assert_eq!(
        String::from_utf8(encode_settings(&Settings::default())).unwrap(),
        example
    );
}

/// §19.3 예시 (사용자 지정 터미널·고정 시작 폴더): `\u0022` and `\"` both read as `"`.
#[test]
fn s02_19_3_custom_example() {
    let s = decode(
        r#"{
  "startMode": "Fixed",
  "startFolder": "C:\\work",
  "showHiddenItems": true,
  "theme": "Dark",
  "terminalPreset": "Custom",
  "terminalExecutable": "wezterm-gui.exe",
  "terminalArguments": "start --cwd \u0022{path}\u0022"
}"#,
    );
    let expected = Settings {
        start_mode: StartMode::Fixed,
        start_folder: Some(at(r"C:\work")),
        show_hidden: true,
        theme: Theme::Dark,
        terminal: TerminalPreset::Custom,
        terminal_exe: Some("wezterm-gui.exe".to_string()),
        terminal_args: Some("start --cwd \"{path}\"".to_string()),
    };
    assert_eq!(s, expected);
    assert_eq!(
        decode(r#"{"terminalArguments": "start --cwd \"{path}\""}"#).terminal_args,
        expected.terminal_args
    );
}

/// §19.3: blank custom fields are written as null; every preset round trips.
#[test]
fn s02_19_3_round_trip() {
    for p in PRESETS {
        let s = Settings {
            terminal: p.preset,
            ..Settings::default()
        };
        assert_eq!(
            decode(&String::from_utf8(encode_settings(&s)).unwrap()),
            s,
            "{:?}",
            p.preset
        );
    }
    let blank = Settings {
        terminal: TerminalPreset::Custom,
        terminal_exe: Some("   ".to_string()),
        terminal_args: Some(String::new()),
        ..Settings::default()
    };
    let read = decode(&String::from_utf8(encode_settings(&blank)).unwrap());
    assert_eq!((read.terminal_exe, read.terminal_args), (None, None));
}

/// Undefined enum numbers: the C# store keeps `(ThemeMode)99` and writes `"99"` back; Rust has
/// no such value and reads the variant that behaves the same (spec 02 uncertain 2).
#[rustfmt::skip]
const DEVIATIONS: &[(&str, &str)] = &[
    ("enum-startMode-2.json", "startMode=LastFolder startFolder=null hidden=false theme=System preset=WindowsTerminal exe=null args=null bak=false"),
    ("enum-startMode-99.json", "startMode=LastFolder startFolder=null hidden=false theme=System preset=WindowsTerminal exe=null args=null bak=false"),
    ("enum-startMode-neg.json", "startMode=LastFolder startFolder=null hidden=false theme=System preset=WindowsTerminal exe=null args=null bak=false"),
    ("enum-theme-99.json", "startMode=LastFolder startFolder=null hidden=false theme=System preset=WindowsTerminal exe=null args=null bak=false"),
    ("enum-theme-comma.json", "startMode=LastFolder startFolder=null hidden=false theme=System preset=WindowsTerminal exe=null args=null bak=false"),
    ("enum-theme-neg.json", "startMode=LastFolder startFolder=null hidden=false theme=System preset=WindowsTerminal exe=null args=null bak=false"),
];

/// Every case file read the way `JsonSettingsStore.LoadAsync` read it.
#[test]
fn s02_19_3_matches_csharp_store() {
    let dir = Path::new(FIXTURES).join("settings");
    let expected = fs::read_to_string(dir.join("expected.tsv")).unwrap();
    let mut seen = 0;
    for line in expected.lines() {
        let (name, csharp) = line.split_once('\t').unwrap();
        let bytes = fs::read(dir.join("cases").join(name)).unwrap();
        let want = DEVIATIONS
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(csharp, |(_, rust)| rust);
        assert_eq!(dump(&decode_settings(&bytes)), want, "{name}");
        seen += 1;
    }
    assert_eq!(
        seen,
        fs::read_dir(dir.join("cases")).unwrap().count(),
        "every case has a line"
    );
}

/// Files the C# store wrote: read back to the same values, written back byte for byte.
#[test]
fn s02_19_3_matches_csharp_output() {
    let dir = Path::new(FIXTURES).join("golden");
    let log = fs::read_to_string(dir.join("golden.log")).unwrap();
    let mut seen = 0;
    for entry in fs::read_dir(dir.join("settings")).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap();
        let bytes = fs::read(&path).unwrap();
        let Decoded::Ok(s) = decode_settings(&bytes) else {
            panic!("{name} read as corrupt")
        };
        let saved = log
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .find(|(n, _)| *n == name)
            .map(|(_, d)| d)
            .unwrap();
        // The store writes blank custom fields as null; the log shows what it was given.
        if name != "blank-custom" {
            assert_eq!(
                format!("{} bak=false", saved),
                dump(&Decoded::Ok(s.clone())),
                "{name}"
            );
        }
        assert_eq!(encode_settings(&s), bytes, "{name} written back");
        seen += 1;
    }
    assert_eq!(seen, 11, "golden settings files");
}

/// A file Rust wrote (`rust-written/rust.json`) as the C# store reads it after a rollback.
#[test]
fn s02_19_3_csharp_reads_rust_output() {
    let dir = Path::new(FIXTURES).join("settings");
    let bytes = fs::read(dir.join("rust-written/rust.json")).unwrap();
    let decoded = decode_settings(&bytes);
    let Decoded::Ok(s) = &decoded else {
        panic!("Rust output read as corrupt")
    };
    assert_eq!(encode_settings(s), bytes, "the file is what Rust writes");
    let csharp = fs::read_to_string(dir.join("rust-written.tsv")).unwrap();
    assert_eq!(format!("rust.json\t{}", dump(&decoded)), csharp.trim_end());
}
