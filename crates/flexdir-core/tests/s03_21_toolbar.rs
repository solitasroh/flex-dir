//! Spec 03 §21 (known folders), §22 (external tool buttons), §24 (column widths), §2.8 and
//! §25 (a running command is not taken again); 06 §12.4 (the first-item timing).
use flexdir_core::command::{Command, MenuId};
use flexdir_core::effect::{CancelKey, Failure, Job, LaunchOutcome, Reply, Slot};
use flexdir_core::error::ErrorKind;
use flexdir_core::msg::{Input, Life, Target};
use flexdir_core::settings::{Settings, TerminalPreset};
use flexdir_core::sort::SortKey;
use flexdir_core::state::Pixels;
use flexdir_core::testing::{file, loc, Harness};
use flexdir_core::viewmode::ViewMode;

/// Answers the detection the active tab asked for last.
fn found(h: &mut Harness, editor: Option<&str>, terminal: Option<&str>) {
    let tab = h.active_tab();
    let key = h.take_effects().io(tab, Slot::Tools);
    h.reply(
        key,
        Reply::Tools {
            editor: editor.map(String::from),
            terminal: terminal.map(String::from),
        },
    );
}

fn started(settings: Settings) -> Harness {
    let mut h = Harness::restored(None, settings);
    found(
        &mut h,
        Some("C:\\vscode\\Code.exe"),
        Some("C:\\apps\\term.exe"),
    );
    h
}

/// §21: asked once, after the first open that succeeded; the menu is the folders this
/// machine has, in the order given; a pick opens in the same tab, with history.
#[test]
fn s03_21_known_folders() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    let menu = |h: &Harness| -> Vec<String> {
        let rows = h.menu(MenuId::KnownFolders, Target::Active);
        rows.into_iter().map(|r| r.0).collect()
    };
    h.open("C:\\a", vec![]);
    let fx = h.take_effects();
    let key = fx.io(tab, Slot::KnownFolders);
    assert!(menu(&h).is_empty());
    h.open("C:\\b", vec![]);
    assert_eq!(
        h.take_effects().count(tab, Slot::KnownFolders),
        0,
        "not asked twice"
    );

    let places = vec![
        ("홈".to_string(), loc("C:\\Users\\me")),
        ("문서".to_string(), loc("C:\\Users\\me\\Documents")),
    ];
    h.reply(key, Reply::Places(places));
    assert_eq!(menu(&h), ["홈", "문서"]);

    // The icons are asked for one after another, and the menu gets them all at once.
    let pictures = |h: &Harness| h.menu_pictures(MenuId::KnownFolders, Target::Active);
    let icon_asked = |h: &mut Harness| -> Vec<(CancelKey, String, u32)> {
        let asked = h.take_effects();
        let icons = asked.jobs().into_iter().filter_map(|(key, j)| match j {
            Job::ItemIcon { at, px } => Some((key, at.name().to_display(), *px)),
            _ => None,
        });
        icons.collect()
    };
    let dot = Pixels {
        w: 1,
        h: 1,
        rgba: std::sync::Arc::from([0u8, 0, 0, 255]),
    };
    let first = icon_asked(&mut h);
    assert_eq!(first.len(), 1, "one at a time");
    assert_eq!((first[0].1.as_str(), first[0].2), ("me", 32));
    h.reply(first[0].0, Reply::Image(Some(dot.clone())));
    assert_eq!(
        pictures(&h),
        [false, false],
        "not before the last one is in"
    );
    let second = icon_asked(&mut h);
    assert_eq!(second.len(), 1);
    assert_eq!((second[0].1.as_str(), second[0].2), ("Documents", 32));
    // A folder whose icon cannot be read keeps its row, without one.
    h.reply(second[0].0, Reply::End(Err(Failure::Other("shell".into()))));
    assert_eq!(pictures(&h), [true, false]);
    assert!(icon_asked(&mut h).is_empty());

    h.command(Command::OpenKnownFolder(1), Target::Active);
    h.serve(vec![]);
    assert_eq!(h.view().panes[0].tabs[0].title, "Documents");
    h.command(Command::GoBack, Target::Active);
    h.serve(vec![]);
    assert_eq!(h.view().panes[0].tabs[0].title, "b");
    h.take_effects();
    h.command(Command::OpenKnownFolder(7), Target::Active);
    assert!(h.take_effects().is_empty(), "no such row");

    // A list that could not be read leaves the menu empty and is not asked for again.
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![]);
    let key = h.take_effects().io(tab, Slot::KnownFolders);
    h.reply(key, Reply::End(Err(Failure::Other("shell".into()))));
    h.open("C:\\b", vec![]);
    assert_eq!(h.take_effects().count(tab, Slot::KnownFolders), 0);
    assert!(menu(&h).is_empty());

    // A failed first open asks nothing; the next one that succeeds does.
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\denied".into(),
    });
    let en = h.answer_view(None);
    let denied = Failure::Location {
        kind: ErrorKind::AccessDenied,
        at: loc("C:\\denied"),
        code: 5,
    };
    h.reply(en, Reply::End(Err(denied)));
    assert_eq!(h.take_effects().count(tab, Slot::KnownFolders), 0);
    h.open("C:\\ok", vec![]);
    assert_eq!(h.take_effects().count(tab, Slot::KnownFolders), 1);
}

