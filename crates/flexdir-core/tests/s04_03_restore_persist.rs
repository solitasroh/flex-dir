//! Spec 04 §3-§5: restore at the start, what a save holds and when it is written, and what
//! happens each time the window shows. Spec 06 §4-§5: the activation and its arguments.
use flexdir_core::command::Command;
use flexdir_core::effect::{Effect, Failure, Job, Reply, Slot, UiAction};
use flexdir_core::msg::{Axis, Input, Life, Target};
use flexdir_core::persist::{
    GlobalViewState, PaneRecord, TabRecord, WindowPlacement, DEFAULT_COLUMNS,
};
use flexdir_core::settings::{Settings, StartMode};
use flexdir_core::state::TabId;
use flexdir_core::testing::{file, loc, Effects, Harness};

const PROFILE: &str = "C:\\Users\\me";

fn tab(path: &str) -> TabRecord {
    TabRecord {
        folder: loc(path),
        pinned: false,
        title: None,
    }
}

fn pane(tabs: &[&str], active: usize) -> PaneRecord {
    PaneRecord {
        tabs: tabs.iter().map(|t| tab(t)).collect(),
        active,
        columns: DEFAULT_COLUMNS,
    }
}

fn remembered(panes: Vec<PaneRecord>, count: u8) -> GlobalViewState {
    GlobalViewState {
        panes: Some(panes),
        pane_count: count,
        ..GlobalViewState::default()
    }
}

/// Folders whose view state was asked for, in order: one per open that started.
fn opens(fx: &Effects) -> Vec<String> {
    let folders = fx.jobs().into_iter().filter_map(|(_, job)| match job {
        Job::LoadFolderView(at) => Some(at.display().to_display()),
        _ => None,
    });
    folders.collect()
}

fn shown_tab(h: &Harness, pane: usize) -> TabId {
    let view = h.view();
    let tabs = &view.panes[pane].tabs;
    tabs.iter().find(|t| t.active).expect("an active tab").id
}

/// §3.1: a process that was only assembled touches no storage.
#[test]
fn s04_3_1_assembly_opens_nothing() {
    let mut h = Harness::new();
    assert!(h.take_effects().is_empty());
    let view = h.view();
    assert_eq!(
        (view.split, view.panes.len(), view.panes[0].tabs.len()),
        (1, 1, 1)
    );
}

/// §3.4: which folder a restored pane's active tab opens.
#[test]
fn s04_3_4_start_folder_rules() {
    // (remembered folder, start mode, fixed folder, folder opened)
    #[rustfmt::skip]
    const CASES: &[(Option<&str>, StartMode, Option<&str>, &str)] = &[
        (Some("C:\\Last"), StartMode::Fixed,      Some("D:\\Fixed"), "C:\\Last"),
        (Some("C:\\Last"), StartMode::LastFolder, None,              "C:\\Last"),
        (None,             StartMode::Fixed,      Some("D:\\Fixed"), "D:\\Fixed"),
        (None,             StartMode::LastFolder, None,              PROFILE),
        (None,             StartMode::LastFolder, Some("D:\\Fixed"), PROFILE),
        // A fixed mode with no folder set falls back like the other mode (01 §14.2).
        (None,             StartMode::Fixed,      None,              PROFILE),
    ];
    for &(last, mode, fixed, opened) in CASES {
        let settings = Settings {
            start_mode: mode,
            start_folder: fixed.map(loc),
            ..Settings::default()
        };
        let saved = last.map(|at| remembered(vec![pane(&[at], 0)], 1));
        let mut h = Harness::restored(saved, settings);
        assert_eq!(
            opens(&h.take_effects()),
            [opened],
            "{last:?} {mode:?} {fixed:?}"
        );
    }
}

