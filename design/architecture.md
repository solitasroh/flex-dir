# flex-dir Rust 판 구조 — 상태 하나, 작성자 하나, 입출력은 데이터

한 줄 요약: 앱의 모든 상태는 UI 스레드가 가진 `App` 하나이고, 그것을 바꾸는 함수는
`core::update::step(&mut App, Msg, &Env) -> Vec<Effect>` 하나뿐이다. 디스크·shell·네트워크에 닿는 일은
`Effect::Io` 라는 **데이터**로 내보내고, 결과는 다시 `Msg` 로 돌아온다. 낡은 결과를 버리는 판단은 결과가 돌아온
그 한 자리(reducer)에서만 한다. `flexdir-core` 크레이트는 slint 도 windows 도 모르므로 명세의 표 전부가
어느 OS 에서나 `cargo test` 로 돈다.

타입 스케치 전체는 `sketch/` (의존성 없는 크레이트, `cargo check` 통과) 에 있다. 이 문서의 코드 블록은 거기서
요점만 옮긴 것이다.

---

## 1. 사용 예

### 1.1 README — 이 저장소를 처음 여는 사람(사람이든 에이전트든)에게

```
crates/
  flexdir-core/   상태·규칙·저장 형식. slint, windows 의존성 없음. 테스트 대부분이 여기.
  flexdir-win/    Win32/COM/shell 실행기. Job 하나를 받아 Reply 를 낸다. 상태를 갖지 않는다.
  flexdir/        실행 파일(빌드 이름 flexdir.exe, 포장 때 FlexDir.Host.exe). Slint 화면, 메시지 펌프, 실행기 배선.
```

- **동작을 바꾸려면** `flexdir-core/src/update/<영역>.rs` 의 함수 하나를 고친다. 화면·OS 는 건드리지 않는다.
- **새 명령**은 `flexdir-core/src/command.rs` 의 표에 한 줄(라벨·아이콘·활성 조건·단축키·툴바/메뉴 자리)과
  `update/<영역>.rs` 의 처리 한 갈래다. Slint 파일은 고치지 않는다(툴바·메뉴는 표에서 그려진다).
- **새 입출력**(새 shell 호출 등)은 `effect.rs` 의 `Job`/`Reply` 한 쌍 + `flexdir-win` 의 함수 하나 +
  `flexdir/src/exec.rs` 의 배치 표 한 줄이다.
- **화면에 새 값을 보이려면** `core::view` 의 투영 구조체에 필드 하나, `.slint` 에 바인딩 하나.
- 규칙을 시험할 때 가짜 객체(fake)를 만들지 않는다. 테스트가 곧 실행기다 — `Harness` 가 내보낸 `Effect` 를 꺼내
  보고 원하는 `Reply` 를 넣는다.

### 1.2 (a) 폴더를 열어 목록이 점진적으로 차는 흐름

사용자가 주소줄에 `C:\work` 를 치고 Enter. 아래는 `Harness` 로 쓴 시험이지만 실제 실행 흐름과 같은 순서다.

```rust
// crates/flexdir-core/tests/s03_open.rs
#[test]
fn opening_a_folder_fills_progressively() {
    let mut h = Harness::new();                 // App + fixed clock/culture, no Slint, no Windows
    let tab = h.active_tab();
    h.input(Input::AddressEdit { tab, text: "C:\\work".into() });   // typing: nothing opens
    assert!(h.take_effects().is_empty());
    h.input(Input::AddressSubmit { tab, text: "C:\\work".into() }); // Enter (or breadcrumb click)

    // 1) gen bump, previous enumerate/watch cancelled *now*, watch + view-state requested
    let fx = h.take_effects();
    assert!(fx.cancels(tab, Slot::Enumerate));
    let watch = fx.io(tab, Slot::Watch);
    let view = fx.io(tab, Slot::ViewState);

    // 2) view state arrives -> sort applied, status "항목 0개 읽는 중…", enumerate starts
    h.reply(view, Reply::FolderView(None));
    let en = h.take_effects().io(tab, Slot::Enumerate);
    assert_eq!(h.view().status.left, "항목 0개 읽는 중…");

    // 3) executor sends 1, then 256-item batches (rows already built off the UI thread)
    h.reply(en, Reply::Batch(entries("a", 1)));
    assert_eq!(h.view().status.left, "항목 1개 읽는 중…");
    h.reply(en, Reply::Batch(entries("b", 256)));
    h.reply(en, Reply::End(Ok(())));

    // 4) >=2 batches -> one full sort, off the UI thread, applied only if the list did not move
    let sort = h.take_effects().io(tab, Slot::Compute);
    h.run_compute(sort);                        // harness runs pure jobs inline
    assert_eq!(h.view().status.left, "항목 257개");
    assert!(h.take_effects().has(Job::FreeSpace(loc("C:\\work"))));
}
```

실제 실행에서는 3)의 `Reply::Batch` 를 `flexdir-win::source::enumerate` 가 작업 스레드에서 만든다.
`NtQueryDirectoryFile` 로 읽고 → 숨김 정책으로 거르고 → 배치 안에서 정렬하고 → `core::item::format` 으로
크기·날짜 문자열을 만들고 → 유형 이름은 `flexdir-win::shell_info` 의 프로세스 캐시(확장자당 1회)에서 채운다.
UI 스레드는 `Vec<Arc<Entry>>` 를 덧붙이기만 한다.

### 1.3 (b) 선택한 항목을 다른 페인으로 복사 (`Ctrl+Alt+C`)

```rust
// crates/flexdir/src/bridge/input.rs  (Slint -> Msg, no decisions here)
ui.on_key(move |zone, pane, ev| -> bool {
    // The chord is the virtual key the window subclass saw in WM_KEYDOWN, not Slint's text
    // (5.4: Ctrl+Shift+1 arrives as '!'); the text is kept for type-ahead only.
    let (zone, chord, text) = (zone_of(zone), last_virtual_key(), first_char(&ev));
    // Slint needs accept/reject now, but dispatch may only queue (modal loop re-entry),
    // so "handled?" is the pure lookup, answered synchronously before dispatching.
    let handled = command::handles(zone, pane.is_some(), chord, text); // route() hit, or List-zone printable char (type-ahead)
    if handled {
        rt.dispatch(Msg::Input(Input::Key { zone, in_pane: pane_of(pane), chord, text }));
    }
    handled
});

// crates/flexdir-core/src/update/files.rs
pub fn to_other_pane(app: &mut App, cmd: Command, out: &mut Out) {
    let Some(dest) = app.ws.other_pane()                          // MRU rule, spec 04 §2.3
        .and_then(|p| p.active_tab().nav.folder.clone()) else { return }; // current folder only
    let src = app.ws.active_pane().active_tab();
    let moving = cmd == Command::MoveToOther;
    if moving && src.nav.folder.as_ref() == Some(&dest) { return } // a move in place is nothing
    let sources = selected_in_screen_order(src);                  // spec 03 §14 공통
    if sources.is_empty() { return }
    let op = if moving { FileOp::Move { sources, dest } } else { FileOp::Copy { sources, dest } };
    // Its own key; the reply releases the command for the next run (non-reentrant).
    send(app, src.id, Slot::FileOp, Some(cmd), FollowUp::None, Job::FileOp(op), out);
}
```

`FileOp` 는 `flexdir-win::fileops` 가 STA 워커 2개 중 하나에서 `IFileOperation` 으로 실행한다. 진행률·충돌
대화상자는 shell 이 띄운다. 끝나면 `Reply::End(Ok)` 이고 core 는 목록을 고치지 않는다 — 새 항목은 대상 페인의
감시가 들여온다(c). 실패는 `Reply::End(Err(Failure::Location{..}))` → 출발 탭의 상태 문구.

### 1.4 (c) 외부 변경이 선택을 유지한 채 반영되는 흐름

```rust
// crates/flexdir-core/src/update/watch.rs
// A reply of an older generation never gets here: update::io drops it by `key.gen`.
pub fn on_changes(tab: &mut Tab, show_hidden: bool, changes: Vec<FolderChange>, env: &Env, out: &mut Out) {
    // Not active: this watch's own open failed (fail_open stopped it) or it ended. The
    // folder's later state, such as a rejected address's error status, does not matter.
    if !tab.watch.active || tab.watch.reread_due { return }            // an overflow reread covers it
    if tab.nav.phase != OpenPhase::Idle || tab.watch.applying.is_some() {
        tab.watch.held.extend(changes);                                // spec 03 §4.3-1, applied after
        return;
    }
    apply(tab, show_hidden, &changes, env, out);
}

fn apply(tab: &mut Tab, show_hidden: bool, changes: &[FolderChange], env: &Env, out: &mut Out) {
    let batch = ChangeBatch::from(changes);                            // pure, spec 01 §11.2
    if batch.full_refresh { return overflow(tab, env, out) }           // WatchBackoff, spec 03 §4.4
    out.io(tab.id, Slot::Stat, tab.nav.gen.0, Job::Stat { .. });       // -> Reply::Stat
}

// Reply::Stat arrives -> Job::Compute(Reconcile { rev, entries, selection, .. }) off the UI thread.
// Reply::Reconciled arrives; update::listing drops it and asks again if `rev` moved meanwhile:
pub(crate) fn apply_reconciled(tab: &mut Tab, show_hidden: bool, result: Reconciled, env: &Env, out: &mut Out) {
    tab.content.entries = result.entries;                              // one swap
    listing::list_changed(tab, &result.ops, env);                      // rev += 1, offset kept by anchor_after
    tab.inter.selection.replace(result.selection);                     // renames carry selection
    nav::refresh_status(tab, env.culture);
    flush_held(tab, show_hidden, env, out);
}
```

화면은 `ListOp` 편집 스크립트를 몰라도 된다. 코어가 스크롤 위치를 들고 있고(5절), 다음 투영에서 보이는 창
(수십 칸)만 다시 그린다. "리셋 알림이 없으니 스크롤이 튀지 않는다" 가 WPF 에서는 알림 종류의 문제였지만
여기서는 `anchor_after` 함수 하나의 규칙이다.

### 1.5 (d) 단축키·툴바 버튼·메뉴 항목이 같은 명령을 부르는 흐름

```rust
// crates/flexdir-core/src/command.rs
pub const KEYMAP: &[Binding] = &[
    b(W, ALT, Vk::UP, Command::GoUp),                                                 // key
    /* … */
];
pub const TOOLBAR: &[ToolbarEntry] = &[
    tb(BarItem::Cmd(Command::GoUp), 0),                                                // button
    tb(BarItem::ViewModes, 3),            // expands to one ViewAs(mode) per VIEW_MODES row
    /* … */
];
pub const MORE_MENU: &[(u8, BarItem)] = &[
    (1, BarItem::Cmd(Command::OpenInEditor)),                                          // menu row
    (3, BarItem::Submenu("보기 모드", &[BarItem::ViewModes])),
    /* … */
];
```

| 입구 | 경로 |
|---|---|
| 키 | Slint 의 영역별 `FocusScope` → `Input::Key{zone, chord}` (chord = 가상 키 + 수정키) → `command::route_from(zone, in_pane, chord)` → `commands::run(cmd, target)` |
| 툴바 버튼 | `view::project` 가 `TOOLBAR` 로 `ToolItemView` 목록(`ButtonView{action, tooltip, enabled, checked}` 과 구분선)을 만든다 → Slint 가 `for` 로 그림 → 클릭은 "그 목록의 몇 번째" 로 돌아옴 → bridge 가 `ButtonAction` 으로 되돌림 → 명령이면 `commands::run`, 드롭다운이면 `Input::OpenMenu` |
| 메뉴 항목 | `Input::OpenMenu` → `UiAction::ShowMenu{ menu: view::menu(..) }` → bridge 가 Win32 `TrackPopupMenuEx` (UI 스레드 모달, 시제품에서 확인됨) → 고른 행 → `Msg::Command{cmd, target: menu.target}` → `commands::run` |

`commands::run` 은 실행 순간 `command::enabled(app, cmd, target)` 를 다시 본다(명세 03 §25): 활성 조건과,
재진입 금지 명령이 아직 돌고 있지 않은가. 툴팁 `상위 폴더 (Alt+↑)` 는 `KEYMAP` 에서 만들어지므로 단축키를 바꾸면
툴팁이 따라간다.

---

## 2. 크레이트·모듈 지도

### 2.1 의존 방향 (Cargo 가 강제)

```
flexdir-core   (std + serde_json 정도의 순수 크레이트만)
     ^    ^
     |    |
flexdir-win    (core + windows 0.62 + velopack 1.3 + gix 0.91)  — 실행기. 상태 없음.
     ^
     |
flexdir        (core + win + slint 1.19)  — bin `flexdir`, 포장 때 `FlexDir.Host.exe`. 런타임·bridge·.slint
```

- core 의 Cargo.toml 에 slint·windows 가 없으므로 core 가 그것을 쓰면 **컴파일이 실패**한다. CI 스크립트가 한 번 더
  `cargo tree -p flexdir-core -e normal` 에 `slint|windows` 가 없는지 본다.
- win 은 slint 를 모른다. 화면 쪽 사정(포커스, 모달 메뉴, 끌기 시작)은 `flexdir` 의 bridge 만 안다.
- `App` 의 필드는 `pub(crate)` 다. bridge 는 `view::project(&App)` 로만 읽고 `Runtime::dispatch(Msg)` 로만 바꾼다.
  다른 길로 상태를 만질 수 없다(다른 크레이트에서 import 하면 컴파일 실패).

### 2.2 모듈

**flexdir-core** (`sketch/src/` 에 같은 이름이 있는 것은 스케치가 있다)

| 모듈 | 아는 것 |
|---|---|
| `text` | UTF-16 이름·경로(`WStr`), .NET 과 같은 대소문자 표 셋(`UPPER`·`LOWER`·`FOLD`, 생성된 표), 코드 포인트 단위 접기와 코드 포인트 순서 비교, 미리 접은 키를 가진 `Name` |
| `location` | 위치 식별자 파싱·표시형·부모·자식 이름·브레드크럼·폴더 키·능력(`Caps`)·라우팅(`provider()`) |
| `item` | `Entry`·`Flags`·숨김 판정·`ChangeBatch`·`reconcile`·`diff`·그룹 라벨·크기/날짜/개수 형식 |
| `sort` | 자연 정렬, 항목 비교, 비어 있을 수 없는 `SortSpec` |
| `error` | Win32 코드 → 분류(두 표: 일반, 공유 목록), 위치 오류·주소 파싱·이름 거부·도구 실패 문구 |
| `backoff` | `WatchBackoff` 상수와 세 함수 |
| `policy` | 명세의 "불확실한 것" 을 건마다 이름 붙은 함수 하나로. 본문은 현재 앱 동작, 문서 주석에 명세 항목 번호. 규칙 코드는 이 함수를 부를 뿐이다 |
| `history`, `selection` | 페인 히스토리(100개), 이름 집합 선택(넣은 자리 순서로 내놓는다) |
| `viewmode` | `VIEW_MODES` 표, 격자·보이는 창·적중 판정·사각형 선택·화살표/쪽 이동·보이게 스크롤·기준점 유지 |
| `tabstrip` | 탭 폭 나누기, 끌기 틈·목표, 휠, 활성 탭 끌어오기 |
| `layout` | 분할 배치표, 툴바 접기, 화면 밖 창 맞춤, 최대화 여백 |
| `settings` | 설정 모델, `SETTINGS`·`PANEL` 표, 테마·시작 폴더·터미널 판정, 프리셋 표, `{path}` 치환 |
| `command` | `Command`, `spec()`, `KEYMAP`, `TOOLBAR`, 메뉴 표들, 라우팅, 툴팁 |
| `state` | `App` 과 영역별 하위 상태 |
| `msg` / `effect` | 들어오는 것 / 내보내는 것 |
| `update/{commands,nav,watch,listing,visuals,input,files,tools,tabs,workspace,tree,settings,lifecycle,io,timers}` | 규칙. 영역마다 한 파일 |
| `view` | `App` → 화면 값 투영 (한 파일) |
| `persist/{json,fields,settings,favorites,view_state,logs}` | 저장 파일 바이트 형식. `fields` 는 코덱들이 같이 쓰는 멤버 읽기 규칙(System.Text.Json 의 null·누락·형식 불일치) |

