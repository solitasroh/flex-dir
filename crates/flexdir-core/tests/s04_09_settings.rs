//! Spec 04 §9-§12: the settings panel, the theme, the update notice and the crash notice.
use flexdir_core::command::Command;
use flexdir_core::effect::{CancelKey, Failure, Job, LaunchOutcome, Reply, Slot, UiAction};
use flexdir_core::error::ErrorKind;
use flexdir_core::msg::{Input, Life, Target};
use flexdir_core::settings::{
    Settings, StartMode, TerminalChoice, TerminalPreset, Theme, PANEL, SETTINGS,
};
use flexdir_core::testing::{file, loc, Harness};
use flexdir_core::view::SettingRowView;

const STATE: &str = "C:\\Users\\me\\AppData\\Roaming\\flex-dir";

fn started(settings: Settings) -> Harness {
    let mut h = Harness::restored(None, settings);
    h.serve(vec![file("a", 1)]);
    h.take_effects();
    h
}

fn panel(h: &Harness) -> Vec<SettingRowView> {
    h.view().settings.expect("the panel is open").rows
}

fn saves(h: &mut Harness) -> Vec<Settings> {
    let fx = h.take_effects();
    let saved = fx.jobs().into_iter().filter_map(|(_, j)| match j {
        Job::SaveSettings(s) => Some(s.clone()),
        _ => None,
    });
    saved.collect()
}

fn pick(h: &mut Harness, key: &'static str, value: &'static str) {
    h.input(Input::SettingPick { key, value });
}

fn typed(h: &mut Harness, key: &'static str, text: &str) {
    h.input(Input::SettingText {
        key,
        text: text.into(),
    });
}

fn text_row(h: &Harness, key: &str) -> (String, bool, Option<String>) {
    let row = panel(h).into_iter().find_map(|r| match r {
        SettingRowView::Text {
            key: k,
            text,
            enabled,
            error,
        } if k == key => Some((text, enabled, error)),
        _ => None,
    });
    row.unwrap_or_else(|| panic!("no text box {key}"))
}

fn notes(h: &Harness) -> Vec<String> {
    let rows = panel(h).into_iter().filter_map(|r| match r {
        SettingRowView::Note(text) => Some(text),
        _ => None,
    });
    rows.collect()
}

/// §9.1, §9.3: the panel opens closed-by-default, top to bottom as the spec lists it, with
/// every setting at its default.
#[test]
fn s04_9_3_the_panel_and_its_defaults() {
    let mut h = started(Settings::default());
    assert!(h.view().settings.is_none(), "closed at first");
    h.command(Command::OpenSettings, Target::Active);

    let outline: Vec<String> = panel(&h)
        .into_iter()
        .map(|r| match r {
            SettingRowView::Heading(text) => format!("# {text}"),
            SettingRowView::Rule => "---".to_string(),
            SettingRowView::Radio { options, .. } => {
                let shown = options
                    .iter()
                    .map(|(_, label, on)| format!("{}{label}", if *on { "(*) " } else { "( ) " }));
                shown.collect::<Vec<_>>().join(" | ")
            }
            SettingRowView::Check { label, checked, .. } => {
                format!("[{}] {label}", if checked { "x" } else { " " })
            }
            SettingRowView::Text {
                key, text, enabled, ..
            } => {
                format!("text {key} {text:?} {}", if enabled { "on" } else { "off" })
            }
            SettingRowView::Combo {
                options, selected, ..
            } => format!("combo {} of {}", options[selected], options.join(", ")),
            SettingRowView::Button { label, enabled, .. } => {
                format!("<{label}>{}", if enabled { "" } else { " off" })
            }
            SettingRowView::Note(text) => format!("- {text}"),
        })
        .collect();
    let expected = [
        "# 정보",
        "- 버전 0.0.0-test",
        "<업데이트 확인>",
        "<상태 폴더 열기>",
        "- C:\\Users\\me\\AppData\\Roaming\\flex-dir",
        "# 테마",
        "(*) 시스템 설정 사용 | ( ) 라이트 | ( ) 다크",
        "# 시작 폴더",
        "(*) 마지막에 보던 폴더 | ( ) 정해 둔 폴더",
        "text startFolder \"\" off",
        "<현재 폴더로>",
        "# 터미널",
        "combo Windows Terminal of Windows Terminal, PowerShell 7, Windows PowerShell, 명령 프롬프트, Git Bash, 사용자 지정",
        "- [>_] 버튼이 현재 폴더에서 여는 프로그램입니다.",
        "text terminalExecutable \"\" off",
        "text terminalArguments \"\" off",
        "- 인자의 {path} 가 현재 폴더 경로로 바뀝니다. 예: start --cwd \"{path}\"",
        "<실행해 보기>",
        "- 상태 폴더에서 열어 봅니다.",
        // The C# panel starts this section with its separator alone (MainWindow.xaml:2845-2848).
        "---",
        "[ ] 숨김·시스템 파일 보기",
        "- 켜면 $Recycle.Bin · System Volume Information · desktop.ini 처럼 평소 감춰진 것이 목록과 트리에 함께 나옵니다.",
        "<닫기>",
    ];
    assert_eq!(outline, expected);

    h.command(Command::CloseSettings, Target::Active);
    assert!(h.view().settings.is_none());
    assert!(
        h.take_effects().is_empty(),
        "opening and closing save nothing"
    );
}