/// §3.3: every remembered tab stands, with pin and title; only the active one opens, and
/// the saved active index is cut to the tabs there are.
#[test]
fn s04_3_3_tabs_are_restored_and_only_the_active_one_opens() {
    let mut record = pane(&["C:\\A", "C:\\B", "C:\\C"], 1);
    record.tabs[0].pinned = true;
    record.tabs[2].title = Some("Mine".into());
    let mut h = Harness::restored(Some(remembered(vec![record], 1)), Settings::default());
    assert_eq!(opens(&h.take_effects()), ["C:\\B"]);
    h.answer_view(None);
    let chips = h.view().panes[0].tabs.clone();
    let shown: Vec<(&str, bool, bool)> = chips
        .iter()
        .map(|t| (t.title.as_str(), t.pinned, t.active))
        .collect();
    // Drawing order: the pinned tab first.
    assert_eq!(
        shown,
        [
            ("A", true, false),
            ("B", false, true),
            ("Mine", false, false)
        ]
    );
    assert_eq!(
        chips[1].id,
        TabId(2),
        "the tab the process started with is the active one"
    );

    let mut h = Harness::restored(
        Some(remembered(vec![pane(&["C:\\A", "C:\\B"], 9)], 1)),
        Settings::default(),
    );
    assert_eq!(
        opens(&h.take_effects()),
        ["C:\\B"],
        "active index 9 of 2 is the last"
    );

    // No folder at all and no profile to fall back on: an empty pane, not an error.
    let mut h = Harness::new();
    h.life(Life::Activate { args: Vec::new() });
    h.answer_startup(None, Settings::default());
    assert!(opens(&h.take_effects()).is_empty());
}

/// §3.2-7, §3.3: a pane restored folded holds its folder and opens it when it is unfolded;
/// a pane beyond what was remembered opens the start folder.
#[test]
fn s04_3_2_folded_and_extra_panes() {
    let saved = remembered(vec![pane(&["C:\\Docs"], 0), pane(&["C:\\Pics"], 0)], 1);
    let mut h = Harness::restored(Some(saved), Settings::default());
    assert_eq!(
        opens(&h.take_effects()),
        ["C:\\Docs"],
        "the folded pane opens nothing"
    );
    h.command(Command::SetSplit(2), Target::Active);
    assert_eq!(opens(&h.take_effects()), ["C:\\Pics"]);

    let saved = remembered(vec![pane(&["C:\\Docs"], 0)], 2);
    let mut h = Harness::restored(Some(saved), Settings::default());
    assert_eq!(opens(&h.take_effects()), ["C:\\Docs", PROFILE]);
    assert_eq!(h.view().split, 2);
}

/// §3.2-4, -6, -7: ratios, tree and column widths come back cut to their ranges.
#[test]
fn s04_3_2_ratios_tree_and_columns_are_clamped() {
    let mut record = pane(&["C:\\A"], 0);
    record.columns = [10.0, 90.0, 5_000.0, 140.0];
    let saved = GlobalViewState {
        splitter_ratio: 0.05,
        row_ratio: 0.7,
        tree_visible: false,
        tree_width: 900.0,
        ..remembered(vec![record], 1)
    };
    let mut h = Harness::restored(Some(saved), Settings::default());
    let view = h.view();
    assert_eq!((view.col_ratio, view.row_ratio), (0.15, 0.7));
    assert_eq!(view.side, None, "the tree stays hidden");
    assert_eq!(view.panes[0].columns, Some([48.0, 90.0, 800.0, 140.0]));
    h.command(Command::ToggleTree, Target::Active);
    assert_eq!(h.view().side_columns, (480.0, 6.0));
}

/// §3.2-2: the settings stand before any folder opens, so the first listing already uses
/// the hidden policy; a state file that cannot be read is no state.
#[test]
fn s04_3_2_settings_stand_before_the_first_listing() {
    let settings = Settings {
        show_hidden: true,
        ..Settings::default()
    };
    let mut h = Harness::restored(None, settings);
    let asked = h.take_effects();
    assert_eq!(opens(&asked), [PROFILE]);
    let en = h.answer_view(None);
    let fx = h.take_effects();
    let listing = fx.jobs().into_iter().find(|(key, _)| *key == en);
    assert!(
        matches!(listing, Some((_, Job::Enumerate { prep, .. })) if prep.show_hidden),
        "the listing is asked with the restored policy"
    );
}