**flexdir-win**

| 모듈 | 아는 것 |
|---|---|
| `sta` | STA 스레드 N개짜리 작업 큐(대기 중 취소, 해제 시 2초 합류) |
| `source/{mod,fs,shares}` | 라우팅(`Location::provider()`), 파일시스템 열거(64KiB 버퍼, 512 앞지름, SMB 250ms 재시도), `WNet*` 공유 목록 |
| `watch` | `ReadDirectoryChangesW` 64KiB, 필터 4종, Error → Overflow |
| `stat` | 단건 조회 |
| `shell_info` | `SHGetFileInfoW` 관문(프로세스 잠금), 유형 이름 캐시, 형식·항목 아이콘 픽셀 |
| `thumbs` | `IShellItemImageFactory` + `SIIGBF_THUMBNAILONLY` |
| `ctxmenu` | 숨은 창을 주인으로 한 shell 메뉴(STA 워커), 앱 항목 0x8000+ |
| `clipboard` | `CF_HDROP` + `Preferred DropEffect`, 5×20ms 열기 |
| `fileops` | `IFileOperation`, 진행 싱크, 휴지통 강제 플래그 |
| `activate` | `ShellExecuteExW` |
| `storage` | 드라이브, 여유 공간, 알려진 폴더, 네트워크 위치 |
| `git` | 폴더의 저장소를 gix 로 읽기(git 프로그램을 실행하지 않음): 브랜치·upstream ↑↓, 변경 파일 수, 그 폴더 줄들의 상태 표시, 3초 제한. `.git` 감시 알림 중 상태에 닿는 것 고르기(`touches_head`) |
| `tools` | 외부 도구 탐지·실행 |
| `theme`, `locale` | OS 다크 여부, 문화권 형식·시간대 |
| `files` | 상태 폴더 경로, 원자적 교체, `.bak` 옮기기, 덧붙이기 |
| `update` | velopack 확인·받기·적용 |
| `instance` | 뮤텍스 `flex-dir-single-instance` + 같은 이름의 파이프, 줄 단위 UTF-8 |
| `tray`, `window`, `dragdrop`, `owner` | 트레이 아이콘·숨은 메시지 창, 창 서브클래스(WM_SETTINGCHANGE·세션 종료·자체 타이틀바의 `WM_NCHITTEST`), `IDropTarget`·`SHDoDragDrop` 데이터 객체, 소유 창 HWND 보관 |

**flexdir (bin)**

| 모듈 | 아는 것 |
|---|---|
| `main` | 진입 순서(velopack 훅 → 단일 인스턴스 → 상주), 첫 `Life::Activate`, 두 번째 실행의 인자를 받는 스레드, 트레이 아이콘, 종료 순서, 시험 전용 격리 스위치(8.2) |
| `runtime` | `App` 소유, 받은 편지함(inbox), `dispatch`, panic 잡기, 투영 한 번. `UiAction` 은 창 호스트(`set_host`)가 먼저 받고, 호스트가 돌려준 것만 bridge 로 간다 |
| `exec` | `Effect` → 실행기 배치 표(`run`), 취소 등록부, 끝 응답 불변식, 결과 우편함, 종료(`shutdown`) |
| `exec/jobs` | 작업 하나가 스레드 위에서 하는 일: OS 층 호출과 응답의 모양. 스레드·열쇠·우편함을 모른다 |
| `window` | 창 호스트 `Host`: `PresentWindow`·`HideWindow`·`ApplyPlacement`·트레이 메뉴를 수행하고, 창 서브클래스가 본 것(가상 키, 테마 변경, 세션 종료, 놓인 자리, 비활성, 최대화 버튼, 마우스 뒤로/앞으로)을 `Msg` 로 바꾼다. 캡션 버튼, 타이틀바 hit test 에 넘길 사각형, 저장된 자리와 픽셀 사이의 변환, 드롭 타깃 |
| `menu` | 코어의 메뉴 행 → Win32 팝업 메뉴(행의 그림은 `MIIM_BITMAP`)와 그 모달 루프 |
| `panics` | panic 을 문구와 시작 줄로 바꾸기 (reducer step 과 실행기 작업 둘이 쓴다) |
| `bridge/{mod,sync,input,panel,tabdrag,images,icons}` | 투영 → Slint 속성·작은 `VecModel`(`sync`), Slint 콜백 → `Msg`(`input`), 설정 패널의 줄 나누기(`panel`), 탭 끌기 중의 화면 쪽 상태(`tabdrag`), 픽셀 → `slint::Image`(`images`), 툴바 버튼의 선 아이콘과 이름(`icons`). 창 호스트가 붙는 자리: 메뉴·끌어내기·캡션 버튼 호스트 |
| `ui/*.slint` | `main`(창과 페인 자리 넷 `pane0`‥`pane3`), `wire`(화면의 모든 콜백을 모은 전역 `Wire`), `types`, `theme`, `icons`, `titlebar`, `activity-bar`, `side-panel`, `pane`, `item-area`, `editor`, `cells/{details-row,list-cell,tile-cell,large-cell}`, `settings`, `notices`, `statusbar` |

**화면 구성** (시안 `design/mockups/d1.html`). 개발 도구형이다: 왼쪽 **활동 막대**(아이콘 줄)가 고르는 바뀌는 **사이드 패널**(폴더 트리 · 즐겨찾기, 맨 아래 설정), 납작한 탭, 탭 줄 오른쪽 끝의 도구 아이콘, **자체 그리기 타이틀바**, 어두운 테마가 기본, 페인마다 맨 아래 **조각난 상태표시줄**. 열린 패널의 활동 막대 아이콘을 다시 누르면 패널이 접힌다(명세의 트리 토글). 즐겨찾기 패널은 트리의 즐겨찾기 그룹 자식을 따로 보이는 보기이고, 상태표시줄의 뷰 모드 조각은 보이기만 하는 추가 표시다. 타이틀바는 자체 그리기다: 테두리 없는 창에서 `win::window` 가 `WM_NCHITTEST` 를 서브클래스해 빈 자리는 캡션, 버튼 자리는 클라이언트, 최대화 버튼은 `HTMAXBUTTON`(Windows 11 Snap 팝업)으로 돌려주고, 최대화 여백을 보정한다. 높이·폭·색 같은 수치는 시안과 그 디자인 노트를 본다(이 문서에 옮기지 않는다).

### 2.3 명세 절 → 모듈

| 명세 절 | 가는 곳 |
|---|---|
| 01 §0.1 문자열 비교 | `core::text` (UTF-16, .NET 표) |
| 01 §0.2 문장부호 | 각 문구를 만드는 모듈(`item::format`, `error`, `update::nav::status_line`) — 상수는 한 곳씩 |
| 01 §0.3 공통 실행 제약 | `effect` 의 두 갈래 규칙(저장소 호출은 `Io` 로만) + `flexdir::exec` |
| 01 §1 위치 식별자 | `core::location` |
| 01 §2 경로 조각 | `location::segments` |
| 01 §3 항목·속성 | `core::item` (`Entry`, `Flags::from_win32`) |
| 01 §4 숨김 | `item::visible` (목록·트리·감시 갱신이 같은 함수) |
| 01 §5 자연 정렬 | `sort::natural_cmp` |
| 01 §6 항목 비교 | `sort::ItemOrder` |
| 01 §7 그룹화 | `item::group_label`, `item::with_group_key`, `viewmode::Slot::Header` |
| 01 §8 표시 형식 | `item::format`, `update::nav::status_line` |
| 01 §9 오류 | `core::error`, `effect::Failure` |
| 01 §10 열거 세션 | 세대: `update::nav`; 1·256 배치와 취소 관측: `win::source` |
| 01 §11 변경·묶음·백오프 | `item::ChangeBatch`, `core::backoff`, `update::watch` |
| 01 §12 목록 대조 | `item::reconcile`, `item::diff` (실행은 `Job::Compute`) |
| 01 §13 뷰 상태 모델 | `state::FolderView`, `state::Pane`, `persist::GlobalViewState` |
| 01 §14 설정 모델 | `core::settings` |
| 01 §15 외부 도구 명령 | `settings::PRESETS`, `settings::format_args`, `location::Caps::can_run_tools` |
| 01 §16 포트 약속 | `effect::Job`/`Reply` 변형마다의 계약 + 해당 `win` 모듈. 포트 표의 "없음/실패/취소" 열이 `Reply` 모양을 정한다 |
| 01 §17 교차 참조 | 표의 각 행이 가리키는 모듈 |
| 02 §0.1 경로 표기 | `win` 전체가 `Location::display()` 만 OS 로 넘긴다 |
| 02 §0.2 스레드 배치 | `flexdir::exec` 의 배치 표, `win::sta` |
| 02 §0.3 오류 분류 | `core::error` (코드 → 분류), `win` (HRESULT → 코드, 32비트 마스크) |
| 02 §0.4 취소 | `flexdir::exec` 등록부 + 끝 응답 불변식 |
| 02 §1 STA 큐 | `win::sta` |
| 02 §2 `SHGetFileInfoW` 관문 | `win::shell_info` |
| 02 §3 폴더 열거 | `win::source::{fs, shares}`, 라우팅은 `Location::provider()` |
| 02 §4 감시 | `win::watch` |
| 02 §5 유형 이름 | `win::shell_info` (프로세스 캐시, 실패도 캐시) |
| 02 §6 아이콘·썸네일 | `win::shell_info`, `win::thumbs` (BGRA → RGBA 미리 곱함 변환 한 번) |
| 02 §7 컨텍스트 메뉴 | `win::ctxmenu` |
| 02 §8 클립보드 | `win::clipboard` |
| 02 §9 파일 조작 | `win::fileops` |
| 02 §10 항목 실행 | `win::activate` |
| 02 §11~§14 드라이브·용량·네트워크 위치·알려진 폴더 | `win::storage` |
| 02 §15~§16 도구 찾기·실행 | `win::tools` |
| 02 §17 테마 조회 | `win::theme` |
| 02 §18 업데이트 | `win::update` (velopack 크레이트) |
| 02 §19 디스크 파일 | 형식: `core::persist`; 원자적 쓰기·`.bak`·덧붙이기: `win::files`; 뷰 상태 쓰기 직렬화: `flexdir::exec` 의 단일 저장 작업자 |
| 03 §1 페인 상태 | `state::Tab` (관심사별 하위 구조체) |
| 03 §2 폴더 열기 | `update::nav` |
| 03 §3 줄 문자열 | 실행기 스레드에서 `item::format` 호출, `Entry::texts` |
| 03 §4 감시 반영 | `update::watch`, `core::backoff` |
| 03 §5 유지 규칙 | `update::nav`·`update::watch` + `viewmode::anchor_after` |
| 03 §6 정렬·그룹·뷰 | `update::listing` |
| 03 §7 뷰 4종 묶음 | `viewmode::grid` |
| 03 §8 선택 | `core::selection` |
| 03 §9 포커스·키 | `viewmode::step`, `command::KEYMAP`, `update::input` |
| 03 §10 타이핑 검색 | `update::input` (1초는 `Env::mono_ms`) |
| 03 §11 클릭·사각형 선택 | `update::input` (포인터 상태 기계), `viewmode::slots_in` |
| 03 §12~§16 이름변경·새 폴더·복사…드롭·실행·컨텍스트 메뉴 | `update::files` |
| 03 §17 썸네일 스케줄링 | `update::visuals` (+ 실행기의 동시 4개 슬롯) |
| 03 §18 상태표시줄 | `update::nav::status_line`, `view::status_bar` |
| 03 §19 숨김 | `item::visible`, `update::settings::react` |
| 03 §20 오류 문구 | `core::error` |
| 03 §21 알려진 폴더 메뉴 | `update::nav` (첫 성공 뒤 1회), `win::storage` |
| 03 §22 외부 도구 버튼 | `update::tools` |
| 03 §23 탭으로서의 페인 | `update::tabs` |
| 03 §24 컬럼 폭 | `update::workspace` (48~800 자르기) |
| 03 §25 명령 조건 | `command::spec().enabled`, `state::App::busy` |
| 03 §26 디스패처 | `flexdir::runtime` (inbox) |
| 03 §27 닫기 | `update::tabs::dispose` → `Effect::Cancel` 들 |
| 03 §28 경계 | 해당 행들 |
| 04 §1 분할 | `update::workspace`, `layout` (배치표) |
| 04 §2 활성 페인·다른 페인 | `update::workspace` (MRU) |
| 04 §3 시작 복원 | `update::lifecycle::restore` |
| 04 §4 저장 | `update::lifecycle::persist`, `persist::view_state` |
| 04 §5 다시 보일 때 | `update::lifecycle` (`Life::WindowShown`) |
| 04 §6 탭 | `update::tabs`, `core::tabstrip` |
| 04 §7 알려진 폴더·외부 도구 버튼 | `update::nav`, `update::tools` |
| 04 §8 트리·즐겨찾기 | `update::tree`, `state::Tree` |
| 04 §9 설정 | `settings::SETTINGS`·`PANEL`, `update::settings` |
| 04 §10 테마 | `settings::is_dark`, `win::theme`, `win::window` (WM_SETTINGCHANGE) |
| 04 §11 업데이트 알림 | `update::settings`, `win::update` |
| 04 §12 충돌 알림 | `update::lifecycle::crash`, `flexdir::runtime` (panic 잡기) |
| 04 §13 공통 규칙 | `command::spec`, `App::busy` |
| 05 기능 요소 1 타이틀바 | `view` (명령 표에서), `ui/titlebar.slint` |
| 05 기능 요소 2 트리 | `view::tree` (평평한 행 목록), `ui/side-panel.slint` 안의 `ui/tree.slint`, 활동 막대 `ui/activity-bar.slint` |
| (새 보기) 즐겨찾기 패널 | `view::tree` 의 즐겨찾기 그룹 자식, `ui/favorites.slint` |
| 05 기능 요소 3 페인 | `view::pane`·`view::item_area`, `ui/pane.slint`·`ui/item-area.slint`·`ui/cells/*` |
| 05 기능 요소 4~5 알림 띠 | `view`, `ui/notices.slint` |
| 05 기능 요소 6 상태표시줄 | `view::status_bar`, `ui/statusbar.slint` (좁을 때 숨기는 판단도 여기: 글자 폭은 화면만 잰다) |
| 08 git 정보 | `core::git` (타입·칩 문구·줄 표시), `update::nav` 의 `ask_git`·`reread_git`·`on_git_head`·`on_git_changes`, `win::git::read`, `win::watch::watch_tree`, `ui/statusbar.slint` 의 `GitChip`, `ui/cells/details-row.slint` 의 `MarkedName` |
| 05 기능 요소 7 설정 화면 | `view::settings` (`PANEL` 표에서), `ui/settings.slint` (행 종류 6개를 그리는 일반 틀) |
| 05 기능 요소 8 팝업·메뉴 | `view::menus` + `bridge::menus` (Win32 네이티브) |
| 05 문자열 전체 | 문구는 그 문구를 쓰는 표 옆에 둔다(`command`, `settings`, `error`, `view`) |
| 05 키보드 맵 | `command::KEYMAP` |
| 05 마우스 동작 | `update::input` |
| 05 드래그앤드롭 | 시작 판정: `update::input`; 끌기 루프: `UiAction::DragOut` + `win::dragdrop`; 놓기: `Input::FilesDropped` → `update::files::drop` |
| 05 포커스 규칙 | `update::input` + `UiAction::Focus*` + `viewmode::reveal` |
| 05 분할 배치 | `layout::split` |
| 05 툴바 접기 | `layout::fold_toolbar` |
| 05 탭 줄 배치와 스크롤 | `core::tabstrip` |
| 05 뷰별 배치 수치 | `viewmode::VIEW_MODES` |
| 05 창 동작 | `win::window` + `layout::fit_onscreen` + `update::lifecycle` |
| 05 참고: 현재 디자인 | `ui/theme.slint` (시안 d1 의 색 토큰을 담는 자리) |
| 06 §1 실행 파일 | `flexdir/Cargo.toml` `[[bin]] name = "flexdir"` + 포장 스크립트가 `FlexDir.Host.exe` 로 이름을 바꿔 `vpk pack --mainExe FlexDir.Host.exe` (Cargo 는 점이 든 bin 이름을 거부한다 — `cargo build` 로 확인함), `build.rs` (아이콘·버전 리소스) |
| 06 §2 진입 순서 | `flexdir::main` |
| 06 §3 단일 인스턴스 | `win::instance` |
| 06 §4 인자 해석 | `update::lifecycle::activate` (첫 절대 경로 하나) |
| 06 §5 활성화 | `update::lifecycle`, `flexdir::runtime` (요청 루프) |
| 06 §6~§7 상주 규약·창 표시 | `win::window`, `UiAction::{PresentWindow, HideWindow, ApplyPlacement}` |
| 06 §8 트레이 | `win::tray`, `view::menus` (Tray) |
| 06 §9 소유 창 | `win::owner` (원자적 HWND 값) |
| 06 §10 종료 | `flexdir::main` 종료 순서 |
| 06 §11 예외·`error.log` | `flexdir::runtime` + `update::lifecycle::crash` + `persist::logs` |
| 06 §12 `perf.log` | `update::lifecycle` (`FirstItem` 계측은 순수), `flexdir::main` (`ColdStart`), `persist::logs` |
| 06 §13 데이터 폴더 | `win::files::state_dir` |
| 06 §14~§15 설치·업데이트·버전 | `win::update`, 포장 스크립트, `build.rs` |
| 06 §16 유지 목록 | 포장 점검표(9절 2단계) |
| 각 명세의 "불확실한 것" | 6.3 절 표 |