/// Every setting row of the panel stands under the heading its table row names, and every
/// setting is on the panel.
#[test]
fn s04_9_3_panel_rows_match_the_settings_table() {
    use flexdir_core::settings::PanelRow;
    let mut heading = "";
    let mut drawn = Vec::new();
    for row in PANEL {
        match *row {
            PanelRow::Heading(text) => heading = text,
            PanelRow::Rule => heading = "",
            PanelRow::Setting(key) => {
                let spec = SETTINGS
                    .iter()
                    .find(|s| s.json_key == key)
                    .expect("a setting");
                assert_eq!(spec.section, heading, "{key}");
                drawn.push(key);
            }
            _ => {}
        }
    }
    drawn.sort_unstable();
    let mut all: Vec<&str> = SETTINGS.iter().map(|s| s.json_key).collect();
    all.sort_unstable();
    assert_eq!(drawn, all);
}

/// §9.2: a choice is saved the moment it is made, whole; the same value again is nothing.
#[test]
fn s04_9_2_a_change_is_saved_at_once() {
    let mut h = started(Settings::default());
    pick(&mut h, "theme", "Dark");
    assert_eq!(
        saves(&mut h),
        [Settings {
            theme: Theme::Dark,
            ..Settings::default()
        }]
    );
    pick(&mut h, "theme", "Dark");
    assert!(
        h.take_effects().is_empty(),
        "the same value: no save, no reaction"
    );

    pick(&mut h, "startMode", "Fixed");
    assert_eq!(saves(&mut h).len(), 1);
    h.command(Command::OpenSettings, Target::Active);
    assert!(
        text_row(&h, "startFolder").1,
        "the path box opens up for a fixed folder"
    );
}

/// §10: dark, light, or what the OS says; the OS is asked again when it says it changed,
/// which shows only in the system mode.
#[test]
fn s04_10_theme() {
    // (theme picked, OS dark, drawn dark)
    #[rustfmt::skip]
    const CASES: &[(&str, bool, bool)] = &[
        ("System", false, false),
        ("System", true,  true),
        ("Light",  true,  false),
        ("Dark",   false, true),
    ];
    for &(theme, os_dark, dark) in CASES {
        let mut h = started(Settings::default());
        pick(&mut h, "theme", theme);
        h.take_effects();
        h.life(Life::SystemThemeChanged);
        let fx = h.take_effects();
        let key = fx
            .key_of(|j| matches!(j, Job::SystemTheme))
            .expect("the OS is asked again");
        h.reply(key, Reply::Bool(os_dark));
        assert_eq!(h.view().dark, dark, "{theme}, OS dark {os_dark}");
        assert!(h.take_effects().is_empty(), "nothing is saved for it");
    }
}