/// §3.2-8, 06 §2.3, §5: the window is asked for when the layout stands, before any folder
/// has listed; the use is written down first; a folder argument opens last and so wins.
#[test]
fn s06_5_activation_order_and_the_folder_argument() {
    let mut h = Harness::new();
    h.profile_folder = Some(loc(PROFILE));
    h.life(Life::Activate {
        args: vec![
            "--new-window".into(),
            "C:\\Temp".into(),
            "D:\\Second".into(),
        ],
    });
    // A second run asks for the window while the restore is still reading.
    h.life(Life::Activate { args: Vec::new() });
    let shows = h.effects().iter().any(|e| matches!(e, Effect::Ui(_)));
    assert!(!shows, "nothing shows before the layout stands");
    h.answer_startup(
        Some(remembered(vec![pane(&["C:\\Last"], 0)], 1)),
        Settings::default(),
    );

    let fx = h.take_effects();
    assert_eq!(
        opens(&fx),
        ["C:\\Last", "C:\\Temp"],
        "the argument opens after the restore"
    );
    let order: Vec<&str> = fx
        .0
        .iter()
        .filter_map(|e| match e {
            Effect::Io(r) if matches!(r.job, Job::UsageRecord) => Some("use"),
            Effect::Ui(UiAction::PresentWindow) => Some("window"),
            Effect::Io(r) if matches!(&r.job, Job::LoadFolderView(l) if *l == loc("C:\\Temp")) => {
                Some("folder")
            }
            _ => None,
        })
        .collect();
    assert_eq!(order, ["use", "window", "folder", "use", "window"]);
    assert!(
        h.names().is_empty(),
        "the window was asked for before anything listed"
    );
    h.serve(vec![file("a", 1)]);
    assert_eq!(h.view().panes[0].tabs[0].title, "Temp");
}

/// 06 §4: only the first argument that is an absolute path counts; the rest mean nothing.
#[test]
fn s06_4_arguments() {
    #[rustfmt::skip]
    const CASES: &[(&[&str], Option<&str>)] = &[
        (&[],                             None),
        (&["C:\\Temp"],                   Some("C:\\Temp")),
        (&["--이건경로가아니다"],           None),
        (&["--new-window", "C:\\Temp"],   Some("C:\\Temp")),
        // Relative forms are refused, never resolved against a current directory.
        (&["docs", "C:", "C:docs"],       None),
        (&["\\\\server\\share\\x"],       Some("\\\\server\\share\\x")),
        (&["C:/Temp/sub"],                Some("C:\\Temp\\sub")),
    ];
    for &(args, opened) in CASES {
        let mut h = Harness::restored(None, Settings::default());
        h.take_effects();
        h.life(Life::Activate {
            args: args.iter().map(|a| a.to_string()).collect(),
        });
        let fx = h.take_effects();
        assert_eq!(opens(&fx).first().map(String::as_str), opened, "{args:?}");
        let used = fx
            .jobs()
            .iter()
            .filter(|(_, j)| matches!(j, Job::UsageRecord))
            .count();
        assert_eq!(used, 1, "{args:?}: a use is a use whatever opens");
        assert!(matches!(fx.ui()[..], [UiAction::PresentWindow]), "{args:?}");
    }
}

/// 06 §5: the folder opens in the active pane's active tab, wherever the user was working.
#[test]
fn s06_5_the_argument_opens_in_the_active_pane() {
    let saved = remembered(vec![pane(&["C:\\L"], 0), pane(&["C:\\R"], 0)], 2);
    let mut h = Harness::restored(Some(saved), Settings::default());
    let right = shown_tab(&h, 1);
    h.command(Command::ActivateTab, Target::Tab(right));
    h.take_effects();
    h.command(Command::OpenWindow, Target::Active);
    assert!(matches!(
        h.take_effects().ui()[..],
        [UiAction::PresentWindow]
    ));
    h.life(Life::Activate {
        args: vec!["C:\\Temp".into()],
    });
    let fx = h.take_effects();
    assert!(
        matches!(fx.job(right, Slot::ViewState), Job::LoadFolderView(l) if *l == loc("C:\\Temp"))
    );
}

/// §4.1: what a save holds.
#[test]
fn s04_4_1_the_saved_shape() {
    // Nothing opened, two panes, ratio 0.4, a maximized window.
    let mut h = Harness::new();
    h.command(Command::SetSplit(2), Target::Active);
    h.input(Input::SplitterDragEnd {
        axis: Axis::Columns,
        before: 40.0,
        after: 60.0,
    });
    h.input(Input::WindowPlacement {
        x: 0.0,
        y: 0.0,
        w: 1280.0,
        h: 800.0,
        maximized: true,
        minimized: false,
    });
    let window = WindowPlacement {
        x: 0.0,
        y: 0.0,
        w: 1280.0,
        h: 800.0,
        maximized: true,
    };
    let expected = GlobalViewState {
        splitter_ratio: 0.4,
        window: Some(window),
        panes: None,
        pane_count: 2,
        row_ratio: 0.5,
        tree_visible: true,
        tree_width: 220.0,
    };
    let saved = h.saved();
    assert!((saved.splitter_ratio - 0.4).abs() < 1e-6);
    assert_eq!(
        GlobalViewState {
            splitter_ratio: 0.4,
            ..saved
        },
        expected
    );

    // A folded pane is saved too.
    let mut h = Harness::new();
    h.open("C:\\Docs", vec![]);
    h.command(Command::SetSplit(2), Target::Active);
    let second = shown_tab(&h, 1);
    h.command(Command::ActivateTab, Target::Tab(second));
    h.serve(vec![]);
    h.open("C:\\Pics", vec![]);
    h.command(Command::SetSplit(1), Target::Active);
    let saved = h.saved();
    let panes = saved.panes.expect("two panes with folders");
    assert_eq!((saved.pane_count, panes.len()), (1, 2));
    assert_eq!(panes[1].tabs[0].folder, loc("C:\\Pics"));
}