---

## 3. 핵심 타입과 시그니처

전체는 `sketch/src/*.rs`. 여기서는 구조를 정하는 것만.

### 3.1 데이터 — 이름과 항목

```rust
/// UTF-16 code units as Windows reports them; may hold unpaired surrogates.
pub struct WStr(Arc<[u16]>);

/// Raw name + upper-folded key computed once. Eq/Hash are case-insensitive.
pub struct Name { raw: WStr, folded: WStr }

/// Immutable listing row, shared as Arc<Entry>. Same-folder reread keeps the old Arc when
/// content is equal; per-row visuals (thumbnail asked/done) live in Tab::visuals by name.
pub struct Entry {
    pub name: Name,
    pub size: i64,
    pub modified: Option<UtcTicks>,   // None = unknown, drawn empty
    pub flags: Flags,
    pub ext: WStr,                    // lowercase, no dot, "" for dirs and ".bashrc"
    pub texts: RowTexts,              // size / modified / type-name strings, frozen at build
}
```

결정과 이유:
- 이름을 `String` 이 아니라 UTF-16 으로 든다. NTFS·SMB 가 짝 없는 서로게이트를 줄 수 있고, `String` 으로 돌리면
  그 파일의 복사·이름변경이 다른 파일을 가리킨다. 비교·동률 깨기도 명세가 UTF-16 코드 단위 순서다.
- 접은 키를 만들 때 한 번 계산한다. 10만 개 정렬의 비교마다 대문자 변환을 하지 않는다.
- 항목에 전체 경로를 넣지 않는다(폴더 + 이름으로 필요할 때 만든다). 10만 개의 경로 문자열을 아낀다.
  그 폴더는 탭의 현재 폴더가 아니라 **목록이 읽힌 폴더**다. 목록(`Content`)이 자기 폴더를 들고, 줄의 경로는 그
  목록에서만 만든다(`Content::path`). 다른 폴더를 여는 동안 첫 배치가 오기 전까지 화면의 줄은 이전 폴더의 것이고
  탭의 현재 폴더는 이미 새 폴더라, 현재 폴더와 이름으로 만든 경로는 다른 파일을 가리킨다. 목록의 폴더 필드는
  `state` 밖에서 보이지 않고, `update/` 의 어떤 모듈도 폴더와 이름을 직접 잇지 않는다(시험이 지킨다).
- 항목에 썸네일 상태를 넣지 않는다. 항목은 불변이라 작업 스레드로 공유해도 안전하다.

### 3.2 상태

```rust
pub struct App {
    pub(crate) ws: Workspace,            // panes (incl. folded), visible count, active, MRU, ratios, closed tabs
    pub(crate) tree: Tree,
    pub(crate) settings: SettingsState,
    pub(crate) update: UpdateNotice,
    pub(crate) crash: CrashNotice,
    pub(crate) icons: HashMap<(WStr, bool, u32), IconState>,   // (ext, dir, px): shared, survives navigation
    pub(crate) busy: HashSet<(Scope, Command)>,                 // non-reentrant commands in flight
    pub(crate) last_saved: Option<GlobalViewState>,
    pub(crate) pointer: Pointer,         // the one mouse: press session, deferred click, re-click rename wait, click count
    pub(crate) inflight: HashMap<CancelKey, Pending>,           // file requests and what their last reply owes
    /* … */
}

pub struct Pane { id, tabs: Vec<Tab>, active: TabId, columns: [f32; 4], show_hidden, terminal, strip_offset, .. }

/// The C# PaneViewModel, split by concern; reducer fns borrow only the parts they need.
pub struct Tab { id: TabId, nav: Nav, content: Content, inter: Interaction, watch: Watch, visuals: Visuals, chrome: Chrome }

pub struct Nav     { folder, pending, history, gen: Gen, phase: OpenPhase, address_edit, address_editing, free_space }
pub struct Content { of: Option<Location> /* the folder the rows were read from */, entries: Vec<Arc<Entry>>, rev: u64, view: FolderView, reread_buffer, slots_cache }
pub struct Interaction { selection, focus: Option<Name>, renaming, typeahead, viewport: Viewport, reveal_pending }
```

- `OpenPhase` 가 열기의 진행 단계를 담는다: `LoadingView{target, moving, reason}` → `Enumerating{moving, batches, shown}`
  → `Idle`, 또는 `Climbing{vanished_message}`(NotFound 한 단계 상위 이동). 각 단계는 기다리는 응답 하나를 이름으로 가진다.
- `OpenReason`(Navigate / History / Refresh / OverflowRefresh / TabActivated / PolicyChanged)을 열기에 붙인다. "무엇이
  초기화되는가" 는 `nav::begin_open` 한 함수가 reason 을 보고 정한다. 명세 03 불확실 1·2·9 가 이 함수 한 곳이다.
- `Gen` 은 탭마다 열기 때 맨 먼저 올린다. 열거·감시·뷰 상태·여유 공간 응답은 이 값으로 걸러진다. 올리기와 이전 작업 취소는
  `Nav::issue(out) -> Gen` 한 함수가 함께 한다 — 세대만 올리고 `Cancel` 을 빠뜨리는 길이 없다.
- 썸네일 세대(`Visuals::gen`)는 **폴더가 바뀔 때만** 올린다. 같은 폴더 다시 읽기는 썸네일 요청을 취소하지 않는다(명세 03 §2.3).
- `Content::rev` 는 목록이 바뀔 때마다 올린다. 작업 스레드 계산(`Job::Compute`)은 rev 를 들고 가고, 돌아왔을 때 rev 가
  움직였으면 버리고 새 스냅숏으로 다시 낸다.

### 3.3 메시지와 효과

```rust
pub enum Msg { Command { cmd: Command, target: Target }, Input(Input), Io(IoReply), Life(Life), Timer(TimerId) }

pub enum Effect { Io(IoRequest), Cancel(CancelKey), Ui(UiAction), Timer { id: TimerId, after: Duration } }

pub struct CancelKey { pub owner: Owner, pub slot: Slot, pub gen: u32 }   // Owner::Tab(TabId) | Node | Workspace
pub struct IoRequest { pub key: CancelKey, pub job: Job }
pub struct IoReply   { pub key: CancelKey, pub body: Reply }

impl Slot { pub fn replaces(self) -> bool }   // latest wins per (owner, slot): ViewState, Enumerate, Watch, Tools, Compute
```

- `Job` 하나 = 명세 01 §16 의 포트 호출 하나. `Reply` 의 변형이 그 포트의 "성공/없음/실패/취소" 열을 그대로 옮긴다
  (예: 썸네일은 `Reply::Image(None)` 이 "없음", 취소는 응답 없음).
- 예외: 감시 놓기와 탭 닫기는 취소해도 `Reply::Released` 를 낸다. "떠나는 탭의 감시가 실제로 끝난 뒤에 오는 탭을 연다"
  (명세 03 §4.6, 04 §1.4, 03 §27)는 core 가 이 응답을 기다려 지킨다.
- **끝 응답 불변식**: 모든 `IoRequest` 는 core 가 스스로 `Cancel` 을 보내지 않는 한 정확히 하나의 끝 응답(`End`,
  또는 한 번에 끝나는 `Reply`)을 낸다. 실행기 안의 panic·계약 밖 오류는 `Reply::End(Err(Failure::Other(..)))` 로 바뀐다.
  `flexdir::exec::run_one` 이 `catch_unwind` 로 이것을 보장한다. 이것이 없으면 탭이 '읽는 중' 에 남고 바쁨 표시가 풀리지 않는다.
- `UiAction` 은 UI 스레드에서만 할 수 있는 일이다: 앱 메뉴(`TrackPopupMenuEx`), 끌어내기(`SHDoDragDrop`), 포커스 옮기기,
  창 보이기/숨기기/배치 적용, 이벤트 루프 끝내기.

### 3.4 Reducer

```rust
pub fn step(app: &mut App, msg: Msg, env: &Env) -> Vec<Effect>;

pub struct Env<'a> {
    pub now: UtcTicks, pub mono_ms: u64,            // never read inside core
    pub tz: &'a dyn TimeZone, pub culture: &'a Culture,
    pub double_click_ms: u32, pub drag_threshold: (f32, f32),
    pub profile_folder: Option<Location>, pub state_folder: Option<Location>, pub version: &'a str,
}

// area functions take the narrowest borrow
pub fn begin_open(tab: &mut Tab, target: Location, reason: OpenReason, env: &Env, out: &mut Out);
pub fn on_batch(tab: &mut Tab, gen: u32, batch: Vec<Arc<Entry>>, out: &mut Out);
pub fn copy_to_other(ws: &Workspace, out: &mut Out);
```

god object 방지 장치 두 가지:
1. 영역 함수는 `&mut App` 이 아니라 필요한 하위 상태만 받는다(`&mut Tab`, `&mut Nav` + `&Content`, `&Workspace`).
   여러 영역을 엮는 작업공간 명령만 `&mut App` 을 받는다.
2. `Msg` 를 영역별 하위 열거형으로 나누고, `step` 은 라우터일 뿐이다. 영역 파일은 자기 하위 열거형만 `match` 한다.

### 3.5 명령 표

```rust
pub struct CommandSpec {
    pub label: &'static str,
    pub icon: Icon,                       // Glyph(char) | Path(svg commands) | None
    pub enabled: fn(&App, Target) -> bool, // per tab: each pane's toolbar asks for its own tab
    pub non_reentrant: bool,              // AsyncRelayCommand default, spec 03 §2.8 / 04 §13
}
pub fn spec(cmd: Command) -> CommandSpec;          // exhaustive match: a variant without a spec does not compile
pub const KEYMAP: &[Binding];                       // (zones, virtual key, ModsMatch, Command)
pub const TOOLBAR: &[ToolbarEntry];                 // BarItem (Cmd | Separator | Dropdown | ViewModes | GroupKeys | …), fold_rank, align_right
pub fn handles(zone: Zone, in_pane: bool, chord: Chord, text: Option<char>) -> bool;  // sync "key accepted?" for Slint
pub fn route(zone: Zone, in_pane: bool, chord: Chord) -> Option<Command>;
pub fn tooltip(cmd: Command) -> String;             // label + first chord from KEYMAP
pub fn enabled(app: &App, cmd: Command, target: Target) -> bool; // spec().enabled and not busy
```

- `Chord` 는 Windows 가상 키 코드와 수정키다. 창·페인·목록 행은 수정키가 정확히 같아야 맞고(`ModsMatch::Exactly`),
  이름 편집기 행은 수정키와 무관하게(`Any`), `Ctrl+Space` 만 Ctrl 이 있을 때(`WithCtrl`) 맞는다(`RenameEditor.cs:97-111`).
- 키 라우팅 순서: 포커스가 있는 영역 → (페인 안이면) `Zone::Pane` → `Zone::Window`. 글자를 만드는 키는 표에 없으므로
  `None` → bridge 가 "처리 안 함" 을 돌려 텍스트 상자가 받는다(명세 03 §12.2 함정).
- 이름 편집기 셋(목록 항목·탭 제목·즐겨찾기)은 한 표를 쓴다. 삼키는 키 목록(Enter·Esc·방향키·Home·End·PageUp/Down·Tab·
  Delete·Backspace·F2·F5·Ctrl+Space)은 `EDITORS` 영역의 `Command::Swallow` 행들이고, Esc 만 편집기마다 취소 명령이 다르다.
  삼키지 않는 키가 페인·창으로 가는지는 `policy::name_editor_lets_shortcuts_through` 하나가 정한다.
- Slint 로 넘어가는 것은 `Command` 가 아니라 "이번 투영 목록의 몇 번째" 다. bridge 가 직전 투영의 목록으로 되돌린다.
  그래서 `Command` ↔ 정수 변환 표를 따로 두지 않는다(손으로 맞추는 목록이 하나 줄어든다).

