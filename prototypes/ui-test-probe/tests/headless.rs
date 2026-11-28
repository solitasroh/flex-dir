use std::rc::Rc;
use std::time::Duration;

use i_slint_backend_testing::{ElementHandle, ElementRoot, TestingBackend, TestingBackendOptions};
use slint::platform::{Key, PointerEventButton, WindowEvent};
use slint::{ComponentHandle, LogicalSize, SharedString};
use ui_test_probe::{wire, Main, Probe};

fn tick() {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
}

fn setup() -> (Main, Rc<Probe>) {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions {
        mock_time: true,
        threading: false,
        renderer_name: Some("software".into()),
    })))
    .unwrap();
    let ui = Main::new().unwrap();
    let p = wire(&ui);
    ui.window().set_size(LogicalSize::new(900.0, 640.0));
    ui.show().unwrap();
    tick();
    tick();
    (ui, p)
}

fn by_id(ui: &Main, id: &str) -> ElementHandle {
    let id = id.to_string();
    ui.root_element()
        .query_descendants()
        .match_predicate(move |e| e.accessible_id().as_deref() == Some(id.as_str()))
        .find_first()
        .unwrap_or_else(|| panic!("no element with accessible-id"))
}

fn text_of(e: &SharedString) -> String {
    e.to_string()
}

fn send(ui: &Main, text: SharedString, pressed: bool) {
    let ev = if pressed { WindowEvent::KeyPressed { text } } else { WindowEvent::KeyReleased { text } };
    ui.window().dispatch_event(ev);
}

fn chord(ui: &Main, mods: &[Key], key: SharedString) {
    for m in mods {
        send(ui, (*m).into(), true);
    }
    send(ui, key.clone(), true);
    send(ui, key, false);
    for m in mods.iter().rev() {
        send(ui, (*m).into(), false);
    }
    tick();
}

fn type_str(ui: &Main, s: &str) {
    for c in s.chars() {
        chord(ui, &[], c.to_string().into());
    }
}

fn click(e: &ElementHandle) {
    e.mock_single_click(PointerEventButton::Left);
    tick();
}

fn focus_addr(ui: &Main) {
    click(&by_id(ui, "addr"));
    assert_eq!(ui.get_zone(), "주소칸");
}

#[test]
fn m1_find_elements_by_id_label_and_qualified_id() {
    let (ui, _p) = setup();
    let addr = ElementHandle::find_by_element_id(&ui, "Main::addr").next().expect("qualified id needs SLINT_EMIT_DEBUG_INFO");
    assert_eq!(addr.accessible_value().map(|v| text_of(&v)), Some("C:/Users".into()));
    assert_eq!(by_id(&ui, "addr").accessible_value().unwrap(), "C:/Users");
    let icons: Vec<_> = ElementHandle::find_by_accessible_label(&ui, "큰 아이콘").collect();
    assert_eq!(icons.len(), 1);
    assert_eq!(by_id(&ui, "row-3").accessible_label().unwrap(), "파일 3.txt");
    assert_eq!(by_id(&ui, "status").accessible_label().unwrap().starts_with("상태:"), true);
}

#[test]
fn m1_click_and_accessible_default_action() {
    let (ui, _p) = setup();
    click(&by_id(&ui, "mode-icons"));
    assert_eq!(ui.get_mode(), 1);
    by_id(&ui, "mode-details").invoke_accessible_default_action();
    tick();
    assert_eq!(ui.get_mode(), 0);
    click(&by_id(&ui, "row-2"));
    assert_eq!(ui.get_selected(), 2);
    assert_eq!(ui.get_zone(), "목록");
    assert_eq!(by_id(&ui, "row-2").accessible_item_selected(), Some(true));
}

#[test]
fn m1_double_click_opens_rename_and_esc_cancels() {
    let (ui, p) = setup();
    let row = by_id(&ui, "row-3");
    row.mock_single_click(PointerEventButton::Left);
    row.mock_single_click(PointerEventButton::Left);
    tick();
    assert_eq!(ui.get_rename_row(), 3);
    let ren = by_id(&ui, "rename");
    assert_eq!(ren.accessible_value().unwrap(), "파일 3.txt");
    chord(&ui, &[], "x".into());
    assert_eq!(ren.accessible_value().unwrap(), "x", "init => focus + select-all took effect");
    chord(&ui, &[], Key::Return.into());
    assert!(p.log.borrow().iter().any(|l| l == "(이름편집 accepted: x)"), "{:?}", p.log.borrow());
    assert_eq!(ui.get_rename_row(), -1);
    assert!(!ren.is_valid());
    assert_eq!(ui.get_zone(), "목록");
}