/// §9.3: the start folder box keeps what was typed; what it means is the folder, or none
/// with the reason below.
#[test]
fn s04_9_3_start_folder_box() {
    // (typed, folder, error)
    #[rustfmt::skip]
    const CASES: &[(&str, Option<&str>, Option<&str>)] = &[
        ("D:\\Work",   Some("D:\\Work"), None),
        ("   ",        None,             None),
        ("work",       None,             Some("전체 경로를 입력하세요")),
        ("C:\\a:b",    None,             Some("경로에 ':' 를 쓸 수 없습니다")),
        ("C:\\a<b",    None,             Some("경로에 쓸 수 없는 문자가 있습니다")),
        ("\\\\",       None,             Some("서버 이름이 없습니다 \u{2014} \\\\서버\\공유 형태로 입력하세요")),
    ];
    for &(text, folder, error) in CASES {
        let mut h = started(Settings::default());
        h.command(Command::OpenSettings, Target::Active);
        typed(&mut h, "startFolder", text);
        let saved = saves(&mut h);
        assert_eq!(saved.len(), 1, "{text:?}: saved whatever it means");
        assert_eq!(saved[0].start_folder, folder.map(loc), "{text:?}");
        let (shown, _, problem) = text_row(&h, "startFolder");
        assert_eq!(shown, text, "kept as typed");
        assert_eq!(problem.as_deref(), error, "{text:?}");
        typed(&mut h, "startFolder", text);
        assert!(h.take_effects().is_empty(), "{text:?}: the same text again");
    }
}

/// §9.3 `현재 폴더로`: the active tab's folder goes into the box and the mode becomes fixed;
/// a tab with no folder changes nothing.
#[test]
fn s04_9_3_use_the_current_folder() {
    let mut h = started(Settings::default());
    h.open("D:\\Work", vec![]);
    h.take_effects();
    h.command(Command::OpenSettings, Target::Active);
    h.command(Command::UseCurrentFolderAsStart, Target::Active);
    let saved = saves(&mut h);
    assert_eq!(saved.len(), 1);
    assert_eq!(
        (saved[0].start_mode, saved[0].start_folder.clone()),
        (StartMode::Fixed, Some(loc("D:\\Work")))
    );
    assert_eq!(text_row(&h, "startFolder"), ("D:\\Work".into(), true, None));

    let mut h = Harness::new();
    h.command(Command::UseCurrentFolderAsStart, Target::Active);
    assert!(h.take_effects().is_empty());
}