### 3.6 뷰 모드와 항목 영역 기하

```rust
pub struct ViewModeSpec {
    pub mode: ViewMode, pub json: &'static str, pub label: &'static str, pub glyph: char,
    pub fill: Fill,                        // RowsThenDown | ColumnsThenRight (List view)
    pub cell: (f32, f32), pub gap: (f32, f32), pub icon_px: u32,
    pub shows_group_headers: bool, pub cell_template: &'static str,
}
pub const VIEW_MODES: &[ViewModeSpec];     // Details 24 · List 200×22+12 · Tiles 최소 220(줄 폭÷칸 수로 늘어남)×56+8/4 · Large 116×140+8/8

pub fn grid(mode: ViewMode, vp: &Viewport, slots: usize) -> Grid;
pub fn visible_window(g: &Grid, vp: &Viewport) -> Range<usize>;
pub fn hit_test(g: &Grid, p: Point) -> Option<usize>;
pub fn slots_in(g: &Grid, vp: &Viewport, r: Rect) -> Vec<usize>;       // marquee
pub fn step(g: &Grid, vp: &Viewport, n: usize, from: Option<usize>, mv: Move) -> Option<usize>;
pub fn reveal(g: &Grid, vp: &Viewport, i: usize) -> (f32, f32);
pub fn anchor_after(ops: &[ListOp], g: &Grid, vp: &Viewport) -> (f32, f32);
```

항목 크기가 뷰 모드마다 고정이라는 사실(명세 03 §7.1, 05 뷰별 배치)을 설계의 지렛대로 쓴다. 적중 판정·사각형
선택·방향키/쪽 이동·보이는 범위(썸네일 요청)·포커스 따라 스크롤·드롭 대상이 모두 산수가 되고, 명세 표를 그대로
테스트로 옮길 수 있다. Slint 는 코어가 계산한 칸을 그 자리에 그린다.

### 3.7 실행기 쪽 시그니처 (flexdir-win)

```rust
// one function per Job; blocking, called on the thread the exec table picks
pub fn enumerate(folder: &Location, prep: &RowPrep, cancel: &Cancel, emit: &mut dyn FnMut(Reply)) -> Result<(), Failure>;
pub fn watch(folder: &Location, cancel: &Cancel, emit: &mut dyn FnMut(Reply));       // ends quietly on cancel
pub fn stat(folder: &Location, names: &[WStr], prep: &RowPrep, cancel: &Cancel) -> Reply;
pub fn type_icon(ext: &WStr, dir: bool, px: u32, cancel: &Cancel) -> Option<Pixels>;  // inside GATE, on an STA worker
pub fn file_op(op: &FileOp, owner: HwndSource, cancel: &Cancel) -> Result<Option<Location>, Failure>;
pub fn shell_menu(folder: &Location, names: &[WStr], at: (i32, i32), app_items: &[String], owner: HwndSource) -> Result<Option<usize>, Failure>;

pub struct StaPool { /* N STA threads, queue with cancel-while-queued, join 2 s on drop */ }
impl StaPool { pub fn run<T: Send + 'static>(&self, cancel: Cancel, f: impl FnOnce() -> T + Send + 'static) -> Ticket<T>; }
```

win 함수는 `Location`, `WStr`, `Pixels`, `Failure` 같은 core 타입만 주고받는다. `HICON`·`HBITMAP`·PIDL·COM 포인터는 함수
밖으로 나가지 않는다(명세 02 §0.2 함정).

---

## 4. 스레드·비동기 모델

### 4.1 누가 어디서 도는가

| 스레드 | 하는 일 | 근거 |
|---|---|---|
| UI 스레드 (Slint/winit 이벤트 루프) | `App` 소유, `step`, 투영·Slint 동기화, `UiAction`(모달 메뉴·끌어내기 포함), 트레이 숨은 창, 창 서브클래스 | Slint 객체와 OLE 끌기는 UI 스레드 전용 |
| 작업 스레드 (요청 하나에 std 스레드 하나 `flex-dir io`, 끝나면 사라진다. 풀도 async 런타임도 없다) | 열거·공유 목록·단건 조회·드라이브·여유 공간·알려진 폴더·도구 탐지/실행·테마·업데이트·순수 계산(정렬·대조). STA 에서 도는 일도 자기 스레드를 하나 갖고, 거기서 STA 의 답이나 취소를 기다린다. 타이머는 하나에 스레드 하나(`flex-dir timer`) | 02 §0.2 의 "스레드풀" 행. 요청마다 스레드가 따로라 끊긴 NAS 하나(42초)가 다른 열거를 막지 않는다 |
| 상태 파일 스레드 1개 (`flex-dir store`) | `view-state.json`·설정·즐겨찾기의 읽기와 쓰기, `usage.log`·`perf.log` 덧붙이기를 요청받은 순서대로 하나씩 | 뷰 상태 저장은 파일 전체를 읽고 고쳐 쓰는 일이고, 저장 직후의 열기는 그 저장을 봐야 하며, 한 로그에 겹쳐 덧붙이면 줄이 사라진다 |
| 인스턴스 스레드 1개 (`flex-dir instance`) | 두 번째 실행의 인자를 받는 파이프 서버 | 06 §3.3 |
| STA 풀 7개 (`flex-dir shell {이름} {번호}`) | 유형 이름 1, 아이콘·썸네일 4, 파일 조작 2, 클립보드 1, 항목 실행 2, 컨텍스트 메뉴 1, 네트워크 위치 1. 작업을 기다리는 워커는 세마포어와 자기 스레드의 메시지를 함께 기다리고(`MsgWaitForMultipleObjectsEx`), 메시지가 오면 처리한다 | 02 §0.2 표 그대로. 개수가 곧 동작(동시 4개, 두 페인 동시 조작, '연결 프로그램' 대화상자 대기)이라 바꾸지 않는다. shell 의 `복사` 가 클립보드에 올린 데이터는 붙여넣는 순간 올린 스레드의 창으로 오는 메시지로 렌더링되고, 다른 아파트먼트의 호출도 메시지로 들어온다 |
| 감시 스레드 (감시 하나당 하나, 보이는 페인의 활성 탭만이라 최대 4) | `ReadDirectoryChangesW` 겹친 I/O, `CancelIoEx` 로 해제 | 배경 탭은 감시를 놓는다(04 §6.1) |

`SHGetFileInfoW` 는 STA 풀이 달라도 프로세스 잠금 하나를 지난다(02 §2).

### 4.2 결과가 UI 로 돌아오는 길과 낡은 결과

```
executor thread ──Reply──> Mailbox (Mutex<Vec<Msg>>)
                             │ empty -> non-empty 일 때만
                             └─> slint::invoke_from_event_loop(drain_mail)
UI thread: drain_mail -> Runtime::dispatch_all(exec.take_mail()) -> step × N -> project 한 번 -> sync 한 번
```

- 우편함이 비어 있다가 찰 때만 깨우므로, 열거 배치 390개·썸네일 응답 수백 개가 와도 투영과 Slint 동기화는 "한
  번 깨어날 때 한 번" 이다.
- **낡은 결과를 버리는 곳은 reducer 하나다.** 응답의 `key.owner` 로 탭을 찾고(없으면 버림 — 닫힌 탭), `key.gen` 이
  탭의 `gen` 과 다르면 버린다. 계산 결과는 `rev` 가 다르면 버린다. 썸네일은 `visuals.gen` 이 다르면 버린다(스크롤로
  떠난 줄의 썸네일이 되살아나지 않는다 — 명세 03 §17.2 의 "이전 세대가 끝난 뒤 시작" 을 기다림 없이 같은 결과로).
- **취소는 일을 아끼는 장치일 뿐이다.** `Effect::Cancel(key)` 와 `Slot::replaces()` 가 실행기 등록부의 토큰을 끊는다.
  취소를 놓친 실행기가 뒤늦게 답해도 위 판정이 버리므로 정확성은 취소에 기대지 않는다.
- 열기는 시작하는 순간 이전 열거·감시·뷰 상태 읽기에 명시적으로 `Cancel` 을 낸다(명세 01 §10.1 "반환하기 전에 취소").
  뷰 상태를 읽는 동안 옛 열거가 계속 도는 일이 없다.

### 4.3 UI 스레드 재진입 규칙

모달 루프 셋이 UI 스레드에서 돈다: 앱 메뉴(`TrackPopupMenuEx`), 트레이 메뉴, 끌어내기(`SHDoDragDrop`). 끌어내기 중에는
같은 창의 `IDropTarget::Drop` 이 그 루프 안에서 불린다. 그래서:

```rust
// crates/flexdir/src/runtime.rs (줄인 것)
pub fn dispatch_all(&self, msgs: impl IntoIterator<Item = Msg>) {
    self.inbox.borrow_mut().extend(msgs);
    self.drain();
}

fn drain(&self) {
    if self.draining.replace(true) { return; }            // re-entered from a modal loop: queued
    let _turn = Turn(&self.draining);                      // cleared when the turn ends, however it ends
    let started = (self.machine.clock)().mono_ms;
    loop {
        self.stale.set(false);
        let mut actions = std::mem::take(&mut *self.late.borrow_mut());
        // step × N until the inbox is empty or 8 ms have passed; `App` is borrowed only inside a step.
        // route(effect): Io/Cancel/Timer -> the executor at once, Ui -> actions, Fatal -> the host's exit at once.
        self.show(actions);                                // project, sync, each action; no App borrow held
        if self.inbox.borrow().is_empty() && !self.stale.get() { break; }
        if over_budget { self.wake_later(); break; }       // a zero-length Slint timer runs the rest
    }
}

pub fn dispatch_now(&self, msg: Msg) {                     // the session's end only
    // one step right here; Io goes to the executor at once, Ui waits in `late` for the next show
    self.stale.set(true);
    self.drain();
}
```

- 규칙 1: `UiAction` 을 실행하는 동안 `App` 을 빌려 두지 않는다.
- 규칙 2: 차례(`drain`)가 이미 진행 중이면 받은 `Msg` 는 편지함에 넣고, 진행 중인 차례가 이어서 처리한다. 드롭은
  "기다리지 않고 즉시 돌아온다"(05 드래그앤드롭 함정)를 이것으로 지킨다.
- 같은 편지함이 "쌓인 Msg 를 다 처리하고 동기화는 한 번" 도 한다. 단 한 번 깨어나 처리하는 양은 8ms 어치까지다.
  남으면 길이 0 인 Slint 타이머로 다시 예약해 입력이 굶지 않게 한다.
- 규칙 3: Slint 가 즉시 답을 요구하는 것(키를 받았는가)은 dispatch 결과로 답하지 않는다. dispatch 는 편지함에 넣기만 할
  수 있기 때문이다. bridge 가 순수 함수 `command::handles(zone, in_pane, chord, text)` 로 먼저 판정하고, 받았을 때만
  dispatch 한다(1.3).
- 규칙 4: `dispatch_now` 는 편지함·8ms 예산·진행 중인 차례를 건너 그 자리에서 reducer 를 한 번 지난다. reducer 와 투영은
  메시지 루프를 돌리지 않으므로 `App` 이 빌려진 동안에는 불리지 않는다. 쓰는 곳은 세션 종료 하나다(4.5).

### 4.4 시계와 타이머

core 는 시계를 읽지 않는다. `Env` 가 매 step 에 `now`(UTC)와 `mono_ms`(단조)를 넣는다. 감시 백오프 대기, 재클릭
이름변경 지연(시스템 더블클릭 시간)은 `Effect::Timer` 로 내보내고 `Msg::Timer` 로 돌아온다. 타이핑 검색 1초, 오버플로 3초
창, 충돌 1분 창, 더블클릭 판정은 `mono_ms` 비교다. 시험은 `Env` 의 값을 바꿔 시간을 민다.

### 4.5 종료 순서

`완전 종료`(`Command::Quit`) → core 가 전역 상태 저장을 내고 `UiAction::QuitEventLoop` 를 낸다 → 이벤트 루프가 끝난 뒤
`main::resident` 가 차례로:

1. 창을 숨긴다. 2. 수명 취소로 두 번째 실행의 인자를 받던 스레드를 끝내고 합류한다. 3. 창 호스트가 창 찾기를 멈춘다.
4. `Exec::shutdown`(단계마다 최대 5초): 업데이트 확인을 놓는다 → **상태 파일의 읽기·쓰기가 다 끝나기를 기다린다**
   (`wait_saved`) → 남은 요청을 모두 취소하고 새 요청을 받지 않는다 → 작업 스레드가 0이 되기를 기다린다 → STA 풀 7개를
   02 §1·06 §10.2 순서로 닫는다. 5. 트레이 아이콘 해제. 6. `main` 이 뮤텍스를 마지막에 놓는다.

세션 종료(`WM_QUERYENDSESSION`)는 창 서브클래스가 응답하기 전에 `Hooks::session_ending` 을 직접 부른다. 다른 창
이벤트와 달리 이벤트 큐를 거치지 않으므로, 이벤트 콜백이 도는 중(메뉴의 루프 안)이어도 불린다. `Host::session_ending` 은
지금의 창 배치와 `Life::SessionEnding` 을 `Runtime::dispatch_now` 로 보내고(4.3 규칙 4), reducer 가 낸 `SaveGlobal` 은 그
자리에서 실행기에 들어간다. 그 뒤 `wait_saved` 로 저장이 디스크에 닿기를 기다리고(최대 5초) 세션 종료를 허락한다.
창 닫기는 숨기기이고 이 순서를 타지 않는다. 업데이트 적용(`지금 설치`)은 실행기가 Velopack 의
업데이터를 "이 프로세스가 끝나기를 기다렸다 적용"으로 띄운 뒤 `Command::Quit` 을 우편함에 넣는다 — 위 순서를 그대로 탄다.

### 4.6 panic

- 실행기 안의 panic → 끝 응답 불변식에 따라 `Failure::Other`.
- UI 스레드의 panic → `Runtime` 이 난 자리에서 `catch_unwind` 로 잡는다. 따로 감싸는 곳은 넷이다: `step`, 투영
  (`view::project` 와 그림 싣기), 동기화(`bridge.sync`), UI 동작 하나하나(창 호스트와 `bridge.run`). 차례 밖에서 도는 호스트
  코드(창 서브클래스의 이벤트·히트 테스트·세션 종료 콜백, 창 찾기 타이머)는 `Runtime::guard` 를 지난다.
- 잡힌 panic 은 `Msg::Life(Panicked{what})` 로 편지함에 들어간다(`what` = 메시지와 난 자리 `파일:줄`) → core 의 충돌
  규칙(1분 5회 이동 창).
  - 살림: 충돌 알림 띠 + `Job::ErrorRecord`. 실행기는 이 작업을 대기열에 넣지 않고 부른 스레드에서 바로 `error.log` 에
    쓴다(06 §11.2: 기록은 동기).
  - 포기: `UiAction::Fatal{entry}`. `Runtime` 은 이것을 투영 뒤로 미루지 않고 곧바로 `set_fatal_exit` 로 받은 함수
    (`window::Host::fatal`)를 부른다 — 투영이 계속 panic 하는 경우에도 닿아야 한다. 호스트는 `error.log` 에 이 항목을
    동기로 쓰고, 트레이 아이콘을 내리고, 종료 코드 3으로 프로세스를 끝낸다.