/// §22.2: a button is on when its program was found and the folder is not a server root.
#[test]
fn s03_22_2_when_a_tool_button_is_enabled() {
    // (folder, editor found, terminal found, editor button, terminal button)
    #[rustfmt::skip]
    const CASES: &[(Option<&str>, bool, bool, bool, bool)] = &[
        (Some("C:\\Temp"),               true,  true,  true,  true),
        (Some("C:\\Temp"),               true,  false, true,  false),
        (Some("C:\\Temp"),               false, true,  false, true),
        (Some("\\\\server"),             true,  true,  false, false),
        (Some("\\\\server\\share\\dir"), true,  true,  true,  true),
        (None,                           true,  true,  false, false),
    ];
    for &(folder, editor, terminal, editor_on, terminal_on) in CASES {
        let mut h = Harness::restored(None, Settings::default());
        found(
            &mut h,
            editor.then_some("C:\\Code.exe"),
            terminal.then_some("C:\\wt.exe"),
        );
        match folder {
            Some(folder) => h.open(folder, vec![]),
            None => {
                h.command(Command::NewTab, Target::Active);
                h.life(Life::WindowShown);
                found(&mut h, Some("C:\\Code.exe"), Some("C:\\wt.exe"));
            }
        }
        let on = |cmd| h.enabled(cmd, Target::Active);
        assert_eq!(on(Command::OpenInEditor), editor_on, "{folder:?}");
        assert_eq!(on(Command::OpenInTerminal), terminal_on, "{folder:?}");
    }
}

/// §22.3: what is started, where, with which arguments.
#[test]
fn s03_22_3_what_a_tool_button_starts() {
    // (terminal settings, command, exe, arguments)
    let custom = Settings {
        terminal: TerminalPreset::Custom,
        terminal_exe: Some("wezterm-gui.exe".into()),
        terminal_args: Some("start --cwd \"{path}\"".into()),
        ..Settings::default()
    };
    let cmd_prompt = Settings {
        terminal: TerminalPreset::CommandPrompt,
        ..Settings::default()
    };
    #[rustfmt::skip]
    let cases: Vec<(Settings, Command, &str, &str)> = vec![
        (Settings::default(), Command::OpenInEditor,   "C:\\vscode\\Code.exe", "\"C:\\Temp\""),
        (Settings::default(), Command::OpenInTerminal, "C:\\apps\\term.exe",   "-d \"C:\\Temp\""),
        (custom,              Command::OpenInTerminal, "C:\\apps\\term.exe",   "start --cwd \"C:\\Temp\""),
        (cmd_prompt,          Command::OpenInTerminal, "C:\\apps\\term.exe",   ""),
    ];
    for (settings, cmd, exe, args) in cases {
        let mut h = started(settings);
        h.open("C:\\Temp", vec![file("selected.txt", 1)]);
        h.select(&["selected.txt"]);
        h.take_effects();
        h.command(cmd, Target::Active);
        let fx = h.take_effects();
        let launched = fx.jobs().into_iter().find_map(|(_, j)| match j {
            Job::Launch { exe, args, cwd } => Some((exe.clone(), args.clone(), cwd.clone())),
            _ => None,
        });
        assert_eq!(
            launched,
            Some((exe.to_string(), args.to_string(), loc("C:\\Temp"))),
            "{cmd:?}: the folder, never the selection"
        );
    }
}