#[test]
fn m1_finding_changed_has_focus_skips_focus_taken_in_init() {
    let (ui, p) = setup();
    let row = by_id(&ui, "row-4");
    row.mock_single_click(PointerEventButton::Left);
    row.mock_single_click(PointerEventButton::Left);
    tick();
    tick();
    assert_eq!(ui.get_rename_row(), 4);
    assert_eq!(ui.get_rename_focused(), false, "changed has-focus did not fire for focus set inside init");
    assert_eq!(ui.get_zone(), "기타");
    chord(&ui, &[], Key::Escape.into());
    assert!(p.last().contains("[기타]") && p.last().contains("Esc (할 일 없음)"), "{}", p.last());
    assert_eq!(ui.get_rename_row(), 4, "Esc did not cancel because zone was wrong");
}

#[test]
fn m1_key_flow_matches_probe2_observation() {
    let (ui, p) = setup();
    let up: [(&str, &[Key], SharedString); 4] = [
        ("Ctrl+L", &[Key::Control], "l".into()),
        ("Ctrl+W", &[Key::Control], "w".into()),
        ("F6", &[], Key::F6.into()),
        ("Tab", &[], Key::Tab.into()),
    ];
    let eaten: [(&str, &[Key], SharedString); 9] = [
        ("Delete", &[], Key::Delete.into()),
        ("Backspace", &[], Key::Backspace.into()),
        ("Ctrl+A", &[Key::Control], "a".into()),
        ("Ctrl+C", &[Key::Control], "c".into()),
        ("Left", &[], Key::LeftArrow.into()),
        ("Right", &[], Key::RightArrow.into()),
        ("Home", &[], Key::Home.into()),
        ("End", &[], Key::End.into()),
        ("Up", &[], Key::UpArrow.into()),
    ];
    let mut report = Vec::new();
    for (name, mods, key) in up.iter() {
        focus_addr(&ui);
        let before = p.log.borrow().len();
        chord(&ui, mods, key.clone());
        let line = p.log.borrow()[before].clone();
        report.push(format!("{name}: {line}"));
        assert!(line.starts_with("[주소칸]") && line.contains("창 capture") && line.contains("창 key-pressed"), "{name} should reach window: {line}");
    }
    for (name, mods, key) in eaten.iter() {
        focus_addr(&ui);
        let before = p.log.borrow().len();
        chord(&ui, mods, key.clone());
        let lines: Vec<String> = p.log.borrow()[before..].to_vec();
        let key_line = lines.iter().find(|l| l.starts_with("[주소칸]")).cloned().unwrap_or_default();
        report.push(format!("{name}: {}", lines.join(" / ")));
        assert!(key_line.contains("창 capture") && !key_line.contains("key-pressed"), "{name} should be eaten by LineEdit: {key_line}");
    }
    focus_addr(&ui);
    chord(&ui, &[Key::Control], "l".into());
    assert_eq!(ui.get_zone(), "주소칸");
    chord(&ui, &[], Key::Tab.into());
    assert_eq!(ui.get_zone(), "목록", "Tab in address moves focus to list");
    chord(&ui, &[Key::Control, Key::Shift], "!".into());
    assert!(p.last().contains("보기 모드 바꾸기"), "{}", p.last());
    println!("{}", report.join("\n"));
}

#[test]
fn m1_type_text_into_lineedit_and_read_back() {
    let (ui, p) = setup();
    focus_addr(&ui);
    chord(&ui, &[Key::Control], "a".into());
    type_str(&ui, "D:/x");
    let addr = by_id(&ui, "addr");
    assert_eq!(addr.accessible_value().unwrap(), "D:/x");
    assert!(p.log.borrow().iter().any(|l| l == "(주소칸 edited: D:/x)"));
    chord(&ui, &[], Key::Return.into());
    assert!(p.log.borrow().iter().any(|l| l == "(주소칸 accepted: D:/x)"), "{:?}", p.log.borrow());
    addr.set_accessible_value("E:/y");
    tick();
    assert_eq!(addr.accessible_value().unwrap(), "E:/y");
    assert!(p.log.borrow().iter().any(|l| l == "(주소칸 edited: E:/y)"));
}

#[test]
fn m1_typing_search_gets_hangul_text_event() {
    let (ui, p) = setup();
    click(&by_id(&ui, "row-0"));
    chord(&ui, &[], "가".into());
    assert!(p.last().contains("타이핑 검색 '가'"), "{}", p.last());
}