- 투영이 panic 하면 그 차례의 UI 동작은 버리지 않고 다음 투영 뒤에 실행한다. 동기화나 UI 동작 하나가 panic 해도 나머지
  동작은 실행한다.
- 처리 중 표시(`draining`)는 값 `Turn` 의 수명에 묶여 있다. 차례가 어떻게 끝나든 풀리므로 이후의 `dispatch` 가 편지함에만
  쌓이는 일이 없다.
- 이 길을 지나지 않는 곳: Slint 콜백 안에서 `dispatch` 에 닿기 전에 도는 bridge 입력 코드. `Runtime::guard` 는 공개돼 있다.
- 대가: panic 이 난 step 이 반쯤 바꾼 상태는 되돌리지 않는다(C# 판과 같은 성질). 근거 절 참조.

---

## 5. 상태와 Slint 의 경계

### 5.1 Slint 와 Windows 없이 상태 로직을 시험하는 방법

`App` 과 `step` 과 `view::project` 가 전부 `flexdir-core` 에 있고, 입력은 `Msg`, 출력은 `Vec<Effect>` 와 `AppView`
값이다. `Harness` 는 다음만 한다.

```rust
pub struct Harness { app: App, env: FixedEnv, effects: Vec<Effect> }
impl Harness {
    pub fn input(&mut self, i: Input);
    pub fn command(&mut self, c: Command, t: Target);
    pub fn reply(&mut self, req: CancelKey, r: Reply);        // plays the executor
    pub fn run_compute(&mut self, req: CancelKey);            // runs pure jobs inline
    pub fn advance_ms(&mut self, ms: u64);                    // moves Env::mono_ms / now
    pub fn take_effects(&mut self) -> Effects;                // asserts on what core asked for
    pub fn view(&self) -> AppView;                            // asserts on what the user sees
}
```

C# 의 포트 20여 개와 fake·계약 테스트가 하던 일을 "내보낸 Job 을 보고 Reply 를 넣는" 한 장치가 한다.

### 5.2 Slint 모델을 무엇이 어떻게 채우는가

- 코어가 항목 영역의 **스크롤 위치와 가상화**를 가진다. Slint 쪽 항목 영역은 `ScrollView` 하나다: 내용 크기는 코어가
  준 `content_size`, 자식은 코어가 준 `cells`(보이는 창 + 한 줄 여유) 를 각자 `x, y, w, h` 에 놓는다.
- 스크롤·크기 변화는 `Input::Viewport{tab, viewport}` 로 코어에 간다. 코어는 보이는 창을 다시 계산하고, 그것이 곧 썸네일
  요청 범위다(명세 05 의 "직전에 민 목록과 같으면 밀지 않는다" 는 같은 창이면 투영이 같아서 저절로 성립).
- bridge 는 페인마다 `VecModel<Cell>` 하나를 들고, 투영의 `cells` 가 직전과 다를 때만 내용을 갈아 끼운다(수십~백여 칸).
  탭 줄·툴바·트리 행·설정 행도 같은 방식의 작은 `VecModel` 이다.
- 썸네일·아이콘: core 의 `Pixels`(RGBA 미리 곱함, `Arc<[u8]>`) → bridge 가 `slint::Image::from_rgba8_premultiplied` 로 한 번
  바꿔 포인터 주소로 캐시한다. 보이는 칸이 쓰는 것만 산다.
- 앱 메뉴는 Slint 팝업이 아니라 Win32 네이티브 메뉴다(시제품에서 UI 스레드 `TrackPopupMenuEx` 확인). 체크 표시·방향키
  순환·알려진 폴더 아이콘(`MIIM_BITMAP`)을 OS 가 해 준다.

### 5.3 10만 행에서 무엇이 복사되고 무엇이 공유되는가

| 것 | 개수 | 복사/공유 |
|---|---|---|
| `Entry` (이름·크기·시각·플래그·확장자·문자열 셋) | 10만 | 실행기가 한 번 만든다. 이후 `Arc` 로만 오간다 |
| `Content::entries: Vec<Arc<Entry>>` | 10만 포인터 | core 에 하나 |
| 정렬·대조 작업에 넘기는 스냅숏 | 10만 포인터 | `Vec` 복제 = 참조 수 증가 10만 번(1ms 대). 문자열 복사 없음 |
| `Visuals::thumbs` | 보이는 수 + 결론 난 수 | (이름, 크기, 수정 시각) 키 — 내용이 바뀐 파일은 다시 묻는다. 떠난 줄의 픽셀은 버린다 |
| Slint `Cell` | 보이는 칸(수십~백여) | `Arc<str>` → `SharedString` 복사는 보이는 칸만 |
| `slint::Image` | 보이는 썸네일·확장자 아이콘 | bridge 캐시 |

### 5.4 Slint 위에서 확인된 것 (`prototypes/slint-probe2`, 사람이 직접 눌러 통과)

| 사실 | 쓰는 방법 |
|---|---|
| 코어 소유 가상화가 10만 항목에서 `ListView` 와 구분되지 않게 매끄럽다(자세히·큰 아이콘·타일) | `ScrollView` 의 `content-height` 를 Rust 가 주고 `changed content-y` / `changed visible-width` / `changed visible-height` 에서 Rust 콜백을 부른다. `content-y` 는 0 이하다(위 끝 = `-content-y`). `viewport-*` 는 1.19 에서 deprecated 라 쓰지 않는다. 칸은 고정 개수의 `VecModel` 을 고리로 돌려 바뀐 칸만 `set_row_data` 한다 |
| 창 수준에서 키를 먼저 받을 수 있다 | 바깥 `FocusScope` 의 `capture-key-pressed`. 주소칸에 포커스가 있어도 `Ctrl+L`·`Ctrl+W`·`F6`·`Tab` 이 온다 |
| 텍스트 상자가 편집 키를 스스로 먹는다 | `Delete`·`Backspace`·`Ctrl+A/C/V/X`·방향키·`Home/End` 는 바깥 `key-pressed` 로 올라오지 않는다. bridge 는 텍스트 상자가 먹지 않은 키만 `command::handles`/`Input::Key` 로 넘긴다. 이름 편집기 행은 명세 표의 삼킴 목록 전부를 그대로 담고, 그중 텍스트 상자가 먹는 키의 행은 실제로는 불리지 않는다 |
| 한글 조합 중 `Enter` 한 번이 글자 확정과 `accepted` 를 함께 낸다 | 이름 편집 확정에 별도 처리가 필요 없다 |
| 목록에 포커스가 있을 때 한글 글자가 키 이벤트로 온다 | 타이핑 검색이 한글을 받는다 |
| 키 이벤트에는 만들어진 글자와 수정키만 있고 물리 키가 없다. `Ctrl+Shift+1` 은 `!`(U+0021)로 온다 | `KEYMAP` 의 숫자 조합(`Ctrl+Shift+1~4`)을 Slint 글자로 맞추면 자판 배열에 묶인다. bridge 가 창 서브클래스에서 `WM_KEYDOWN`/`WM_SYSKEYDOWN` 의 가상 키 코드를 받아 두고, `Chord` 는 그 가상 키 + 수정키로 만든다. Slint 의 글자는 타이핑 검색에만 쓴다 |
| `slint::KeyEvent` 는 공개 타입이 아니다 | `.slint` 안에서 `{ text, ctrl, alt, shift, meta }` 구조체로 풀어 Rust 로 넘긴다 |
| 요소의 창 기준 좌표를 읽을 수 있다 | `absolute-position` 과 `width/height` 를 루트의 `out property` 로 낸다. OLE `DragOver` 의 화면 좌표는 `ScreenToClient` → `scale_factor()` 로 나눠 논리 픽셀로 바꾼다 |
| 닫기=숨기기 뒤에도 같은 `HWND` 가 남는다 | `on_close_requested` 가 `HideWindow` 를 돌려주고 `run_event_loop_until_quit` 로 돈다. 드롭 대상 등록과 창 서브클래스는 다시 붙일 필요가 없다 |
| 트레이 아이콘·메뉴와 테마 변경 감지가 UI 스레드에서 된다 | 숨은 창 + `Shell_NotifyIconW`, 창 프로시저에서는 `upgrade_in_event_loop` 로 넘긴다. `SetWindowSubclass` 로 `WM_SETTINGCHANGE` 의 `ImmersiveColorSet` 을 받는다 |
| `Path { commands: <문자열 속성> }` 가 컴파일된다 | 툴바 아이콘을 목록 모델의 경로 문자열로 그린다. 런타임에 다시 그려지는지는 사람이 보지 않았다 |
| `slint!` 매크로는 `#[edition = "1.19"]` 가 없으면 deprecated 경고를 낸다 | 모든 `.slint` 진입점에 edition 을 적는다 |
| 최대화하지 않은 창을 배율이 다른 모니터로 옮기면 winit 이 `WM_DPICHANGED` 를 받아 논리 크기가 같게 창 크기를 바꾸고(150% 의 1920×1200 ↔ 100% 의 1280×800), Slint 가 새 배율로 다시 배치한다. 최대화한 창은 옮긴 뒤에도 이전 모니터의 픽셀 크기로 남는다(120 DPI → 96 DPI 에서 작업영역을 넘거나 못 채운다). 여기까지는 시제품이 아니라 별도 데스크톱 실제 창 시험(`real_window.rs`)으로 확인했다. 원인은 winit 이 최대화한 창에서 OS 가 제안한 사각형을 버리고 이전 클라이언트 크기를 쓰는 것이다. 이것은 소스(winit 0.30.13 `WM_DPICHANGED` 의 `allow_resize`)로 확인했다 | 창 서브클래스는 최대화한 창의 `WM_DPICHANGED` 에서 winit 이 배율을 바꾼 뒤 창을 OS 가 제안한 사각형에 놓는다. `WM_NCCALCSIZE`·`WM_GETMINMAXINFO` 는 다루지 않는다. 타이틀바 판정은 물을 때마다 `scale_factor()` 와 창에서 읽고, 끌기 거리는 `PlacementChanged` 때 배율을 다시 본다. 최대화한 창의 배율 변화는 창 위치를 옮기는 메시지로만 시험했고, Win+Shift+방향키나 끌기로 옮기는 경우는 확인하지 않았다 |
| 소프트웨어 렌더러는 `Image` 를 칸 크기로 줄일 때 행과 열을 통째로 건너뛴다. 120 DPI 프로세스의 시스템 이미지 리스트는 20·40·60·256 px 이라, 20 px 아이콘을 96 DPI 모니터의 16 px 칸에 그리면 테두리 줄이 빠진다. 별도 데스크톱 실제 창 캡처로 확인했다 | 그림은 창이 있는 모니터의 픽셀 크기로 요청한다(`viewmode::picture_px` = 뷰의 아이콘 크기 × `Input::DisplayScale`). 배율이 바뀌면 아이콘을 새 크기로 다시 받고, 썸네일 판정은 보기 모드가 바뀔 때처럼 그대로 둔다. 셸은 실제 크기가 요청 이상인 가장 작은 리스트에서 받아 면적 평균으로 요청 크기에 맞춘다(`shell_info::fit`) |
| 창은 CPU 가 그린다(소프트웨어 렌더러). 실행 파일에 GPU 렌더러가 들어 있지 않고 OpenGL 을 싣지 않는다. 그리기는 바뀐 영역만 한다: softbuffer 의 Win32 버퍼는 한 번 내보낸 뒤 나이가 1이라 렌더러가 버퍼를 다시 쓰고, 내보낼 때 바뀐 사각형만 창에 옮긴다(`i-slint-backend-winit` 1.19.1 `renderer/sw.rs`, softbuffer 0.4.8 `backends/win32.rs`). 소스로 확인했다 | `main` 이 `BackendSelector` 로 `winit` 백엔드와 `software` 렌더러를 고른다. `SLINT_BACKEND` 는 읽지 않는다. 별도 데스크톱 최대화 창(2560×1528, 144 DPI), 2만 항목을 휠로 넘길 때 한 번 그리는 데 든 시간의 중앙값은 1분할 6~8 ms, 4분할 2 ms 안팎이다(바뀐 페인만 다시 그린다). 측정마다 400 ms 넘는 그리기가 한두 번 있었고(GPU 렌더러를 넣은 판의 소프트웨어 렌더러에서도 같았다) 원인은 확인하지 않았다 |
| Slint 의 winit 백엔드는 Windows 에서 모든 창을 `with_transparent(true)` 로 만든다(`no-frame` 과 상관없다, `WinitWindowAdapter::window_attributes`). winit 은 투명 창에만 빈 영역의 `DwmEnableBlurBehindWindow` 를 건다(winit 0.30.13 `window.rs` `on_create`). 소스로 확인했다 | `main` 이 `with_winit_window_attributes_hook` 으로 창을 불투명하게 만든다(slint 의 `unstable-winit-030`, 판은 `=1.19.1` 로 고정). 배율이 다른 모니터로 옮기면 창 대부분이 비치고 띠 하나만 그려진다는 신고가 있었고 자동으로 재현하지 못했다. Slint 의 `WM_ERASEBKGND` 서브클래스는 소프트웨어 렌더러에서 아무것도 칠하지 않고(`presentation_may_use_transparency` 가 기본값 거짓), winit 의 창 클래스에는 배경 붓이 없다. 그래서 창이 커진 직후 새로 드러난 곳은 다음 그리기까지 칠해지지 않는다(별도 데스크톱에서 `WM_SIZE` 뒤 `WM_PAINT` 까지 4~9 ms). 불투명 창에서 그곳이 화면에 어떻게 보이는지는 확인하지 못했다 |

코어 가상화가 통과했으므로 사용자 정의 `slint::Model` + 개별 행 알림 경로는 쓰지 않는다.

---

## 6. 명령 구조와 확장 시나리오

### 6.1 한 장으로

```
Key/Button/Menu ──> Command ──> commands::run ──> update/<area>.rs ──> Effect::Io / Ui
     ^                  │                                                    │
     └── KEYMAP / TOOLBAR / *_MENU rows (command.rs) ── view::project ────────┘ (tooltips, enabled, checked)
```

### 6.2 확장 네 가지 — 건드리는 파일

**(1) 단축키·툴바 버튼·메뉴 항목이 있는 새 명령** (예: "경로 복사")
| 파일 | 하는 일 |
|---|---|
| `crates/flexdir-core/src/command.rs` | `Command` 변형, `spec()` 갈래(라벨·아이콘·활성 조건·재진입), `KEYMAP` 행, `TOOLBAR` 행(접힘 순번), `MORE_MENU`/`TAB_MENU` 행 |
| `crates/flexdir-core/src/update/commands.rs` | 빠짐없는 `match` 에 그 변형의 갈래 하나 |
| `crates/flexdir-core/src/update/files.rs` (그 명령의 영역) | `commands::run` 에서 부르는 처리 함수 |
| (새 종류의 입출력이 필요할 때만) `core/src/effect.rs`, `flexdir-win/src/<x>.rs`, `flexdir/src/exec.rs` | `Job`/`Reply` 한 쌍, 실행 함수, 배치 표 한 줄 |

**3개 파일**(`command.rs`, `update/commands.rs` 의 빠짐없는 `match` 갈래, 영역 파일. 새 입출력이면 6개). `.slint` 는 0개 — 툴바·메뉴·툴팁은 표에서 그려진다. 시험: `crates/flexdir-core/tests/` 에 하나.

**(2) 다섯 번째 뷰 모드** (예: "작은 아이콘")
| 파일 | 하는 일 |
|---|---|
| `crates/flexdir-core/src/viewmode.rs` | `ViewMode` 변형, `VIEW_MODES` 행(칸 크기·간격·채움 방향·아이콘 크기·JSON 이름·옛 앱용 대체 이름) |
| `crates/flexdir/ui/cells/small-cell.slint` (새 파일) | 칸 하나의 모양 |
| `crates/flexdir/ui/item-area.slint` | `cell_template` 이름으로 고르는 갈래 한 줄 |
| (단축키를 줄 때) `crates/flexdir-core/src/command.rs` | `KEYMAP` 행 `Ctrl+Shift+5` |

**3개 파일**(+ 단축키 1). 툴바의 뷰 모드 버튼과 `···` 의 `보기 모드` 하위 메뉴는 `BarItem::ViewModes` 가 `VIEW_MODES` 를
펼쳐 만들고, 분류 메뉴 활성 조건, 방향키·쪽 이동·적중 판정·사각형 선택·보이는 범위, 썸네일 요청 크기도 표에서 나오므로
손대지 않는다.
호환 함정: C# 판은 `view-state.json` 의 모르는 `mode` 이름 하나로 **파일 전체**를 버린다(02 §19.5). 그래서 행에
`legacy_json` 을 두고 새 모드는 `"mode": "<옛 이름>"` + `"modeEx": "<새 이름>"` 로 쓴다. 롤백한 사용자는 가장 가까운 옛
뷰로 보고 다른 기억은 잃지 않는다. 읽을 때는 `modeEx` 가 있으면 그것이 이긴다. 규칙은 `persist::view_state` 한 곳.

**(3) 새 위치 종류** (예: 압축 파일 안 보기)
| 파일 | 하는 일 |
|---|---|
| `crates/flexdir-core/src/location.rs` | 비공개 `Kind` 에 변형, 파싱·표시형·부모·이름·`caps()`(쓰기 불가, 감시 없음, 도구 불가)·`provider()` 갈래 |
| `crates/flexdir-win/src/source/archive.rs` (새 파일) | 열거·단건 조회. 감시는 즉시 정상 종료 |
| `crates/flexdir-win/src/source/mod.rs` | `provider()` 라우팅 한 줄 |

**3개 파일.** 복사·이름변경·삭제·새 폴더·도구 버튼은 `caps()` 를 보는 활성 조건이 이미 막는다. 열린 질문: 표시 경로를
다시 파싱하는 규칙(`C:\a.zip\sub` 이 폴더 `a.zip` 아래 `sub` 인지 압축 안인지)과 `view-state.json` 폴더 키를 어떻게 쓸지는
사용자가 정할 일이다(9절 열린 질문).

**(4) 새 설정 항목**
| 파일 | 하는 일 |
|---|---|
| `crates/flexdir-core/src/settings.rs` | `Settings` 필드와 기본값, `SETTINGS` 행(JSON 키·위젯·읽기/쓰기·`Reaction`), `PANEL` 의 자리 |
| 그 설정을 쓰는 영역 파일 하나 (예: `update/listing.rs`) | 값을 읽는 곳 |

**2개 파일.** `settings.json` 읽기·쓰기와 설정 화면의 행은 표에서 나온다(02 §19.3 함정 "저장 레코드·저장·읽기 셋을 함께
고쳐야 한다" 가 구조로 사라진다). 값이 바뀔 때 모든 탭에 퍼뜨려야 하면 `Reaction` 의 기존 값 하나를 고르거나 새 값을
`update/settings.rs::react` 에 하나 더한다. 호환: C# 판은 모르는 필드를 무시하므로 롤백해도 안전하다.

**(덤) 새 패널** (예: 미리보기): `state.rs` 에 상태 구조체, `msg.rs` 에 하위 열거형, `update/preview.rs`, `view/preview.rs`,
`ui/preview.slint`, `ui/main.slint` 의 자리 한 줄 — 새 파일 셋 + 기존 파일 셋.

### 6.3 명세의 "불확실한 것" 을 한 곳에서 고치는 자리

건마다 `core::policy` 의 함수 하나가 결정을 들고, 아래 표의 자리가 그 함수를 부른다. 어느 쪽으로 정하든 `policy.rs` 의 함수 하나와 그 시험 하나만 바뀐다. 이 설계는 기본값으로 **현재 동작**을 옮겨 두고, 사용자가 정한 쪽으로 한 줄을 바꾼다.
**예외 두 행**(05 불확실 1, 13 — 표에 "예외" 로 표시)은 구조상 기본값이 현재 코드가 아니라 코드 주석의 결정 쪽이 된다.

| 명세 · 항목 | 고치는 자리 |
|---|---|
| 현재 앱의 상태표시줄이 늘 비어 있음 (`design/behavior-decisions.md` A-1) | `view::status_bar` 한 함수 |
| 03 불확실 1·2·9 · 늦춤이 새로 고침으로 안 풀림 / 여유 공간 안 지움 / 이름변경 대상이 폴더 이동 후에도 남음 | `update::nav::begin_open` 의 `OpenReason` 별 초기화 목록 |
| 03 불확실 3 · 주소 파싱 오류의 `Error` 상태가 눌러붙음 | `update::nav::on_address_rejected` |
| 03 불확실 4 · 접힌 그룹을 건너뛰는 조작과 안 건너뛰는 조작 | `policy::only_arrow_moves_skip_collapsed_groups` — `update::input` 의 방향키 이동은 "밟을 수 있는 항목", 나머지 조작은 이 함수가 고른 범위를 쓴다 |
| 03 불확실 8 · 감시 적용 중 사용자 선택이 덮임 | `update::watch::apply_reconciled` |
| 03 불확실 13 · 잘라내기 후 같은 폴더 붙여넣기 | `policy::paste_of_cut_into_its_own_folder_runs` (`update::files` 의 붙여넣기 응답이 부른다) |
| 03 불확실 19 · 같은 폴더 다시 읽기가 주소 입력을 닫음 | `begin_open` 의 초기화 목록(위와 같은 자리) |
| **예외** 05 불확실 1 · 스크롤바 누름이 빈 곳 클릭으로 읽힘 | 구조상 스크롤바 누름은 항목 영역 입력(`Input::Pointer`)으로 오지 않는다(주석의 결정, `Input::Pointer` 문서 주석). 뷰포트 밖 점은 `update::input::hit` 이 `Outside` 로 버린다. 현재 코드 동작을 원하면 그 갈래 하나 |
| 05 불확실 2 · 이름 편집 중 `Ctrl+L`·`Alt+D`·창 단축키가 샘 | `policy::name_editor_lets_shortcuts_through` (`command::route_from` 이 부른다) |
| 05 본문 3-3 · 주소 편집 Esc 가 친 글자를 되돌리지 않음 | `policy::address_escape_restores_path` (`update::input::end_address_edit`) |
| 05 불확실 8·10 · 설정 화면에서 Esc·창 단축키·Tab | `KEYMAP` 의 `Zone::Settings`·`Zone::Address` 행들 |
| 05 불확실 4 · 탭 줄 휠의 정수 나눗셈 | `tabstrip::wheel` |
| **예외** 05 불확실 13 · 트리를 접은 채 페인 스플리터를 끌면 트리 폭 120 | 구조상 생기지 않는다(트리 폭은 트리 스플리터 끝에서만 `Input::TreeWidth` 로 온다). 재현을 원하면 `update::workspace::splitter_end` 한 줄 |
| 04 불확실 6 · 빈 페인을 빼면 뒤 페인이 앞 슬롯으로 당겨짐 | `persist` 로 가는 `lifecycle::global_shape` |
| 04 불확실 10 · 충돌 문구의 예외 이름 | `update::lifecycle::crash::describe` (panic 위치 `파일:줄` 을 기본값으로) |
| 06 불확실 1·2 · 최소화 창 재활성화 / 포그라운드 | `bridge` 의 `UiAction::PresentWindow` 실행 함수 / `win::instance::send` 의 `AllowSetForegroundWindow` 한 줄 |
| 01 불확실 4 · 수정 날짜 그룹과 모르는 시각 | `item::group_label` 의 `None` 갈래 |
| 02 불확실 1 · JSON 출력 세부 바이트 | `persist::json::write` |

---

## 7. 저장 파일 호환

### 7.1 전략

- **읽기는 관대하게, 쓰기는 옛 앱이 읽을 수 있게.** 바이트까지 같은 출력은 golden 시험이 싸게 얻어지는 곳에서만 한다.
- 형식 규칙은 전부 `flexdir-core::persist` 의 순수 함수다(`bytes -> 도메인`, `도메인 -> bytes`). 파일 다루기(경로,
  `.tmp` 에 쓰고 덮어쓰며 옮기기, `.bak` 으로 옮기기, 덧붙이기)는 `flexdir-win::files` 다.
- 위치: `%APPDATA%\flex-dir\` (`SHGetKnownFolderPath(FOLDERID_RoamingAppData)` + `flex-dir`). 경로만 정하고 만들지 않는다.

| 파일 | 읽기 | 깨졌을 때 | 쓰기 |
|---|---|---|---|
| `settings.json` | `SETTINGS` 표가 필드별로 판정 | `.bak` 으로 덮어쓰며 옮기고 기본값 | 전체, `.tmp` → 교체, 조작마다 즉시 |
| `favorites.json` | 경로가 안 읽히는 항목만 건너뜀, 빈 라벨 → 폴더 이름 | `.bak` 으로 옮기고 빈 목록 | 전체, `.tmp` → 교체 |
| `view-state.json` | 매번 파일 전체를 다시 읽음(캐시 없음) | 빈 문서(다음 저장이 덮어씀) | 읽고-고치고-쓰기를 **한 작업자**가 차례로(`flexdir::exec` 의 저장 큐) |
| `usage.log` | 마지막 줄 앞 10자 | 손상 줄 무시 | 하루 한 줄 덧붙이기, 실패 삼킴 |
| `error.log`, `perf.log` | — | — | 덧붙이기. `error.log` 의 치명 항목은 동기, `perf.log` 는 한 번에 하나씩 |

### 7.2 .NET 고유 규칙을 다루는 법

| 규칙 | 처리 |
|---|---|
| 폴더 키 = 내부 값의 `ToUpperInvariant`, 확장자 `ToLowerInvariant`, `OrdinalIgnoreCase` 비교·해시 | 표가 **셋**이다 — `UPPER`(대문자화: 폴더 키·그룹 라벨·타이핑 검색), `LOWER`(소문자화: 확장자), `FOLD`(대소문자 무시 접기: 비교·동등성·해시). .NET 은 셋에 같은 표를 쓰지 않는다: `FOLD` 는 `UPPER` 와 BMP 에서 U+017F(ſ) 하나, 보조 평면에서 Garay U+10D70–U+10D85 가 다르다. `tools/dump-casemap.ps1`(PowerShell, 인라인 C#. 태그 `v1.0.1` 에 있다)이 .NET 의 실제 결과를 코드 포인트 전체(0–10FFFF)에 돌려 `casemap_table.rs` 를 만들고, 생성 파일 머리에 뽑은 런타임(.NET 판·Windows 빌드·icu.dll 판)이 적힌다. 접기는 코드 포인트 단위(서로게이트 쌍은 한 코드 포인트)이고 평면·길이를 바꾸지 않으며, 접은 뒤 비교는 코드 포인트 순서다(마지막 동률 깨기만 UTF-16 코드 단위 순서). Rust 의 `char::to_uppercase` 는 전체 매핑이고 유니코드 판이 달라 쓰지 않는다 |
| JSON 읽기 (System.Text.Json 기본) | 속성 이름 대소문자 구분, 모르는 필드 무시, 주석·후행 쉼표·타입 불일치 = 파일 전체 실패, BOM 허용, `\uXXXX`·짝 없는 서로게이트 이스케이프 허용(`json::Value::String` 이 UTF-16) |
| 열거형 읽기 | 필드마다 다름: 설정 `startMode`·`theme` = 이름(대소문자 무시) 또는 숫자 문자열, `terminalPreset` = 정의된 값만, 뷰 상태 `mode`·`key` = 이름(대소문자 무시)·정수, 모르는 이름 = 파일 전체 실패. 표의 행마다 디코더를 둔다 |
| 전역 상태 검증 | 비율이 (0,1) 밖이면 전역 전체를 기본값, 페인 수는 1~4 로 자름, 옛 `leftTabs`/`leftFolder` 이전 규칙(02 §19.5 표 13행)을 `ViewStateDoc::global` 에 그대로 |
| JSON 쓰기 | 들여쓰기 2칸, `": "`, CRLF, `null` 필드도 씀, 숫자는 .NET 모양(`220`, `0.5`), 비ASCII·`"'<>&+` 는 `\uXXXX`. 옛 앱이 읽는 데는 필요 없지만 golden 시험이 바이트 비교로 단순해지므로 쓴다. 어긋나도 호환은 깨지지 않는다 |
| 새 뷰 모드 | `mode` 에 옛 이름 + `modeEx` (6.2-(2)) |
| 날짜 형식(`yyyy-MM-ddTHH:mm:sszzz`) | `persist::logs` 가 직접 만든다(문화권 무관) |
| 목록의 날짜·숫자 형식(`N0`, `N1`, 짧은 날짜/시간) | `win::locale` 이 OS 에서 문화권 값을 읽어 `Culture` 로 넘기고 core 가 .NET 형식 문자열 부분집합을 해석한다. ICU 와 NLS 중 어느 값이 지금 앱과 같은지는 열린 질문 |

---

## 8. 시험 전략

### 8.1 자동

| 층 | 무엇 | 어디서 | 명세 규칙이 옮겨지는 방식 |
|---|---|---|---|
| 1. 도메인 표 | 위치 파싱, 자연 정렬, 비교, 그룹 라벨, 형식, 오류 문구, 변경 묶음, 대조, 백오프, 히스토리, 선택, 기하(이동·쪽·적중·사각형), 탭 줄 폭, 툴바 접기, 분할 배치, 창 맞춤 | `flexdir-core/tests/s01_*.rs` … 명세 절 번호를 파일 이름에 둔다 | 명세의 표를 `const CASES: &[(입력, 기대)]` 로 그대로 옮기고 한 반복문으로 본다. 표의 행이 곧 시험의 행 |
| 2. 시나리오 | 열기·낡은 결과·감시·오버플로 늦춤·탭·분할·MRU·복원·저장 모양·명령 활성 조건·포인터 상태 기계·타이핑 검색·충돌 한도·`FirstItem` 계측 | `flexdir-core/tests/s03_*.rs`, `s04_*.rs`, `s05_*.rs`, `s06_*.rs` + `Harness` | 명세의 "테스트가 고정한 예" 표가 Msg 순서와 기대 투영으로 옮겨진다 |
| 3. 저장 형식 | 네 파일의 읽기·쓰기 | `flexdir-core/tests/persist_*.rs` + `fixtures/` | 고정 파일: (a) C# 테스트에 있는 입력 문자열, (b) **C# 판이 지금 쓰는 출력** — 구현 3단계에서 기존 `JsonViewStateStore`·`JsonSettingsStore` 로 상태 조합 수십 개를 써 둔다, (c) 사용자의 실제 `%APPDATA%\flex-dir` 파일 사본(사용자 허락 후, 경로는 가림) |
| 4. 대소문자 표 | `.NET` 표와 같은가 | `tools/dump-casemap.ps1` 이 함께 낸 검증 목록(`tests/data/casemap_samples.txt`) | 표에서 무작위 1만 개 + 명세 고정 사례(`atmp` < `_tmp` 등) |
| 5. 실행기 | 임시 폴더 열거·감시·단건 조회, 공유 목록 라우팅, 유형 이름·아이콘이 비지 않음, 클립보드 왕복(`fWide`·이중 NUL), 파일 조작(%TEMP%), 도구 탐지 순서, 단일 인스턴스 파이프 형식(C# 클라이언트 ↔ Rust 서버) | `flexdir-win/tests/` (Windows 에서만) | 명세 02 의 테스트 고정값 |

`flexdir-core` 시험은 Linux 에서도 돈다. `flexdir-win` 과 `flexdir` 시험은 Windows 에서 돌렸다고 말할 수 있을 때만 통과로 적는다.

끝내기 전 확인 명령:
```
cargo build --release --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pwsh -File scripts/check-structure.ps1   # core 의존성에 slint|windows 없음, .slint 콜백은 root 로 넘기기만
```

### 8.2 화면·입력·shell 의 자동 시험

시험은 전부 자동으로 돈다. 사람에게 눌러 보라고 넘기지 않는다. 수단은 `prototypes/ui-test-probe` 에서 실물로 가렸다.

| 수단 | 시험하는 것 | 지킬 것 |
|---|---|---|
| 창 없는 Slint 시험 백엔드 (`i-slint-backend-testing`, slint 와 같은 판으로 고정) | 요소 찾기, 클릭·더블클릭, 키 라우팅(창이 먼저 받는 키와 텍스트 상자가 먹는 키), 텍스트 편집, 휠 스크롤과 코어 가상화, 포커스 영역, 닫기=숨기기, 소프트웨어 렌더러 스냅숏의 픽셀 | 스레드마다 백엔드를 세우고 `window().set_size` 를 먼저 부른다(보이는 크기가 0이면 가상화가 돌지 않는다). 이벤트를 보낸 뒤마다 `mock_elapsed_time` 을 부른다(`changed` 처리기와 `if`·`for` 생성이 그 안에서 돈다). UI 시험의 대부분이 여기다 |
| 별도 데스크톱의 실제 창 (`CreateDesktopW` → 그 데스크톱에 앱 생성 → 시험 스레드 `SetThreadDesktop`) | UI Automation 으로 이름·값 읽기와 `Invoke`·`SetValue`, `PrintWindow` 픽셀, 게시 메시지 마우스·글자 키, `WM_CLOSE` 뒤 같은 `HWND` 가 남는지 | 사용자의 데스크톱에서 UIA 로 조작하면 앱이 전경을 가져간다 — 실제 창 시험은 별도 데스크톱에서만 돌린다. 화면 밖 위치의 창은 그려지는지가 일정하지 않으므로 픽셀 시험에 쓰지 않는다. 띄운 프로세스는 Job object 에 넣어 시험이 죽어도 함께 죽게 한다 |
| shell 직접 호출 | 실제 shell `IDataObject` 로 우리 `IDropTarget` 의 `DragEnter`·`DragOver`·`Drop` 을 마우스 없이 호출, `QueryContextMenu` + `GetCommandString` 으로 메뉴를 띄우지 않고 동사 열거, `DROPFILES` 인코딩 왕복 | shell 확장이 시험 프로세스에 실리므로 제한 시간을 둔다. `InvokeCommand` 는 부르지 않는다 |
| 임시 폴더 상대의 실제 Win32 | 열거·감시·단건 조회·원자적 쓰기·STA 큐 | 스레드 합류와 대기에 제한 시간을 둔다 |

실제 실행 파일을 띄우는 시험은 사용자가 쓰는 flex-dir 과 섞이지 않게 **격리 스위치** 넷을 환경 변수로 건다. 시험만 건다
(`main.rs` 의 `test_only`).

| 환경 변수 | 하는 일 |
|---|---|
| `FLEXDIR_TEST_STATE_DIR` | `%APPDATA%\flex-dir` 대신 쓸 상태 폴더(절대 경로) |
| `FLEXDIR_TEST_INSTANCE_NAME` | 제품의 것 대신 쓸 단일 인스턴스 이름(뮤텍스와 파이프) |
| `FLEXDIR_TEST_NO_TRAY_ICON` | 트레이의 숨은 창은 만들되 알림 영역에 아이콘을 올리지 않는다 |
| `FLEXDIR_TEST_QUIT_EVENT` | 이름 붙은 이벤트. 신호하면 트레이 메뉴의 `완전 종료` 와 같다 |

별도 데스크톱 시험이 지킬 것 몇 가지가 더 있다. 시험 프로세스를 DPI 인식으로 만든다 — 아니면 OS 가 앱 창의 사각형·캡처·
UIA 좌표를 96 DPI 로 줄여서 준다. UIA 의 기본 동작은 요소에 따라 `Invoke`·`Toggle`·`Select` 로 갈린다(체크되는 버튼은
`Toggle`, 선택되는 행은 `Select`). 타이틀바의 판정은 창에 `WM_NCHITTEST` 를 보내 묻고, 수정키가 낀 단축키는 그 데스크톱의
입력 스레드와 키 상태를 잠깐 공유해 키 메시지로 보낸다.

실제 창 시험은 제품과 같은 소프트웨어 렌더러로 띄우고, `PrintWindow` 로 픽셀을 본다. 배율이 다른 모니터로 옮기는 시험은 창 사각형·클라이언트
영역·DPI·UIA 사각형(탭과 첫 행이 새 배율의 자리에 있는지)·`WM_NCHITTEST` 로 본다. 이 시험은 배율이 다른 모니터가 둘 이상일 때만
돌고, 아니면 `건너뜀` 을 출력한다. 별도 데스크톱은 DWM 이 합성하지 않는다(화면 DC 의 `BitBlt` 가 실패한다). 창이 합성된 모습,
뒤가 비치는지는 거기서 볼 수 없다. `PrintWindow` 캡처의 알파는 창이 투명할 때도 전부 불투명으로 나와 투명 여부를 가리지 못한다.
창 크기를 키운 직후의 캡처에는 검은 영역이 몇백 ms 남는 때가 있다(투명 창과 불투명 창이 같다). 그때도 앱은 `WM_SIZE`
뒤의 `WM_PAINT` 에서 창 전체를 갱신 영역으로 받았다. 그 검정이 실제 화면에도 남는지는 확인하지 못했고, 시험하지 않는다.

사용자의 화면을 건드리는 시험 — 전경 `SendInput`, 실제 클립보드 왕복 — 은 환경 변수로만 켜고 기본 실행에서는 돌지 않는다.
`SendInput` 은 입력 데스크톱에서만 동작해 별도 데스크톱에서 쓸 수 없다. 그래서 단축키 판정은 `(가상 키, 수정키) -> Command` 인 core 의
순수 함수로 두고 표로 시험하며, 진짜 입력 경로에 기대는 부분을 창 서브클래스가 가상 키와 수정키를 읽는 몇 줄로 줄인다.

`.slint` 가 지킬 것:
- 시험이 만지는 요소에는 `accessible-id` 를 준다. UIA 의 AutomationId 가 되고 시험 백엔드에서도 그것으로 찾는다.
- 직접 만든 목록 행은 `accessible-role: list-item` 과 클릭과 같은 일을 하는 `accessible-action-default` 를 둔다.
- 포커스 영역 같은 판정 값은 루트의 `out property` 로 낸다.
- `init` 에서 포커스를 가져가는 요소는 포커스 표시를 `init` 안에서 직접 세운다. 그 경우 `changed has-focus` 는 불리지 않는다.
- 키를 받는 `FocusScope` 는 늘 보이게 둔다. 숨은 요소는 포커스를 잃는다.
- 콜백 로직은 Rust 함수 하나에 두고 앱과 시험이 같은 함수를 부른다.
- 화면 크레이트의 `.slint` 와 그 배선은 `windows` 없이 컴파일되게 나눈다. 창 없는 시험이 어느 OS 에서나 돈다.
- `SLINT_EMIT_DEBUG_INFO=1` 을 `.cargo/config.toml` 에 둔다(한정 id 로 요소를 찾는 데 필요하다).

자동으로 확인하지 못하는 것: 한글 IME 조합과 확정, 탐색기와의 실제 끌어 놓기 루프, shell 컨텍스트 메뉴를 실제로 띄워 고르기와
오너드로 하위 메뉴의 글자, 트레이 우클릭 메뉴에서 고르기, 스크롤·재클릭 타이밍의 조작감, 다중 모니터 배치, 화면에 합성된
창의 모습(특히 서로 다른 GPU 에 붙은 모니터 사이로 옮긴 창), 마우스로 끄는 실제 이동 루프, 기존 설치본의 자동
업데이트. 이 항목들은 통과로 적지 않고 "확인하지 못했다"로 적는다.

---

## 9. 구현 순서

가장 불확실한 것부터. 단위마다 끝에 검증이 있다.

1. **Slint 프로브 2** (`prototypes/slint-probe2`) — 끝났다. 결과는 5.4 표.
2. **업그레이드 경로 프로브** — 빈 창만 띄우는 Rust 실행 파일(velopack 부트스트랩 첫 줄, 뮤텍스·파이프)을 `flexdir.exe` 로
   빌드하고 포장 스크립트가 `FlexDir.Host.exe` 로 이름을 바꾼 뒤 `vpk pack --packId flex-dir --mainExe FlexDir.Host.exe` 로
   0.9.5-probe 로 묶어 **로컬 피드**에서 0.9.4 설치본을 갱신한다. → 검증: 사람이
   (a) 갱신 후 시작 메뉴 바로가기로 Rust 판이 뜨고 (b) `%APPDATA%\flex-dir` 파일이 그대로이며 (c) 옛 C# 두 번째 실행 → Rust 상주,
   Rust 두 번째 실행 → C# 상주가 각각 인자를 전달하는지 본다. 포장 세부(06 불확실 9)를 여기서 확정한다.
3. **텍스트·위치·정렬** — `tools/dump-casemap.ps1` 로 표 생성, `text`, `location`, `sort`. → 검증: 01 §0·§1·§2·§5·§6 표 시험 통과.
4. **저장 형식** — C# 판이 아직 빌드되는 동안 고정 파일을 뽑아 두고 `persist` 를 쓴다. → 검증: 고정 파일 읽기 전부 통과,
   쓰기 → C# 판의 저장소가 읽어 같은 값(작은 C# 검증기 한 번).
5. **나머지 도메인** — `item`(형식·그룹·묶음·대조·diff), `backoff`, `history`, `selection`, `viewmode`, `tabstrip`, `layout`.
   → 검증: 해당 명세 표 시험.
6. **탭 하나의 reducer** — 열기·배치·끝·실패·NotFound 상위·감시·대조·늦춤. → 검증: 03 §2·§4·§5 시나리오 시험.
7. **실행기 핵심과 첫 화면** — `sta`, `source`, `watch`, `stat`, `shell_info`, `runtime`, `exec`, `bridge`, 자세히 뷰 하나.
   → 검증: `flexdir-win` 시험 + 사람이 실제 폴더와 10만 항목 폴더를 열어 본다. `perf.log` 의 `FirstItem` 이 150ms 안인지.
8. **입력** — 키 맵 전체, 포인터 상태 기계, 사각형 선택, 타이핑 검색, 이름 편집. → 검증: 05 마우스·키 표 시험 + 사람.
9. **파일 조작** — 클립보드, `IFileOperation`, shell 메뉴, 끌어내기·놓기, 항목 실행. → 검증: 실행기 시험 + 사람(메뉴·끌기).
10. **탭·분할·복원·저장** — 04 §1~§6. → 검증: 시나리오 시험 + 실제 `view-state.json` 으로 복원 확인.
11. **트리·설정·테마·업데이트·충돌·트레이·창** — 04 §7~§12, 06. → 검증: 시나리오 시험 + 사람.
12. **넘기기** — 0.9.4 보다 큰 정식 버전으로 같은 피드에 올린다. C# 브랜치는 되돌릴 자리로 남긴다.

---

## 10. 근거

### Problem

C# WPF 판(4계층, 포트 20여 개, fake, 계약 테스트)의 동작을 빠짐없이 Rust + Slint 로 옮기되 구조는 새로 짠다.
모양을 어렵게 하는 제약은 셋이다. (1) **멈추지 않음** — 열거·shell·네트워크는 언제 끝날지 모르고 상당수가 STA 를 요구하며,
돌아온 결과가 이미 떠난 폴더의 것일 수 있다. (2) **10만 항목** — 점진 표시·선택 유지·스크롤 유지를 지키면서 UI 스레드에서
무거운 계산을 하지 않아야 한다. (3) **바이트 호환과 결정 보류** — 옛 사용자의 JSON·폴더 키·단일 인스턴스 이름을 그대로
써야 하고, 명세의 "불확실한 것" 60여 건은 사용자가 정할 때까지 어느 쪽이든 한 곳 수정으로 바뀌어야 한다.
여기에 Slint 의 제약이 겹친다: 위젯 모델이 단일 스레드이고, 프로토타입으로 확인된 것은 HWND 접근·OLE 드롭 대상 교체·
모달 루프 안전·IME·`ListView` 10만 행뿐이다.

### Usage (caller's view)

1절. 호출자는 세 부류다: bridge(`Runtime::dispatch(Msg)` 와 `view::project(&App)` 만 쓴다), 실행기(`Job` 을 받아 `Reply`
를 낸다), 시험(`Harness`). 셋 모두 `App` 내부를 모른다.

### Shape

- **데이터 구조 먼저.** `Arc<Entry>` 목록(불변, UTF-16 이름, 미리 접은 키, 굳은 문자열) + 이름을 키로 한 곁가지 표
  (선택·썸네일) + 탭마다 `Gen`·`rev`. 지배적인 접근 경로 셋을 따라가 봤다: 점진 채움(덧붙이기, O(배치)), 감시 대조(스냅숏
  `Vec<Arc>` 복제 + 작업 스레드 정렬, O(n log n) 을 UI 밖에서), 보이는 창 그리기(산수로 범위 → 수십 칸). 나중에 덧붙일
  색인·캐시가 필요 없다.
- **상태 하나, 작성자 하나** (`per separate-before-serializing-shared-state`). 실행기는 상태를 갖지 않고 데이터를 받아 데이터를
  낸다. 잠금이 필요한 공유 상태는 실행기 안의 프로세스 캐시(유형 이름)와 `SHGetFileInfoW` 관문뿐이고, 각자 주인이 하나다.
- **입출력은 데이터** (`per boundary-discipline`, `per make-operations-idempotent`). `Job`/`Reply` 가 포트 계약의 자리를 차지한다.
  낡은 결과는 돌아온 자리에서 세대로 버리므로, 같은 응답이 두 번 오거나 취소가 늦어도 결과가 같다.
- **기하를 코어가 가진다** (`per model-the-domain`). 고정 칸 크기는 명세가 동작으로 정한 값이라 화면의 사정이 아니라 도메인이다.
- **표 하나가 여러 목록을 낳는다** (`per encode-lessons-in-structure`, design-red-flags "Hand-synced list"). 명령 → 키 맵·툴바·
  메뉴·툴팁, 설정 → JSON 코덱·설정 화면·반응, 뷰 모드 → 툴바 버튼·기하·JSON 이름. `spec()` 이 빠짐 없는 `match` 라 새 변형의
  누락은 컴파일 오류다.
- **인터페이스 깊이.** bridge 가 보는 공개면은 `dispatch`, `project`, `AppView` 셋이고, 그 뒤에 열기 수명주기·세대·대조·
  백오프·MRU·복원 규칙 전부가 숨는다. 실행기의 공개면은 `submit(Effect)` 하나이고, 그 뒤에 스레드 배치·STA·취소 등록부·끝 응답
  보장이 숨는다. C# 판의 포트 20여 개 + 디스패처 + 명령 프레임워크가 하던 조율이 호출자에게 보이지 않는다.
- **하지 않는 것.** core 는 시계·파일·문화권을 읽지 않는다. bridge 는 판단하지 않는다(`if` 는 Slint·Win32 사정에만).
  실행기는 결과를 상태에 쓰지 않는다. Slint 는 상태를 갖지 않는다(포커스·텍스트 커서 같은 위젯 내부 상태만).

### Synthesis decision

세 후보(`opus`, `fable`, `sonnet`)가 서로를 보지 않고 같은 뼈대 — 상태는 UI 스레드 하나가 소유, `step(상태, Msg) -> Effect`
하나, 입출력은 데이터, 낡은 결과는 세대 번호로 한 곳에서 버림 — 에 도달했다. 그 뼈대는 합의로 채택했다.
세부의 바탕은 명세 여섯 파일 전체에 근거한 `opus` 안이고, 교차 심사(`opus`, 이 세션과 다른 계열)도 같은 안을 골랐다
(26 / 14 / 19점). 나머지 두 안은 명세의 절반가량만 읽었다.

다른 안에서 옮겨 온 것:
- `sonnet` 안: `policy` 모듈(불확실한 동작을 한 파일의 이름 붙은 함수로), 세대 올리기와 취소를 한 동작으로 묶기,
  열기 세대와 썸네일 세대 분리, 썸네일 상태 키에 크기·수정 시각 포함.
- `fable`·`sonnet` 안: async 런타임 없이 std 스레드와 채널만 쓰기, 편지함 처리 8ms 상한.
- `fable` 안: 바뀐 영역만 투영, `flexdir-core` 에 `#![forbid(unsafe_code)]`, "명세의 키 맵 표 모든 줄이 명령 표에 있고
  겹치는 키가 없다" 시험, 사용자 정의 `slint::Model` + 개별 행 알림(코어 가상화가 프로브에서 떨어질 때의 대안).

버린 것:
- 분산 등록(`linkme`)으로 명령 하나를 파일 하나로 만들기 — 등록이 링커에 숨고 명령 id 가 문자열이라 오타가 실행 때 드러난다.
  닫힌 `Command` 열거형은 파일이 둘 더 들지만 빠뜨리면 컴파일이 실패한다.
- 메모리 파일시스템 실행기를 시험의 기본으로 두기 — 큰 fake 하나가 된다. `Harness` 가 응답을 직접 넣는 방식을 기본으로 한다.
- 뷰 상태를 메모리 정본으로 두기 — "열 때마다 저장소에서 다시 읽는다"는 현재 동작이 바뀐다.
- 이름·경로를 `String` 으로 들기 — 짝 없는 서로게이트가 든 파일 이름을 잃고 UTF-16 순서 비교가 매번 재인코딩이 된다.

심사가 짚어 본문에 반영한 것: 새 명령은 3파일, 타일 칸 폭은 가변, 감시 놓기·탭 닫기의 `Reply::Released`.
`sketch/` 에 아직 반영되지 않은 것(구현 첫 단위에서 고친다): `Visuals::thumbs` 의 키, `VIEW_MODES` 타일 행의 가변 폭,
`Nav::issue`, `Reply::Released`, `policy` 모듈.

세 안이 모두 다루지 않아 사용자 결정으로 넘기는 것: 비동기 명령의 "실행 중" 표시를 언제 푸는가(명세 03 §2.8),
첫 활성화가 실패하면 창 없이 트레이 아이콘만 남는 동작(명세 06 §2.3)을 재현할 것인가.

검증: 타입 스케치는 `cargo check` 를 통과한다. 코어 소유 가상화와 영역별 키 흐름은 두 번째 시제품에서 사람이 직접 확인해 통과했다(5.4절).

### Tradeoffs accepted

- 입출력 기능 하나를 더할 때 세 곳(`Job`/`Reply`, 실행 함수, 배치 표)을 고친다. 그 대가로 규칙 시험에 fake 가 없고, 스레드 배치가
  한 표에 보인다.
- 열기에 UI 왕복이 한 번 더 있다(뷰 상태 응답 → 열거 요청). 명세의 "열거 전에 뷰 상태를 읽는다" 를 단계로 드러내는 값이다.
  수 ms 이고 `FirstItem` 예산 150ms 안이다.
- 프로토타입으로 확인된 `ListView` 대신 코어가 가상화를 가진다. 맞바꾸는 것: 적중 판정·사각형 선택·쪽 이동·포커스 스크롤·드롭
  판정·보이는 범위가 명세 표 그대로 시험되는 순수 산수가 되고, Slint 에서 좌표를 되읽는 경로가 없어진다. 잃는 것: 스크롤 느낌을
  다시 확인해야 한다(9절 1번, 대안 있음).
- `step` 안의 panic 은 상태를 되돌리지 않는다. 10만 목록을 step 마다 복제할 수 없어서다. C# 판도 같은 성질이었다.
- 유형 이름 캐시를 페인마다가 아니라 프로세스 하나로 둔다. 명세의 "확장자마다 한 번" 보다 더 적게 묻는 쪽이고 보이는 차이는 없다.
- 앱 메뉴를 Slint 가 아니라 Win32 네이티브로 그린다. 새 디자인의 메뉴 모양 자유를 OS 메뉴 모양과 맞바꾼다. 방향키 순환·체크·
  접근성을 공짜로 얻는다.
- JSON 쓰기를 .NET 바이트 모양에 맞춘다. 호환에는 필요 없지만 golden 시험이 바이트 비교로 단순해져서다. 어긋나면 이 줄을 버린다.

### Alternatives considered

- **MVVM 을 옮긴 객체 그래프** (`Rc<RefCell<PaneVm>>` 페인·탭 객체가 Slint 콜백과 async 연속에서 스스로를 고침): 공개면이 객체마다
  수십 개 속성·명령으로 넓고, 낡은 결과 판정이 연속(continuation)마다 흩어진다. `RefCell` 재차입이 모달 루프 재진입에서 패닉이 된다.
  Slint 없이 시험하려면 다시 포트와 fake 가 필요하다 — 사용자가 따라 하지 말라고 한 바로 그 모양이다.
- **페인마다 액터** (페인 상태를 가진 스레드 + 채널, UI 는 스냅숏을 받음): 페인 하나의 규칙은 깔끔하지만 "다른 페인으로 복사·보내기·
  MRU·분할 접기·되살리기" 처럼 페인 사이 명령이 두 주인의 합의가 된다(Split ownership). 10만 목록 스냅숏이 채널을 건너야 한다.
- **core 에 비동기 포트 트레이트** (`trait FolderSource { async fn enumerate(..) }` 를 core 가 정의하고 win 이 구현): C# 구조를 이름만
  바꾼 것이다. 공개면이 포트 20여 개로 넓고, 시험에 fake 20여 개가 다시 생긴다. 효과를 데이터로 두면 같은 계약이 `Job`/`Reply` 열거형
  하나로 줄고 시험이 그 데이터를 직접 본다.
- **Slint `ListView` 가상화 유지** (코어는 기하를 모르고 Slint 에서 보이는 범위·좌표를 되읽음): 쓰지 않는다. 확인된 길이라
  위험은 작지만, 사각형 선택·드롭 판정·쪽 이동이 Slint 좌표 되읽기에 묶여 명세 표를 순수 시험으로 옮길 수 없다.

### Implementation reconciliation

코드가 위 설계·스케치와 다른 곳. 전부 받아들인 것이다.

| 설계·스케치 | 코드 | 왜 |
|---|---|---|
| `OpenPhase::Climbing { vanished_message }` | 단계는 `Idle`·`LoadingView`·`Enumerating`·`Settling`(끝난 목록의 정렬·병합을 기다림) 넷이고, 사라진 폴더에서 올라왔다는 사실은 `Nav::climbed_from` 에 둔다 | 올라간 뒤의 열기도 보통 열기와 같은 단계를 지난다. 문구는 단계가 아니라 그 열기에 붙는 값이다 |
| `item::entry_location(folder, entry)` 로 줄의 경로를 만든다 | `Content::path(name)` 하나. 목록이 자기 폴더(`of`)를 든다 | 폴더를 옮기는 동안 화면의 줄은 이전 폴더의 것이다. 호출자가 폴더를 고르게 두면 현재 폴더를 넘기는 길이 열린다 |
| `Nav::opened_by` 가 없다 | 열기를 시작한 것(`Opener`: 명령 또는 주소)을 기억하고, 그 열기가 끝나기 전에는 같은 것을 다시 받지 않는다 | 명세 03 §2.8 의 비동기 명령 재진입 불가. 주소 Enter 는 명령 표에 없는 입력이다 |
| 썸네일 응답은 `Reply::Image` | `Reply::Thumbnail { at, image }` | 한 세대의 썸네일 요청은 열쇠 하나를 나눠 쓰므로 응답이 자기 항목을 이름으로 가리켜야 한다 |
| 포인터 상태는 탭의 `Interaction` 안 | `App::pointer` 하나 | 마우스는 하나다. 왼쪽 누름 하나, 미뤄 둔 클릭, 재클릭 이름변경 대기, 클릭 횟수가 탭을 넘어 이어진다 |
| 작업 스레드 풀 | 진행 중인 작업 하나당 스레드 하나(`Exec::launch`). STA 풀로 가는 작업도 자기 스레드가 풀을 기다린다 | 끊긴 공유 하나(42초)가 다른 열거를 막지 않고, 대기 중인 작업이 취소를 바로 본다 |
| 업데이트를 적용하는 길 (정해 두지 않았다) | 업데이터를 "종료를 기다렸다 적용"으로 띄우고 `Command::Quit` 으로 평소 종료 순서(4.5)를 탄다 | Velopack 의 것은 곧바로 `exit(0)` 이라 상태 저장과 트레이 아이콘 해제를 건너뛴다 |
| 창이 페인을 놓는 방식 (정해 두지 않았다) | 창에 페인 자리 넷(`pane0`‥`pane3`)이 고정으로 있고, 페인이 차지한 자리만 보인다 | 분할은 넷까지다. 자리마다 속성 묶음(`PaneData`)과 작은 모델을 따로 두어 한 페인의 변화가 다른 페인을 다시 그리지 않는다 |
| `.slint` 콜백은 루트로 넘긴다 | 화면의 콜백은 전역 `Wire` 하나에 모이고 bridge 가 거기에 붙는다 | 페인·탭·칸처럼 깊은 요소가 콜백을 층마다 넘기지 않는다. 페인은 자리 번호(0‥3)로 가리킨다 |
| `UiAction` 은 bridge 가 수행 | 창에 관한 것(`PresentWindow`·`HideWindow`·`ApplyPlacement`·트레이 메뉴)은 `window::Host` 가 먼저 받아 수행한다 | 그것들은 OS 창의 일이라 `HWND` 가 필요하다. 창 없는 시험에서는 호스트가 없고 bridge 가 보이기·숨기기만 한다 |
| 타이틀바의 누르는 자리는 상수 | 화면이 누르는 요소의 실제 사각형을 `out property`(`title-controls`, `max-button`)로 내고 hit test 가 그것을 쓴다 | 앱 이름의 폭은 글꼴에 달려 있다 |
| 설정 패널의 절은 모두 제목이 있다 | 제목 없는 절을 여는 `PanelRow::Rule`·`SettingRowView::Rule` | C# 화면의 마지막 절(숨김·시스템 파일)은 구분선만 있다 |

### Open questions and risks

1. 상태표시줄(`design/behavior-decisions.md` A-1)을 지금 앱처럼 비워 둘지, 활성 탭의 문구를 그릴지 — `view::status_bar` 한 함수가 기다린다. 어느 쪽인가?
2. 명세의 다른 "불확실한 것" 들(6.3 표)을 일괄 "현재 동작 유지" 로 시작해도 되는가, 아니면 먼저 정할 것이 있는가?
   단 두 항목은 구조상 기본값이 현재 코드와 다르다: 스크롤바 누름이 선택을 풀지 않는다(05 불확실 1), 트리를 접은 채 페인
   스플리터를 끌어도 트리 폭이 120 으로 저장되지 않는다(05 불확실 13). 둘 다 지금 코드처럼 되돌리려면 6.3 표의 한 줄이다.
3. 목록의 날짜·숫자 문자열이 지금 앱과 같아야 하는가? .NET 5+ 는 Windows 에서도 ICU 문화권 데이터를 쓴다(ko-KR 짧은 날짜가 NLS 와
   다를 수 있다). 같아야 하면 구현 3단계에서 지금 앱 화면의 문자열을 몇 개 캡처해 고정해야 한다.
4. 압축 파일 같은 새 위치 종류의 표시 경로 문법과 폴더 키(6.2-(3)).
5. 다섯 번째 뷰 모드를 쓸 때 `modeEx` 방식(롤백 시 옛 뷰로 대체)이 괜찮은가?
6. 비동기 명령의 재진입 막기(03 §2.8, 04 §13)는 C# 명령 라이브러리 기본값에서 추론된 동작이다. 지킬 것인가? 이 설계는 `non_reentrant`
   표시로 지키고 끄는 것도 표 한 칸이다.
7. 위험: 본 화면은 시제품보다 칸이 무겁다(아이콘·썸네일·여러 글줄). 코어 가상화의 스크롤 느낌은 첫 화면(구현 순서 7번)에서 다시 본다.
8. 위험: `step` 이 커질수록 영역 함수 경계가 무너질 수 있다. 영역 파일이 1,000줄을 넘으면 하위 상태 단위로 나눈다는 규칙을
   `scripts/check-structure.ps1` 에 넣을지?
9. 대소문자 표는 .NET 10 과 이 기기의 Windows ICU 에서 뽑았다. 기존 저장 파일을 만든 .NET 9 나 다른 Windows 빌드와 드문 문자에서 다를 수 있다.

### Next implementation step

업그레이드 경로 프로브(구현 순서 2번): 빈 창만 띄우는 Rust 실행 파일을 Velopack 으로 묶어 0.9.4 설치본이 그것으로 갱신되는지 본다.