/// §22.3: success says nothing; a failure goes to the status line and leaves the status.
/// While the launch is out, the button is not taken again.
#[test]
fn s03_22_3_how_a_launch_ends() {
    // (answer, status line after; `None` = untouched)
    #[rustfmt::skip]
    let cases: Vec<(Reply, Option<&str>)> = vec![
        (Reply::Launched(LaunchOutcome::Ok), None),
        (Reply::Launched(LaunchOutcome::Failed(ErrorKind::NotFound)),
            Some("Windows Terminal 을(를) 찾을 수 없습니다")),
        (Reply::Launched(LaunchOutcome::Failed(ErrorKind::AccessDenied)),
            Some("Windows Terminal 을(를) 실행할 권한이 없습니다")),
        (Reply::Launched(LaunchOutcome::Failed(ErrorKind::Sharing)),
            Some("Windows Terminal 을(를) 열지 못했습니다")),
        (Reply::End(Err(Failure::Other("threw".into()))),
            Some("Windows Terminal 을(를) 열지 못했습니다")),
    ];
    for (answer, line) in cases {
        let mut h = started(Settings::default());
        h.open("C:\\Temp", vec![file("a", 1)]);
        h.take_effects();
        h.command(Command::OpenInTerminal, Target::Active);
        let key = h
            .take_effects()
            .key_of(|j| matches!(j, Job::Launch { .. }))
            .unwrap();
        assert!(!h.enabled(Command::OpenInTerminal, Target::Active));
        assert!(
            h.enabled(Command::OpenInEditor, Target::Active),
            "the other is its own"
        );
        h.reply(key, answer);
        assert_eq!(h.status(), line.unwrap_or("항목 1개"));
        assert!(!h.view().status.error);
        assert!(h.enabled(Command::OpenInTerminal, Target::Active));
    }
}

/// §22.1: a later detection wins; the earlier answer, should it still come, is dropped.
#[test]
fn s03_22_1_the_later_detection_wins() {
    let mut h = Harness::restored(None, Settings::default());
    let tab = h.active_tab();
    h.open("C:\\Temp", vec![]);
    let first = h.take_effects().io(tab, Slot::Tools);
    h.life(Life::WindowShown);
    let fx = h.take_effects();
    assert!(fx.cancels(tab, Slot::Tools));
    let second = fx.io(tab, Slot::Tools);
    let tools = |editor: Option<&str>| Reply::Tools {
        editor: editor.map(String::from),
        terminal: None,
    };
    h.reply(second, tools(None));
    h.reply(first, tools(Some("C:\\old\\Code.exe")));
    assert!(!h.enabled(Command::OpenInEditor, Target::Active));
    h.life(Life::WindowShown);
    let third = h.take_effects().io(tab, Slot::Tools);
    h.reply(third, Reply::End(Err(Failure::Other("probe".into()))));
    assert!(
        !h.enabled(Command::OpenInTerminal, Target::Active),
        "a failed search found none"
    );
}

/// §24, 04 §6.3: a column width is the pane's, cut to 48..800, kept across folders and
/// shared by the pane's tabs. A double click on the edge fits what was measured.
#[test]
fn s03_24_column_widths() {
    #[rustfmt::skip]
    const CASES: &[(f32, f32)] = &[
        (200.0,    200.0),
        (48.0,     48.0),
        (800.0,    800.0),
        (10.0,     48.0),
        (5_000.0,  800.0),
        (f32::NAN, 48.0),
    ];
    for &(dragged, width) in CASES {
        let mut h = Harness::new();
        let pane = h.active_pane();
        h.input(Input::ColumnDrag {
            pane,
            column: 2,
            width: dragged,
        });
        assert_eq!(
            h.view().panes[0].columns,
            Some([320.0, 90.0, width, 140.0]),
            "{dragged}"
        );
    }

    let mut h = Harness::new();
    let pane = h.active_pane();
    h.open("C:\\a", vec![]);
    #[rustfmt::skip]
    const FITS: &[(&[f32], f32)] = &[
        (&[120.0, 200.0, 80.0],              202.0),
        (&[4.0, 10.0],                       48.0),
        (&[f32::NAN, f32::INFINITY, 100.0],  102.0),
        (&[],                                102.0),
        (&[f32::NAN, 0.0, -5.0],             102.0),
    ];
    for &(measured, width) in FITS {
        h.input(Input::ColumnAutofit {
            pane,
            column: 0,
            measured: measured.to_vec(),
        });
        assert_eq!(
            h.view().panes[0].columns.map(|c| c[0]),
            Some(width),
            "{measured:?}"
        );
    }
    h.open("C:\\b", vec![]);
    h.command(Command::NewTab, Target::Active);
    h.finish_switch(vec![]);
    assert_eq!(h.view().panes[0].columns.map(|c| c[0]), Some(102.0));
    assert_eq!(h.view().status.view_mode, "자세히");
    h.command(Command::ViewAs(ViewMode::Tiles), Target::Active);
    assert_eq!(
        h.view().status.view_mode,
        "타일",
        "the status bar names the view mode"
    );
    assert_eq!(
        h.view().panes[0].columns,
        None,
        "columns are a Details thing"
    );
}

