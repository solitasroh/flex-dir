# flex-dir — CRITICAL 규칙

어기면 되돌리기 어려운 것만 적는다. 구조와 근거는 `design/architecture.md`, 동작은 `spec/` 에 있다.

## 시험

- **시험은 자동으로 한다.** 사용자에게 직접 눌러 보는 확인을 부탁하지 않는다. 자동으로 확인하지 못한 것은
  통과로 적지 않고 "확인하지 못했다"로 보고한다.
- **시험이 사용자의 환경을 건드리지 않는다.** 사용자의 데스크톱에 창이나 트레이 아이콘을 띄우지 않는다.
  전경 창을 가져가지 않는다. `SendInput` 을 쓰지 않는다. 실제 클립보드에 쓰지 않는다. 휴지통으로 실제 삭제하지 않는다.
  프로그램을 실제로 실행하지 않는다. 네트워크로 업데이트를 받지 않는다.
- 실제 프로세스는 `crates/flexdir/tests/desktop/` 의 별도 데스크톱 하네스로만 띄우고, 격리 스위치
  (`FLEXDIR_TEST_STATE_DIR`, `FLEXDIR_TEST_INSTANCE_NAME`, `FLEXDIR_TEST_NO_TRAY_ICON`, `FLEXDIR_TEST_QUIT_EVENT`)를 항상 준다.
- 결함은 재현하는 시험을 먼저 쓰고 실패를 본 뒤 고친다.

끝냈다고 말하기 전에 넷이 전부 통과해야 한다.

```
cargo fmt --check
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## 구조

- `flexdir-core` 는 slint 와 windows 에 의존하지 않고 `unsafe` 를 쓰지 않는다. 시계·파일·문화권을 읽지 않는다.
- 상태를 바꾸는 길은 `update::step` 하나다. 디스크·shell·네트워크에 닿는 일은 `Effect` 로 내보내고 결과는 `Msg` 로 받는다.
- **UI 스레드에서 저장소에 닿는 호출을 하지 않는다.**
- 줄의 경로는 그 줄이 속한 목록에서만 만든다(`Content::path`). 탭의 현재 폴더와 이름을 직접 잇지 않는다.
  화면에 남아 있는 줄은 이전 폴더의 것일 수 있다.
- `#[allow(...)]` 로 경고를 끄지 않는다.

## 동작

- `spec/` 의 동작을 만든다. 옛 C# 판과 다르게 하기로 한 것은 `design/behavior-decisions.md` 에 있다.
- 기존 사용자의 저장 파일(`%APPDATA%\flex-dir\`)을 그대로 읽고, C# 판이 다시 읽을 수 있게 쓴다.
- 기존 설치본이 자동 업데이트로 받으려면 패키지 id `flex-dir`, 주 실행 파일 `FlexDir.Host.exe`,
  단일 인스턴스 이름 `flex-dir-single-instance` 가 그대로여야 한다.
- 버전의 정본은 `Cargo.toml` 의 `[workspace.package] version` 이다. 릴리스 버전은 사용자가 정한다.

## 커밋

- Conventional Commits (`feat:` `fix:` `docs:` `refactor:` `chore:` `test:`).
- 메시지에 AI·에이전트·생성 도구 이름을 넣지 않는다. `Co-Authored-By` 도 넣지 않는다.
- 본문은 한국어 허용. 타입 prefix 는 영문.
- **커밋은 사용자가 요청할 때만.** 푸시는 별도 지시가 있을 때만.