#[test]
fn m1_scroll_drives_core_virtualization() {
    let (ui, p) = setup();
    let first = p.a.borrow().clone();
    assert_eq!(first.range.0, 0);
    assert!(first.cap > 10 && first.cap < 60, "{first:?}");
    assert!(ElementHandle::find_by_accessible_label(&ui, "파일 000005.txt").next().is_some());
    let items = ui.root_element().query_descendants().match_id("Main::sv").find_first().expect("sv");
    for _ in 0..20 {
        items.scroll(0.0, -120.0);
        tick();
    }
    let after = p.a.borrow().clone();
    assert!(after.top > 1000.0, "{after:?}");
    assert!(after.range.0 > 40, "{after:?}");
    assert!(after.updates > first.updates);
    let label = format!("파일 {:06}.txt", after.range.0 + 2);
    assert!(ElementHandle::find_by_accessible_label(&ui, &label).next().is_some(), "{label}");
    assert!(ElementHandle::find_by_accessible_label(&ui, "파일 000005.txt").next().is_none());
    click(&by_id(&ui, "mode-icons"));
    let icons = p.a.borrow().clone();
    assert!(icons.cols > 1, "{icons:?}");
    println!("before {first:?}\nafter {:?} {:?}\nicons {:?} {:?}", after.range, after.top, icons.range, icons.cols);
}

#[test]
fn m1_snapshot_pixels_of_selected_row_and_focus_border() {
    let (ui, _p) = setup();
    let row = by_id(&ui, "row-2");
    click(&row);
    let shot = ui.window().take_snapshot().expect("software renderer snapshot");
    let w = shot.width() as usize;
    let px = |x: f32, y: f32| {
        let p = shot.as_slice()[y as usize * w + x as usize];
        (p.r, p.g, p.b)
    };
    let pos = row.absolute_position();
    let size = row.size();
    assert_eq!((shot.width(), shot.height()), (900, 640));
    assert_eq!(px(pos.x + size.width - 6.0, pos.y + size.height / 2.0), (0xff, 0x80, 0x00));
    let other = by_id(&ui, "row-1").absolute_position();
    assert_eq!(px(other.x + size.width - 6.0, other.y + 12.0), (0xf0, 0xf0, 0xf0));
    let lx = ui.get_list_x();
    let ly = ui.get_list_y();
    assert_eq!(px(lx + 0.5, ly + 100.0), (0x3a, 0x7b, 0xd5));
    let path = std::env::temp_dir().join(format!("ui-test-probe-{}.ppm", std::process::id()));
    let mut bytes = format!("P6 {} {} 255\n", shot.width(), shot.height()).into_bytes();
    for p in shot.as_slice() {
        bytes.extend_from_slice(&[p.r, p.g, p.b]);
    }
    std::fs::write(&path, &bytes).unwrap();
    assert!(std::fs::metadata(&path).unwrap().len() > 900 * 640 * 3);
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn m1_close_request_hides_instead_of_quitting() {
    let (ui, p) = setup();
    ui.window().dispatch_event(WindowEvent::CloseRequested);
    tick();
    assert_eq!(p.closes.get(), 1);
    assert!(!ui.window().is_visible());
}

mod init_focus {
    slint::slint! {
        #[edition = "1.19"]
        import { LineEdit } from "std-widgets.slint";
        export component F inherits Window {
            in-out property <bool> open: false;
            in-out property <bool> by-changed: false;
            in-out property <bool> by-init: false;
            fs := FocusScope {
                if root.open: LineEdit {
                    init => { self.focus(); root.by-init = self.has-focus; }
                    changed has-focus => { root.by-changed = self.has-focus; }
                }
            }
            public function blur() { fs.focus(); }
        }
    }
}

#[test]
fn m1_finding_flag_set_inside_init_tracks_focus_taken_in_init() {
    slint::platform::set_platform(Box::new(TestingBackend::new(TestingBackendOptions { mock_time: true, threading: false, renderer_name: None }))).unwrap();
    let f = init_focus::F::new().unwrap();
    f.window().set_size(LogicalSize::new(300.0, 100.0));
    f.show().unwrap();
    tick();
    f.set_open(true);
    tick();
    tick();
    assert_eq!(f.get_by_changed(), false, "changed has-focus misses focus taken in init");
    assert_eq!(f.get_by_init(), true, "reading has-focus right after focus() in init works");
    f.invoke_blur();
    tick();
    assert_eq!(f.get_by_changed(), false, "after blur the changed handler fires and reports false");
}