/// §9.4: a terminal change reaches every tab of every pane, which then looks for it; the
/// custom boxes only count while "custom" is chosen, and blank is "not set".
#[test]
fn s04_9_4_terminal_choice() {
    let mut h = started(Settings::default());
    h.command(Command::SetSplit(2), Target::Active);
    h.command(Command::NewTab, Target::Active);
    h.take_effects();
    let searched = |h: &mut Harness| -> Vec<TerminalChoice> {
        let fx = h.take_effects();
        let asked = fx.jobs().into_iter().filter_map(|(_, j)| match j {
            Job::DetectTools { terminal } => Some(terminal.clone()),
            _ => None,
        });
        asked.collect()
    };

    pick(&mut h, "terminalPreset", "PowerShell7");
    let preset = TerminalChoice::Preset(TerminalPreset::PowerShell7);
    assert_eq!(
        searched(&mut h),
        vec![preset.clone(); 3],
        "three tabs in two panes"
    );

    typed(&mut h, "terminalExecutable", "C:\\tools\\wezterm-gui.exe");
    assert!(
        searched(&mut h).is_empty(),
        "a preset does not carry the custom fields"
    );
    h.command(Command::OpenSettings, Target::Active);
    let (text, enabled, _) = text_row(&h, "terminalExecutable");
    assert_eq!(
        (text.as_str(), enabled),
        ("C:\\tools\\wezterm-gui.exe", false),
        "a locked box keeps what was written in it, not the preset's program"
    );

    pick(&mut h, "terminalPreset", "Custom");
    let custom = TerminalChoice::Custom {
        exe: Some("C:\\tools\\wezterm-gui.exe".into()),
        args: None,
    };
    assert_eq!(searched(&mut h), vec![custom; 3]);
    assert!(text_row(&h, "terminalArguments").1);

    typed(&mut h, "terminalExecutable", "   ");
    let fx = h.take_effects();
    let saved = fx.jobs().into_iter().find_map(|(_, j)| match j {
        Job::SaveSettings(s) => Some(s.terminal_exe.clone()),
        _ => None,
    });
    assert_eq!(saved, Some(None), "blank folds to not set");
    assert_eq!(
        text_row(&h, "terminalExecutable").0,
        "   ",
        "the box keeps the blanks"
    );
}

/// §9.3 숨김: the toggle reaches every pane; only the visible panes' active tabs reread now.
#[test]
fn s04_9_3_hidden_toggle_rereads_what_is_on_screen() {
    let mut h = started(Settings::default());
    let first = h.active_tab();
    h.command(Command::NewTab, Target::Active);
    h.finish_switch(vec![]);
    let second = h.active_tab();
    h.take_effects();
    h.set_show_hidden(true);
    let fx = h.take_effects();
    assert_eq!(
        fx.count(second, Slot::ViewState),
        1,
        "the tab in front rereads"
    );
    assert_eq!(
        fx.count(first, Slot::ViewState),
        0,
        "the background tab waits"
    );
    assert_eq!(saves_in(&fx), 1);

    // The background tab reads under the new policy when it comes in front.
    h.serve(vec![]);
    h.command(Command::ActivateTab, Target::Tab(first));
    h.finish_switch(vec![]);
    let fx = h.take_effects();
    let listed_hidden = fx
        .jobs()
        .into_iter()
        .any(|(_, j)| matches!(j, Job::Enumerate { prep, .. } if prep.show_hidden));
    assert!(listed_hidden);
}

fn saves_in(fx: &flexdir_core::testing::Effects) -> usize {
    let is_save = |j: &Job| matches!(j, Job::SaveSettings(_));
    fx.jobs().iter().filter(|(_, j)| is_save(j)).count()
}

/// §9.3: `상태 폴더 열기` closes the panel and opens the state folder in the active tab.
/// With no state folder known nothing happens at all: the panel stays
/// (`SettingsViewModel.cs:653-662`).
#[test]
fn s04_9_3_open_the_state_folder() {
    let mut h = started(Settings::default());
    let tab = h.active_tab();
    h.command(Command::OpenSettings, Target::Active);
    h.command(Command::OpenStateFolder, Target::Active);
    assert!(h.view().settings.is_none());
    let fx = h.take_effects();
    assert!(matches!(fx.job(tab, Slot::ViewState), Job::LoadFolderView(l) if *l == loc(STATE)));

    let mut h = Harness::new();
    h.command(Command::OpenSettings, Target::Active);
    h.command(Command::OpenStateFolder, Target::Active);
    assert!(h.view().settings.is_some(), "the panel stays open");
    assert!(
        h.take_effects().is_empty(),
        "no state folder known: nothing opens"
    );
}

fn test_result(h: &Harness) -> Option<String> {
    notes(h).into_iter().find(|n| n.contains("을(를)"))
}

