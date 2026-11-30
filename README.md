# flex-dir

Windows 파일 탐색기 대체 앱. 여러 폴더를 동시에 다루는 것이 목적이다.

한 창을 1~4칸으로 나누고, 칸마다 탭을 두며, 폴더마다 뷰 모드와 정렬을 기억한다. shell 우클릭 메뉴와
클립보드는 탐색기와 호환된다. 창을 닫아도 프로세스는 남아 다음 실행이 바로 뜬다.

Rust 와 Slint 로 쓴다. Windows 11 x64 가 대상이다.

## 저장소 구성

| 경로 | 내용 |
|---|---|
| `crates/flexdir-core` | 상태와 규칙, 저장 파일 형식. slint 와 windows 에 의존하지 않는다 |
| `crates/flexdir-win` | Win32·COM·shell 실행부. 상태를 갖지 않는다 |
| `crates/flexdir` | 실행 파일. Slint 화면, 실행기, 진입점 |
| `spec/` | 동작 명세. 무엇을 해야 하는가 |
| `design/architecture.md` | 구조와 그 근거 |
| `design/behavior-decisions.md` | C# 판의 동작 가운데 그대로 옮기지 않은 것 |
| `design/mockups/d1.html` | 화면 디자인 |
| `tools/pack.ps1` | 배포 패키지 만들기 |
| `tools/make-ico.py` | `assets/flex-dir-source.png` 에서 제품 아이콘(`assets/flex-dir.ico`) 굽기. Pillow·NumPy 필요 |
| `tools/dump-casemap.ps1`, `tools/*-probe` | .NET 과의 호환 기대값을 다시 만드는 도구 |
| `prototypes/` | 구조를 정하기 전에 쓴 확인용 시제품. 제품 코드가 아니다 |
| `src/`, `tests/`, `FlexDir.sln` | C#/WPF 판. 동작을 대조하는 기준으로 남겨 둔다 |

## 빌드와 실행

```
cargo build --release -p flexdir
target\release\flexdir.exe C:\
```

Rust 안정판(msvc 툴체인)과 Windows SDK 가 필요하다. 실행 파일에 아이콘과 버전을 넣는 데 SDK 의 `rc.exe` 를 쓴다.

창을 닫으면 숨는다. 끝내려면 알림 영역 아이콘의 메뉴에서 `완전 종료` 를 고른다.
설정과 상태는 `%APPDATA%\flex-dir\` 에 쓴다.

## 시험

```
cargo fmt --check
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

시험은 사람 없이 돈다. 화면은 창 없는 Slint 시험 백엔드로, 실제 프로세스는 보이지 않는 별도 데스크톱에서 띄워
확인한다. 시험이 띄우는 프로세스는 사용자의 상태 폴더와 실행 중인 flex-dir 에 닿지 않는다.
방법과 한계는 `design/architecture.md` 8절에 있다.

## 배포

```
pwsh -File tools/pack.ps1
```

버전은 `Cargo.toml` 의 `[workspace.package] version` 하나에서 정한다. 설치본은 자기 버전보다 큰 버전만 받는다.