/// §4.1: a tab without a folder is left out and the active index counts among the rest; a
/// pane with nothing to hold is skipped, which moves the panes after it forward.
#[test]
fn s04_4_1_tabs_and_panes_without_a_folder_are_left_out() {
    let mut h = Harness::new();
    h.command(Command::NewTab, Target::Active);
    h.finish_switch(vec![]);
    h.open("C:\\A", vec![]);
    let panes = h.saved().panes.expect("one tab has a folder");
    assert_eq!(panes[0].tabs, [tab("C:\\A")]);
    assert_eq!(panes[0].active, 0);

    let mut h = Harness::new();
    h.command(Command::SetSplit(2), Target::Active);
    let second = shown_tab(&h, 1);
    h.command(Command::ActivateTab, Target::Tab(second));
    h.open("C:\\Right", vec![]);
    let saved = h.saved();
    let panes = saved.panes.expect("the right pane has a folder");
    assert_eq!(saved.pane_count, 2);
    assert_eq!(panes.len(), 1, "the empty left pane is skipped");
    assert_eq!(panes[0].tabs, [tab("C:\\Right")]);
}

fn save_key(h: &mut Harness) -> Option<flexdir_core::effect::CancelKey> {
    h.take_effects().key_of(|j| matches!(j, Job::SaveGlobal(_)))
}

/// §4.2: the file is touched only when the state differs from the last one written, and a
/// state counts as written only when the write succeeded.
#[test]
fn s04_4_2_persist_if_changed() {
    let mut h = Harness::new();
    h.open("C:\\A", vec![]);
    h.take_effects();

    h.life(Life::WindowDeactivated);
    let first = save_key(&mut h).expect("never saved: it writes");
    h.reply(first, Reply::End(Err(Failure::Other("disk".into()))));
    h.life(Life::WindowDeactivated);
    let again = save_key(&mut h).expect("the failed save is tried again");
    h.reply(again, Reply::End(Ok(())));

    h.life(Life::WindowDeactivated);
    assert_eq!(save_key(&mut h), None, "nothing changed since the write");

    h.input(Input::SplitterDragEnd {
        axis: Axis::Columns,
        before: 30.0,
        after: 70.0,
    });
    h.life(Life::WindowDeactivated);
    let changed = save_key(&mut h).expect("the ratio changed");
    h.reply(changed, Reply::End(Ok(())));
    h.life(Life::WindowDeactivated);
    assert_eq!(save_key(&mut h), None);
}

/// §4.3, 06 §6.1-§6.2, §10: when a save is asked for. Closing hides and always saves; a
/// move or resize only records; quitting saves, then ends the loop.
#[test]
fn s04_4_3_when_the_state_is_saved() {
    let mut h = Harness::new();
    h.open("C:\\A", vec![]);
    h.life(Life::WindowDeactivated);
    let key = save_key(&mut h).expect("the first save");
    h.reply(key, Reply::End(Ok(())));

    h.input(Input::WindowPlacement {
        x: 10.0,
        y: 20.0,
        w: 900.0,
        h: 600.0,
        maximized: false,
        minimized: false,
    });
    assert!(h.take_effects().is_empty(), "a move only records");

    // (what happens, saved, the window action asked for)
    type Event = fn(&mut Harness);
    let closes: [(Event, &str); 4] = [
        (|h| h.life(Life::CloseRequested), "hide"),
        (|h| h.command(Command::CloseWindow, Target::Active), "hide"),
        (|h| h.life(Life::SessionEnding), "none"),
        (|h| h.command(Command::Quit, Target::Active), "quit"),
    ];
    for (event, action) in closes {
        event(&mut h);
        let fx = h.take_effects();
        let save = fx.key_of(|j| matches!(j, Job::SaveGlobal(_)));
        let asked = match fx.ui()[..] {
            [UiAction::HideWindow] => "hide",
            [UiAction::QuitEventLoop] => "quit",
            [] => "none",
            _ => "other",
        };
        assert_eq!(asked, action);
        h.reply(
            save.expect("saved though nothing changed"),
            Reply::End(Ok(())),
        );
    }
}