/// 03 §2.8: a command that opens is not taken again until its open ends, or a later open
/// replaces it. Different commands do not hold each other.
#[test]
fn s03_2_8_a_running_open_holds_its_command() {
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.open("C:\\a", vec![]);
    h.open("C:\\a\\b", vec![]);
    h.open("C:\\a\\b\\c", vec![]);
    h.take_effects();

    h.command(Command::GoBack, Target::Active);
    assert!(!h.enabled(Command::GoBack, Target::Active));
    h.command(Command::GoBack, Target::Active);
    assert_eq!(
        h.take_effects().count(tab, Slot::ViewState),
        1,
        "the second press is ignored"
    );
    assert!(
        h.enabled(Command::GoUp, Target::Active),
        "another command is free"
    );
    h.serve(vec![]);
    assert!(h.enabled(Command::GoBack, Target::Active), "the open ended");

    h.command(Command::Refresh, Target::Active);
    assert!(!h.enabled(Command::Refresh, Target::Active));
    h.command(Command::GoUp, Target::Active);
    assert!(
        h.enabled(Command::Refresh, Target::Active),
        "replaced by a later open"
    );
    assert!(!h.enabled(Command::GoUp, Target::Active));
    let en = h.answer_view(None);
    h.reply(en, Reply::End(Err(Failure::Other("gone".into()))));
    assert!(
        h.enabled(Command::GoUp, Target::Active),
        "a failed open ended too"
    );
}

/// 03 §25: sort, group and view changes wait on the save of the folder's view.
#[test]
fn s03_25_view_commands_wait_for_their_save() {
    let mut h = Harness::new();
    h.hold_saves();
    h.open("C:\\a", vec![file("a", 1), file("b", 2)]);
    h.take_effects();
    let commands = [
        Command::SortBy(SortKey::Size),
        Command::GroupBy(Some(SortKey::Type)),
        Command::ViewAs(ViewMode::Tiles),
    ];
    for cmd in commands {
        h.command(cmd, Target::Active);
        let fx = h.take_effects();
        let save = fx
            .key_of(|j| matches!(j, Job::SaveFolderView(..)))
            .expect("saved");
        assert!(!h.enabled(cmd, Target::Active), "{cmd:?}");
        h.command(cmd, Target::Active);
        assert_eq!(
            h.take_effects()
                .key_of(|j| matches!(j, Job::SaveFolderView(..))),
            None,
            "{cmd:?}: not taken while its save is out"
        );
        h.reply(save, Reply::End(Err(Failure::Other("disk".into()))));
        assert!(h.enabled(cmd, Target::Active), "{cmd:?}");
        assert_eq!(h.status(), "항목 2개", "a failed save is not shown");
        h.settle();
    }
}

/// 06 §12.4: the first list change after the folder changed is timed, for the tab the
/// process started with, and written down only when it brought items.
#[test]
fn s06_12_4_first_item() {
    let lines = |h: &mut Harness| -> Vec<String> {
        let fx = h.take_effects();
        let logged = fx.jobs().into_iter().filter_map(|(_, j)| match j {
            Job::PerfRecord(line) => Some(line.clone()),
            _ => None,
        });
        logged.collect()
    };
    let mut h = Harness::new();
    let tab = h.active_tab();
    h.input(Input::AddressSubmit {
        tab,
        text: "C:\\a".into(),
    });
    let en = h.answer_view(None);
    h.advance_ms(400);
    h.list(en, vec![file("a", 1), file("b", 1)]);
    h.settle();
    assert_eq!(
        lines(&mut h),
        ["2026-01-01T00:00:00+00:00\tFirstItem\t400\t150\tover\r\n"]
    );

    h.open("C:\\b", vec![file("x", 1)]);
    assert_eq!(
        lines(&mut h),
        ["2026-01-01T00:00:00+00:00\tFirstItem\t0\t150\tok\r\n"]
    );

    // Not a change of folder: a refresh and a watch update are not timed.
    h.command(Command::Refresh, Target::Active);
    h.serve(vec![file("x", 1), file("y", 1)]);
    assert!(lines(&mut h).is_empty());

    // An empty folder and a failed open leave nothing, even when items come later.
    h.open("C:\\empty", vec![]);
    h.change(
        vec![flexdir_core::item::FolderChange::Added("late".into())],
        vec![file("late", 1)],
    );
    assert!(lines(&mut h).is_empty());

    // Another tab is not timed.
    h.command(Command::NewTab, Target::Active);
    h.finish_switch(vec![file("x", 1)]);
    h.open("C:\\c", vec![file("x", 1)]);
    assert!(lines(&mut h).is_empty());
}