/// §9.5 `실행해 보기`: the chosen terminal opens in the state folder, and the panel says
/// how it went, success included.
#[test]
fn s04_9_5_test_the_terminal() {
    enum Found {
        At(&'static str),
        Nowhere,
        NotSearched,
    }
    // (settings, detection, launch outcome, (exe, args) launched, result line)
    type Case = (
        fn() -> Settings,
        Found,
        Option<Reply>,
        Option<(&'static str, String)>,
        &'static str,
    );
    let pwsh = "C:\\Program Files\\PowerShell\\7\\pwsh.exe";
    let cases: Vec<Case> = vec![
        (
            || Settings {
                terminal: TerminalPreset::PowerShell7,
                ..Settings::default()
            },
            Found::At(pwsh),
            Some(Reply::Launched(LaunchOutcome::Ok)),
            Some((pwsh, format!("-NoLogo -WorkingDirectory \"{STATE}\""))),
            "PowerShell 7 을(를) 열었습니다",
        ),
        (
            || Settings {
                terminal: TerminalPreset::Custom,
                terminal_exe: Some("C:\\tools\\alacritty.exe".into()),
                terminal_args: Some("--working-directory \"{path}\"".into()),
                ..Settings::default()
            },
            Found::NotSearched,
            Some(Reply::Launched(LaunchOutcome::Ok)),
            Some((
                "C:\\tools\\alacritty.exe",
                format!("--working-directory \"{STATE}\""),
            )),
            "사용자 지정 을(를) 열었습니다",
        ),
        (
            || Settings {
                terminal: TerminalPreset::GitBash,
                ..Settings::default()
            },
            Found::Nowhere,
            None,
            None,
            "Git Bash 을(를) 찾을 수 없습니다",
        ),
        (
            || Settings {
                terminal: TerminalPreset::CommandPrompt,
                ..Settings::default()
            },
            Found::At("C:\\Windows\\System32\\cmd.exe"),
            Some(Reply::Launched(LaunchOutcome::Failed(
                ErrorKind::AccessDenied,
            ))),
            Some(("C:\\Windows\\System32\\cmd.exe", String::new())),
            "명령 프롬프트 을(를) 실행할 권한이 없습니다",
        ),
        (
            Settings::default,
            Found::At("C:\\wt.exe"),
            Some(Reply::End(Err(Failure::Other("threw".into())))),
            Some(("C:\\wt.exe", format!("-d \"{STATE}\""))),
            "Windows Terminal 을(를) 열지 못했습니다",
        ),
        (
            || Settings {
                terminal: TerminalPreset::Custom,
                terminal_exe: None,
                ..Settings::default()
            },
            Found::NotSearched,
            None,
            None,
            "사용자 지정 을(를) 찾을 수 없습니다",
        ),
    ];
    for (settings, found, outcome, launched, line) in cases {
        let mut h = started(settings());
        h.command(Command::OpenSettings, Target::Active);
        h.command(Command::TestTerminal, Target::Active);
        let fx = h.take_effects();
        if !fx.jobs().is_empty() {
            assert_eq!(test_result(&h), None, "{line}: no result while it runs");
        }
        let detect = fx.key_of(|j| matches!(j, Job::DetectTools { .. }));
        let fx = match (found, detect) {
            (Found::NotSearched, None) => fx,
            (Found::At(exe), Some(key)) => {
                assert!(
                    !h.enabled(Command::TestTerminal, Target::Active),
                    "{line}: running"
                );
                h.reply(
                    key,
                    Reply::Tools {
                        editor: None,
                        terminal: Some(exe.into()),
                    },
                );
                h.take_effects()
            }
            (Found::Nowhere, Some(key)) => {
                h.reply(
                    key,
                    Reply::Tools {
                        editor: None,
                        terminal: None,
                    },
                );
                h.take_effects()
            }
            _ => panic!("{line}: searched when it should not, or the other way round"),
        };
        let started = fx.jobs().into_iter().find_map(|(key, j)| match j {
            Job::Launch { exe, args, cwd } => {
                assert_eq!(*cwd, loc(STATE), "{line}");
                Some((key, (exe.clone(), args.clone())))
            }
            _ => None,
        });
        let shown = started
            .as_ref()
            .map(|(_, (exe, args))| (exe.as_str(), args.clone()));
        assert_eq!(shown, launched, "{line}");
        if let (Some((key, _)), Some(outcome)) = (started, outcome) {
            h.reply(key, outcome);
        }
        assert_eq!(test_result(&h).as_deref(), Some(line));
        assert!(
            h.enabled(Command::TestTerminal, Target::Active),
            "{line}: over"
        );

        // The next press clears the line before anything else.
        h.hold_saves();
        h.command(Command::TestTerminal, Target::Active);
        if !h.take_effects().jobs().is_empty() {
            assert_eq!(test_result(&h), None, "{line}: the old result goes first");
        }
    }
}

fn update_check(h: &mut Harness) -> CancelKey {
    let fx = h.take_effects();
    fx.key_of(|j| matches!(j, Job::UpdateCheck))
        .expect("a check")
}

/// §11.2-§11.3: one check from the settings panel, and what the panel says.
#[test]
fn s04_11_3_checking_for_an_update() {
    // (check answer, download answer, panel line, bar)
    #[rustfmt::skip]
    let cases: Vec<(Reply, Option<Reply>, &str, Option<&str>)> = vec![
        (Reply::Text(None), None, "최신 버전입니다.", None),
        (Reply::Text(Some("1.2.3".into())), Some(Reply::End(Ok(()))),
            "새 버전 1.2.3 을 받았습니다 \u{2014} 알림에서 '지금 설치' 를 누르세요.",
            Some("새 버전 1.2.3 이 준비됐습니다.")),
        (Reply::End(Err(Failure::Other("offline".into()))), None,
            "확인하지 못했습니다. 잠시 뒤 다시 눌러 보세요.", None),
        (Reply::Text(Some("1.2.3".into())), Some(Reply::End(Err(Failure::Other("cut".into())))),
            "확인하지 못했습니다. 잠시 뒤 다시 눌러 보세요.", None),
    ];
    for (checked, downloaded, line, bar) in cases {
        let mut h = started(Settings::default());
        h.command(Command::OpenSettings, Target::Active);
        h.command(Command::CheckUpdate, Target::Active);
        assert!(notes(&h).contains(&"확인 중\u{2026}".to_string()));
        assert!(
            !h.enabled(Command::CheckUpdate, Target::Active),
            "not twice at once"
        );
        let key = update_check(&mut h);
        h.reply(key, checked);
        if let Some(downloaded) = downloaded {
            assert_eq!(h.view().update_bar, None, "no bar while it downloads");
            assert!(!h.enabled(Command::CheckUpdate, Target::Active));
            let fx = h.take_effects();
            let key = fx.key_of(|j| matches!(j, Job::UpdateDownload(v) if v == "1.2.3"));
            h.reply(key.expect("the version found is downloaded"), downloaded);
        }
        assert!(notes(&h).contains(&line.to_string()), "{line}");
        assert_eq!(h.view().update_bar.as_deref(), bar, "{line}");
        assert!(h.enabled(Command::CheckUpdate, Target::Active));

        // The result is not kept for the next visit.
        h.command(Command::CloseSettings, Target::Active);
        h.command(Command::OpenSettings, Target::Active);
        assert!(!notes(&h).contains(&line.to_string()));
    }
}

/// §11.2, §11.4: the check at the start says nothing however it ends; the bar installs or
/// is put away.
#[test]
fn s04_11_4_the_update_bar() {
    let mut h = Harness::restored(None, Settings::default());
    let key = update_check(&mut h);
    h.reply(key, Reply::End(Err(Failure::Other("offline".into()))));
    h.command(Command::OpenSettings, Target::Active);
    assert!(
        !notes(&h).iter().any(|n| n.contains("확인")),
        "a silent failure"
    );
    assert_eq!(h.view().update_bar, None);
    h.command(Command::InstallUpdate, Target::Active);
    assert!(
        h.take_effects().is_empty(),
        "nothing downloaded, nothing to install"
    );

    let mut h = Harness::restored(None, Settings::default());
    let key = update_check(&mut h);
    h.reply(key, Reply::Text(Some("2.0.0".into())));
    let fx = h.take_effects();
    let key = fx.key_of(|j| matches!(j, Job::UpdateDownload(_))).unwrap();
    h.reply(key, Reply::End(Ok(())));
    assert_eq!(
        h.view().update_bar.as_deref(),
        Some("새 버전 2.0.0 이 준비됐습니다.")
    );
    h.command(Command::InstallUpdate, Target::Active);
    let fx = h.take_effects();
    assert!(matches!(fx.jobs()[..], [(_, Job::UpdateApply(v))] if v == "2.0.0"));

    h.command(Command::DismissUpdate, Target::Active);
    assert_eq!(h.view().update_bar, None);
    h.command(Command::InstallUpdate, Target::Active);
    assert!(
        h.take_effects().is_empty(),
        "put away: not installed from here"
    );
}

fn panic_once(h: &mut Harness) -> &'static str {
    h.life(Life::Panicked {
        what: "index out of bounds".into(),
    });
    let fx = h.take_effects();
    let logged = fx.jobs().into_iter().find_map(|(_, j)| match j {
        Job::ErrorRecord(entry) => Some(entry.clone()),
        _ => None,
    });
    match (logged, fx.ui().first()) {
        (Some(entry), None) => {
            assert!(
                entry.contains("\trecovered\tindex out of bounds\r\n\r\n"),
                "{entry}"
            );
            "survived"
        }
        (None, Some(UiAction::Fatal { entry })) => {
            assert!(
                entry.contains("\tfatal\tindex out of bounds\r\n\r\n"),
                "{entry}"
            );
            "fatal"
        }
        _ => panic!("a panic is either survived or fatal"),
    }
}

const BAR: &str = "문제가 생겼지만 계속 쓸 수 있습니다 \u{2014} panic (error.log)";

/// §12, 06 §11.3: five panics within any minute are survived, the next is fatal; closing
/// the bar does not give them back.
#[test]
fn s04_12_crash_limit() {
    // (seconds between panics, how many, dismiss after each, outcome of the last)
    #[rustfmt::skip]
    const CASES: &[(u64, usize, bool, &str)] = &[
        (0,  1,  false, "survived"),
        (0,  5,  false, "survived"),
        (0,  6,  false, "fatal"),
        (0,  6,  true,  "fatal"),
        (61, 15, false, "survived"),
        (6,  6,  false, "fatal"),
        // The first is exactly a minute old at the sixth and still counts.
        (12, 6,  false, "fatal"),
        (13, 6,  false, "survived"),
    ];
    for &(gap, count, dismiss, last) in CASES {
        let mut h = Harness::new();
        assert_eq!(h.view().crash_bar, None);
        let mut outcome = "";
        for _ in 0..count {
            outcome = panic_once(&mut h);
            if outcome == "survived" {
                assert_eq!(h.view().crash_bar.as_deref(), Some(BAR));
            }
            if dismiss {
                h.command(Command::DismissCrash, Target::Active);
                assert_eq!(h.view().crash_bar, None);
            }
            h.advance_ms(gap * 1_000);
        }
        assert_eq!(outcome, last, "{count} panics {gap}s apart");
    }

    // Five, then a minute and a second: survived again. The fatal one leaves the bar as is.
    let mut h = Harness::new();
    for _ in 0..5 {
        panic_once(&mut h);
    }
    assert_eq!(panic_once(&mut h), "fatal");
    assert_eq!(h.view().crash_bar.as_deref(), Some(BAR));
    h.advance_ms(61_000);
    assert_eq!(panic_once(&mut h), "survived");
}