type Reported = (f32, f32, f32, f32, bool, bool);
type Recorded = (f64, f64, f64, f64, bool);

/// 06 §6.3: what the window reports becomes the placement; a minimized window and a window
/// without a size keep the placement there was.
#[test]
fn s06_6_3_recording_the_placement() {
    // (x, y, w, h, maximized, minimized) -> recorded (x, y, w, h, maximized), `None` = kept
    #[rustfmt::skip]
    const CASES: &[(Reported, Option<Recorded>)] = &[
        ((10.0, 20.0, 900.0, 600.0, false, false), Some((10.0, 20.0, 900.0, 600.0, false))),
        ((10.0, 20.0, 900.0, 600.0, true,  false), Some((10.0, 20.0, 900.0, 600.0, true))),
        ((0.0,  0.0,  160.0, 28.0,  false, true),  None),
        ((0.0,  0.0,  0.0,   0.0,   false, false), None),
        ((5.0,  5.0,  -1.0,  600.0, false, false), None),
    ];
    let before = WindowPlacement {
        x: 1.0,
        y: 2.0,
        w: 800.0,
        h: 500.0,
        maximized: false,
    };
    for &((x, y, w, hh, maximized, minimized), recorded) in CASES {
        let mut h = Harness::new();
        h.input(Input::WindowPlacement {
            x: 1.0,
            y: 2.0,
            w: 800.0,
            h: 500.0,
            maximized: false,
            minimized: false,
        });
        h.input(Input::WindowPlacement {
            x,
            y,
            w,
            h: hh,
            maximized,
            minimized,
        });
        let expected = recorded.map_or(before.clone(), |(x, y, w, h, maximized)| WindowPlacement {
            x,
            y,
            w,
            h,
            maximized,
        });
        assert_eq!(h.saved().window, Some(expected), "{x} {y} {w} {hh}");
        assert_eq!(h.view().maximized, recorded.is_some_and(|r| r.4));
    }
}

/// 06 §6.4: a saved placement is handed to the window when the restore reads it; none saved
/// leaves the window where the OS put it.
#[test]
fn s06_6_4_the_saved_placement_is_applied_at_restore() {
    let window = WindowPlacement {
        x: 30.0,
        y: 40.0,
        w: 1000.0,
        h: 700.0,
        maximized: true,
    };
    let saved = GlobalViewState {
        window: Some(window.clone()),
        ..GlobalViewState::default()
    };
    let mut h = Harness::restored(Some(saved), Settings::default());
    let fx = h.take_effects();
    let ui: Vec<&str> = fx
        .ui()
        .iter()
        .map(|a| match a {
            UiAction::ApplyPlacement => "place",
            UiAction::PresentWindow => "show",
            _ => "other",
        })
        .collect();
    assert_eq!(
        ui,
        ["place", "show"],
        "placed before it shows, so it does not jump"
    );
    assert_eq!(
        h.view().placement,
        Some(window.clone()),
        "what the screen applies"
    );
    assert_eq!(h.saved().window, Some(window));

    let mut h = Harness::restored(None, Settings::default());
    assert!(matches!(
        h.take_effects().ui()[..],
        [UiAction::PresentWindow]
    ));
}

/// §5: every time the window shows, every tab of every pane looks for its tools again,
/// folded panes and background tabs included. An activation that only returns does not.
#[test]
fn s04_5_tools_are_looked_for_each_time_the_window_shows() {
    let saved = remembered(vec![pane(&["C:\\A", "C:\\B"], 0), pane(&["C:\\C"], 0)], 1);
    let mut h = Harness::restored(Some(saved), Settings::default());
    h.take_effects();
    let detections = |h: &mut Harness| {
        let fx = h.take_effects();
        fx.jobs()
            .iter()
            .filter(|(_, j)| matches!(j, Job::DetectTools { .. }))
            .count()
    };
    h.life(Life::WindowShown);
    assert_eq!(detections(&mut h), 3);
    h.life(Life::WindowShown);
    assert_eq!(detections(&mut h), 3, "asked again, nothing is cached");
    h.life(Life::Activate { args: Vec::new() });
    assert_eq!(detections(&mut h), 0);
}
