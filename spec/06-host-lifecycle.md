# 프로세스 수명 동작 명세 — 시작 · 단일 인스턴스 · 상주 · 종료 · 진단 기록 · 배포

이 문서는 flex-dir 프로세스가 어떻게 시작하고, 하나만 살아 있고, 창 없이 상주하고, 끝나는지를 적는다.
진단 파일(`error.log`·`perf.log`)과 설치·자동 업데이트도 다룬다. 출처는 모두 현재 C# 코드와 테스트다.

## 1. 실행 파일과 빌드 정체성

| 항목 | 값 | 출처 |
|---|---|---|
| 실행 파일 종류 | GUI 실행 파일 (콘솔 창 없음, `WinExe`) | (src/FlexDir.Host/FlexDir.Host.csproj:5) |
| 실행 파일 이름 | `FlexDir.Host.exe` — csproj 에 `AssemblyName` 이 없어 프로젝트 이름이 그대로 쓰인다 | (src/FlexDir.Host/FlexDir.Host.csproj:4-16) |
| 대상 런타임 | .NET 9, Windows 전용 (`net9.0-windows`), SDK `9.0.316` (rollForward `latestFeature`) | (src/FlexDir.Host/FlexDir.Host.csproj:6), (global.json:3-4) |
| 제품 버전 | `0.9.4` (semver) — 이 값 하나가 화면 표시·패키지 이름·피드 비교의 정본 | (Directory.Build.props:18) |
| exe 에 박힌 아이콘 | `assets/flex-dir.ico` (16·32·48·256 프레임을 가진 다중 해상도 .ico) | (src/FlexDir.Host/FlexDir.Host.csproj:15), (src/FlexDir.Host/Startup/ProductIcon.cs:8-11) |
| 같은 .ico 를 리소스로도 실음 | 리소스 이름 `FlexDir.Host.flex-dir.ico` — 트레이 아이콘이 이것을 읽는다 | (src/FlexDir.Host/FlexDir.Host.csproj:28), (src/FlexDir.Host/Startup/ProductIcon.cs:24) |
| 업데이트 라이브러리 | Velopack `1.2.0` | (src/FlexDir.Shell/FlexDir.Shell.csproj:20) |
| 애플리케이션 manifest | Host 프로젝트에 manifest 파일이 없다 (DPI·권한 선언 없음, 기본값) | (src/FlexDir.Host/ 전체) |

- exe 아이콘은 탐색기·작업표시줄·Alt+Tab 이 읽는다. 메인 창은 `Icon` 을 따로 지정하지 않으므로 exe 아이콘으로 떨어진다 (src/FlexDir.Host/FlexDir.Host.csproj:12-15).
- 메인 창 제목은 `flex-dir`, 기본 크기 1280×800, 최소 크기 900×560 이다 (src/FlexDir.App/Views/MainWindow.xaml:8-9).

## 2. 프로그램 진입 순서

`Main(args)` 가 하는 일을 순서대로 적는다. **순서 자체가 동작이다.**

### 2.1 모든 실행에 공통 (`Main`)

1. **Velopack 훅 처리 — 가장 먼저.** `VelopackApp.Build().Run()` 을 부른다 (src/FlexDir.Host/Program.cs:38).
   - 설치·갱신·제거 때 Windows/설치기가 이 exe 를 특별한 인자로 부르는데, 그 호출은 여기서 처리되고 창을 띄우지 않고 끝나야 한다. 이것을 뒤로 미루면 설치 중에 앱 창이 뜨고 단일 인스턴스 뮤텍스가 잡힌다 (src/FlexDir.Host/Program.cs:35-37).
   - 설치되지 않은 실행(빌드 산출물 직접 실행 등)에서는 아무 일도 하지 않고 지나간다 (src/FlexDir.Host/Program.cs:37).
   - 앞선 실행이 받아 둔 업데이트 패키지가 있으면 이 시점에 적용된다 (Velopack 기본 동작 — "나중에" 를 누른 업데이트는 다음 실행 시작 지점에서 적용되어 그 실행은 이미 새 버전이다) (src/FlexDir.App/ViewModels/UpdateViewModel.cs:152-158).
   - 훅 콜백(첫 실행·설치 직후 등)은 하나도 등록하지 않는다. `Build().Run()` 기본 동작뿐이다 (src/FlexDir.Host/Program.cs:38).
2. **단일 인스턴스 판정.** 이름 있는 뮤텍스를 잡는다 (§3) (src/FlexDir.Host/Program.cs:40).
3. **두 번째 실행이면** 명령줄 인자를 첫 프로세스로 넘기고 즉시 끝난다. WPF 를 초기화하지 않는다 (src/FlexDir.Host/Program.cs:43-50).
   - 넘기기에 성공하면 종료 코드 `0`, 실패하면 `1` (src/FlexDir.Host/Program.cs:45-49).
4. **첫 실행이면** 상주 경로(§2.2)로 간다 (src/FlexDir.Host/Program.cs:52).

### 2.2 상주 프로세스 시작 (`RunResident`)

| 순서 | 하는 일 | 출처 |
|---|---|---|
| 1 | 애플리케이션 객체를 만들고 종료 방식을 "명시적 종료만" 으로 둔다 — 마지막 창이 닫히거나 숨어도 프로세스는 끝나지 않는다 | (src/FlexDir.Host/Program.cs:57-61) |
| 2 | 앱 데이터 폴더 경로를 정한다: `%APPDATA%\flex-dir` (만들지는 않는다) | (src/FlexDir.Host/Program.cs:63), (src/FlexDir.Host/Composition/AppComposition.cs:90-91) |
| 3 | UI 스레드 디스패처를 잡는다 | (src/FlexDir.Host/Program.cs:64) |
| 4 | 소유 창 핸들 보관소를 만든다 (§9). 이 시점 핸들은 0 | (src/FlexDir.Host/Program.cs:66) |
| 5 | 앱 전체를 조립한다 (폴더 열거·감시·뷰 상태·shell 구현체·업데이트·트리·설정·작업공간). **네트워크·저장소에 닿는 시작 작업은 하지 않는다** | (src/FlexDir.Host/Program.cs:67), (src/FlexDir.Host/Composition/AppComposition.cs:104-209) |
| 6 | 메인 창을 **만들기만** 한다 (보이지 않음). 상주 규약(§6 배치 복원·닫기=숨기기)을 건다 | (src/FlexDir.Host/Program.cs:71-72) |
| 7 | 설정이 있으면 시스템 테마 감시를 창에 건다 | (src/FlexDir.Host/Program.cs:74-77) |
| 8 | 창 핸들이 생기는 순간(첫 `SourceInitialized`)에 소유 창 핸들을 기록하도록 건다 | (src/FlexDir.Host/Program.cs:79) |
| 9 | 성능 로그(`perf.log`) 기록기를 하나 만든다 | (src/FlexDir.Host/Program.cs:82) |
| 10 | 오류 로그(`error.log`) 기록기를 만들고 UI 스레드 미처리 예외 처리기를 건다 (§11) | (src/FlexDir.Host/Program.cs:91-100) |
| 11 | 세션 종료(로그오프·재부팅) 처리기를 건다 (§10.3) | (src/FlexDir.Host/Program.cs:106-107) |
| 12 | 창 표시기(표시 + `WindowShown` 계측)와 활성화 라우터를 만든다 | (src/FlexDir.Host/Program.cs:109-122) |
| 13 | 0번 페인의 활성 탭에 `FirstItem` 계측기를 붙인다 (§12.4) | (src/FlexDir.Host/Program.cs:131) |
| 14 | 수명 취소 토큰을 만든다 | (src/FlexDir.Host/Program.cs:133) |
| 15 | **첫 활성화를 시작한다 — 기다리지 않는다.** 폴백 폴더는 사용자 프로필(`%USERPROFILE%`) | (src/FlexDir.Host/Program.cs:138-141) |
| 16 | 두 번째 실행이 보내는 활성화 요청을 계속 받는 루프를 시작한다 — 기다리지 않는다 | (src/FlexDir.Host/Program.cs:142) |
| 17 | 새 버전 확인을 시작한다 — 기다리지 않는다 (§14) | (src/FlexDir.Host/Program.cs:147-150) |
| 18 | 트레이 아이콘(16px 프레임)을 만들어 보인다. 툴팁 `flex-dir`, 메뉴(§8), 더블클릭 처리 | (src/FlexDir.Host/Program.cs:157-168) |
| 19 | `ColdStart` 를 기록한다 — 기다리지 않는다 (§12.2) | (src/FlexDir.Host/Program.cs:172-176) |
| 20 | 메시지 펌프를 돌린다. 15번이 이미 창 표시를 UI 큐에 넣었으므로 펌프가 돌기 시작하면 창이 뜬다 | (src/FlexDir.Host/Program.cs:178-179) |

- 15번에서 기다리지 않는 이유는 메시지 펌프가 아직 돌지 않기 때문이다. 여기서 기다리면 UI 스레드가 열거를 기다리며 멈춘다 (src/FlexDir.Host/Program.cs:135-137).
- 17번은 네트워크에 닿으므로 시작을 붙잡지 않는다 (src/FlexDir.Host/Program.cs:144-146).

### 2.3 첫 활성화의 내부 순서 (`StartAsync`)

1. 폴백 경로(사용자 프로필)를 위치로 해석한다. 해석되지 않으면 폴백 없음(null) — 그러면 기억도 폴백도 없는 페인은 비어 있다 (src/FlexDir.Host/Startup/ActivationRouter.cs:63-66).
2. 작업공간 복원을 시작한다: 전역 뷰 상태 읽기 → 설정 읽기 → 페인·탭 만들기 → 분할 비율·창 배치 적용 → 트리 로드와 각 페인의 폴더 열기를 **시작만** 한다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:411-485).
3. **배치가 선 순간(폴더 열기가 끝나기 전)** 에 첫 활성화(§5)를 한다 — 사용 기록 → 창 표시 → 인자 폴더 열기 (src/FlexDir.Host/Startup/ActivationRouter.cs:68-73), (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:487-494).
4. 그 뒤에 모든 폴더 열기가 끝나기를 기다린다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:496-497).

규칙:
- **창은 폴더 열기를 기다리지 않는다.** 저장소가 느려도(끊긴 NAS 드라이브 등) 창은 배치가 서는 즉시 뜨고 폴더 내용은 나중에 찬다. 테스트: 폴더 열기를 막아 둔 상태에서 창 표시가 불리고, 그 순간 왼쪽 페인 항목 수는 0, 복원 작업은 아직 끝나지 않았다; 막은 것을 풀면 마지막 폴더가 열리고 항목 1개 (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:102-132).
- **인자 폴더가 복원된 폴더를 이긴다.** 활성화는 복원이 열거를 시작한 **뒤에** 실행되므로, 인자 폴더 열기가 나중에 시작한 열거가 되어 앞의 것을 낡게 만든다. 순서가 뒤집히면 마지막 폴더가 인자 폴더를 덮는다 (src/FlexDir.Host/Startup/ActivationRouter.cs:48-51), (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:85-100).
- 기억이 있으면 두 페인이 각자 마지막 폴더로 열리고 사용 기록은 1건 (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:54-70).
- 페인마다 여는 폴더는 "기억된 폴더 → (기억이 없으면) 설정의 정해 둔 시작 폴더 → (그것도 없으면) 폴백 폴더(사용자 프로필)" 순으로 정해진다. 기억된 폴더가 있으면 정해 둔 시작 폴더 설정보다 기억이 이긴다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:472-479). 규칙의 세부는 설정 명세 영역에 있다.
- 설정이 기본값이고 기억이 없으면 두 페인 모두 폴백 폴더(사용자 프로필)로 열린다 (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:72-83).
- **첫 활성화가 실패하면 창이 뜨지 않는다.** 첫 활성화는 기다리지 않고 버려지는 작업이고 안에 예외 처리가 없다 (src/FlexDir.Host/Program.cs:138-141), (src/FlexDir.Host/Startup/ActivationRouter.cs:56-74). 복원·사용 기록·창 표시·인자 폴더 열기 중 하나라도 예외를 내면 결과가 조용히 사라진다.
  - 사용자에게 보이는 결과: 트레이 아이콘만 있고 창은 없다. 알림도 없다.
  - 이 실패는 UI 스레드 예외 처리기를 거치지 않으므로 `error.log` 에도 남지 않는다 (§11.1).
  - 다시 활성화하면(트레이 더블클릭·"창 열기"·두 번째 실행) 창이 뜬다 (src/FlexDir.Host/Program.cs:155-168).
  - 함정: 복원 알림을 받아 UI 밖 스레드에서 창을 직접 만지면 스레드 친화성 예외가 이 버려지는 작업 속으로 삼켜져 창이 영영 안 뜬다 — 실제로 일어났던 일이다 (src/FlexDir.App/Views/ResidentWindow.cs:39-42).
  - 아래 §5 의 "실패를 삼키고 다음 요청을 계속 받는다" 는 상주 중 요청 루프에만 해당한다. 첫 활성화는 그 루프를 지나지 않는다.

## 3. 단일 인스턴스

### 3.1 이름과 판정

| 항목 | 값 | 출처 |
|---|---|---|
| 뮤텍스 이름 | `flex-dir-single-instance` (접두사 `Local\`·`Global\` 없음) | (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:26) |
| 파이프 이름 | 뮤텍스와 같은 `flex-dir-single-instance` → `\\.\pipe\flex-dir-single-instance` | (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:78-83, 130-131) |
| 두 번째 실행의 연결 대기 시한 | 3초 | (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:32) |

- **판정은 뮤텍스가 한다.** 시작 시 "처음 소유한 채로" 이름 있는 뮤텍스를 만들고, 새로 만들어졌으면(createdNew) 상주 프로세스, 이미 있으면 두 번째 실행이다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:47-54).
- 뮤텍스를 기다리거나 놓지 않는다. 판정은 생성 순간 한 번이다. 프로세스가 끝나면(정상·비정상 모두) 핸들이 닫혀 이름이 사라지고, 다음 실행이 새 상주 프로세스가 된다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:18-21). 테스트: 첫 게이트를 해제한 뒤 다시 잡으면 상주 판정 (tests/FlexDir.Host.Tests/SingleInstance/SingleInstanceGateTests.cs:48-58).
- 파이프 서버를 만드는 것으로 판정하지 않는다. 서버는 요청을 하나 받을 때마다 닫고 다시 열기 때문에, 그 틈에 들어온 실행이 자기를 상주 프로세스로 착각한다. 뮤텍스는 프로세스가 사는 동안 계속 잡혀 있어 그 틈이 없다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:12-16).
- 뮤텍스는 `Main` 의 맨 끝, 모든 정리가 끝난 뒤에야 놓인다 (src/FlexDir.Host/Program.cs:40) — §10.2 참조.

### 3.2 두 번째 실행이 넘기는 것 (클라이언트)

1. 파이프 클라이언트(쓰기 전용, 로컬 머신 `.`)로 연결한다. 시한은 3초 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:130-137).
2. 연결 시한 초과(`TimeoutException`)나 입출력 오류(`IOException`)면 **`false`** — 매달리지 않는다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:139-143).
3. 연결되면 **명령줄 인자를 그대로**(해석·정규화 없이) 하나씩 쓴다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:145-153).
4. 쓰기가 끝나면 스트림을 닫는다. 닫는 것이 "메시지 끝" 신호다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:147-153).
5. `true` 를 돌려주고 프로세스는 코드 0 으로 끝난다 (src/FlexDir.Host/Program.cs:45-49).

**전송 형식**

| 항목 | 값 |
|---|---|
| 인코딩 | UTF-8, BOM 없음 |
| 구조 | 인자 하나당 한 줄. 각 인자 뒤에 줄바꿈 `\r\n` (Windows 기본 줄바꿈) |
| 인자 0개 | 아무것도 쓰지 않고 닫는다 (0바이트) |
| 끝 표시 | 클라이언트가 연결을 닫음 |

(src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:145-153)

- 경로에는 줄바꿈이 들어갈 수 없으므로 줄바꿈을 구분자로 쓴다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:145-146).
- 인자 없는 두 번째 실행도 반드시 전달된다 — "창을 다오" 라는 뜻이다. 테스트: 빈 인자 목록을 보내면 상주 쪽이 빈 목록을 받는다 (tests/FlexDir.Host.Tests/SingleInstance/SingleInstanceGateTests.cs:76-92).
- 연결 단계에서 잡는 예외는 시한 초과와 입출력 오류 둘뿐이다. 그 밖의 예외(접근 거부 등)와 쓰기 중 오류는 두 번째 실행 밖으로 새어 그 프로세스가 비정상 종료한다. 이 시점에는 예외 처리기도 오류 로그도 아직 없으므로 아무것도 남지 않는다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:133-153), (src/FlexDir.Host/Program.cs:43-50, 91-100).
- **두 번째 실행이 실패했을 때(종료 코드 1) 아무것도 보이지 않는다.** 오류 창도, 새 상주 프로세스로의 승격도 없다 (src/FlexDir.Host/Program.cs:43-50).
- 상주 프로세스가 뮤텍스는 잡았지만 아직 파이프를 열지 않은 시작 도중이라면, 두 번째 실행은 시한(3초) 안에서 파이프가 생기기를 기다린다 — 3초 안에 열리면 전달된다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:28-32, 135-137). (파이프가 아직 없을 때 연결이 재시도되는 것은 .NET 파이프 클라이언트의 성질이다.)

### 3.3 상주 프로세스가 받는 것 (서버)

1. 파이프 서버를 연다: 읽기 전용, 동시 인스턴스 최대 1, 바이트 모드, 비동기 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:78-83).
2. 연결을 기다린다 (취소 가능) (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:87).
3. 연결되면 UTF-8 로 **끝까지**(클라이언트가 닫을 때까지) 읽는다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:89-90).
4. 서버를 닫는다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:78-108).
5. 읽은 문자열을 인자 목록으로 해석해 활성화 하나로 낸다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:110).
6. **곧바로 1번으로 돌아가 서버를 다시 연다.** 취소될 때까지 끝없이 반복한다. 한 번만 받으면 그 뒤의 두 번째 실행이 조용히 사라진다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:56-62, 72-111).

해석 규칙 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:160-164):
- `\n` 으로 나눈다 → 빈 조각은 버린다 → 각 줄 끝의 `\r` 을 모두 떼어 낸다 → 그 결과 빈 줄은 버린다.
- 따라서 빈 문자열 인자는 사라진다. 앞뒤 공백은 그대로 남는다(끝의 `\r` 만 뗀다).

경계 사례:

| 상황 | 결과 | 출처 |
|---|---|---|
| 클라이언트가 붙자마자 아무것도 쓰지 않고 끊음 (인자 없는 실행에서 가장 흔함) — 대기 중이던 서버가 `IOException`("파이프가 닫히는 중")으로 깨어남 | 실패로 보지 않는다. **빈 활성화**(인자 0개)로 내고 루프를 계속한다 | (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:92-107) |
| 위 상황 50회 연속 | 50번 모두 활성화로 도착, 루프가 죽지 않음 | (tests/FlexDir.Host.Tests/SingleInstance/SingleInstanceGateTests.cs:130-176) |
| `C:\A`, `C:\B` 를 차례로 보냄 | 상주 쪽이 `[C:\A]`, `[C:\B]` 순서로 받음 | (tests/FlexDir.Host.Tests/SingleInstance/SingleInstanceGateTests.cs:94-128) |
| 상주 프로세스가 듣지 않음 (같은 이름의 뮤텍스는 있으나 서버 없음) | 클라이언트 `false` (시한 300ms 테스트) | (tests/FlexDir.Host.Tests/SingleInstance/SingleInstanceGateTests.cs:178-187) |
| 수명 토큰 취소 | 받기 루프가 취소 예외로 끝남 | (tests/FlexDir.Host.Tests/SingleInstance/SingleInstanceGateTests.cs:189-208) |
| 두 번째 실행 쪽에서 받기를 시도 | 거부(예외) — 듣는 쪽은 상주 프로세스 하나뿐 | (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:66-70) |
| 상주 프로세스가 자기에게 보내기를 시도 | 거부(예외) | (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:125-128) |

함정: 클라이언트가 붙자마자 끊으면 서버의 연결 대기가 `IOException` 으로 깨어난다. 이것을 오류로 던지면 받기 루프가 끝나고, 상주 프로세스는 이후의 모든 두 번째 실행을 잃는다(트레이 아이콘은 남아 있는데 아이콘을 눌러도 아무 일이 없고, 되살릴 길은 재시작뿐). (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:92-103)

## 4. 명령줄 인자 해석

- **인식하는 스위치가 없다.** 인자 목록에서 **절대 경로로 해석되는 첫 번째 인자 하나**만 쓰고 나머지는 모두 무시한다 (src/FlexDir.Host/Startup/ActivationRouter.cs:127-145).
- "경로로 해석된다" 의 기준은 위치 식별자 파서다: 드라이브 루트로 시작하는 절대 경로(`X:\…`), UNC(`\\server`, `\\server\share…`), 확장 접두사(`\\?\C:\…`, `\\?\UNC\…`). `/` 는 `\` 로 바꿔 읽는다. 상대 경로(`docs`, `C:`, `C:docs`)는 거부한다 — 현재 디렉터리로 절대 경로를 만들지 않는다 (src/FlexDir.Core/Locations/LocationId.cs:166-224). 세부 규칙은 위치 식별자 명세 영역에 있다.
- 따라서 두 번째 실행에 상대 경로를 주면 열리지 않는다(두 번째 실행의 현재 디렉터리를 반영하지 않는다). 인자는 해석 없이 원문 그대로 파이프로 간다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:149-152).
- 첫 실행과 두 번째 실행의 인자는 같은 규칙으로 처리된다 (src/FlexDir.Host/Startup/ActivationRouter.cs:72, 116).

| 인자 | 결과 | 출처 |
|---|---|---|
| (없음) | 폴더를 건드리지 않음. 사용 기록과 창 표시만 | (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:195-207) |
| `C:\Temp` | 활성 페인의 활성 탭에서 `C:\Temp` 를 연다 | (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:166-177) |
| `--이건경로가아니다` | 폴더를 열지 않음. 사용 기록은 남음 | (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:209-220) |
| `--new-window`, `C:\Temp` | 스위치는 무시되고 `C:\Temp` 를 연다 (`--new-window` 는 아무 의미도 없다) | (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:222-233) |

## 5. 활성화 — "사용자가 창을 요구한 순간"

활성화는 첫 실행, 두 번째 실행이 보낸 요청, 트레이의 "창 열기"·더블클릭 모두에 대해 **같은 경로**를 지난다 (src/FlexDir.Host/Startup/ActivationRouter.cs:8-14), (src/FlexDir.Host/Program.cs:155, 164, 168).

순서 (src/FlexDir.Host/Startup/ActivationRouter.cs:83-101):
1. **사용 기록을 남긴다** (현재 시각, 로컬) — 가장 먼저. 폴더 열기가 실패해도 사용은 사용이다 (src/FlexDir.Host/Startup/ActivationRouter.cs:87-89). 사용 기록 파일 형식은 사용 기록 명세 영역에 있다.
2. **창을 보이고 앞으로 가져온다** (§7) — 폴더보다 먼저 (src/FlexDir.Host/Startup/ActivationRouter.cs:91-95).
3. 인자에 경로가 있으면 **활성 페인의 활성 탭**에서 그 폴더를 연다. 왼쪽 페인에 고정하지 않는다 — 오른쪽 페인에서 일하던 중이면 오른쪽이 바뀐다 (src/FlexDir.Host/Startup/ActivationRouter.cs:76-82, 97-100), (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:179-193).

- 매 활성화마다 창 표시가 불린다 (두 번 활성화 → 두 번 표시) (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:134-152).
- 트레이에서 연 경우도 사용 기록이 남는다 (src/FlexDir.Host/Startup/TrayMenu.cs:19).

상주 중 요청 처리 루프 (src/FlexDir.Host/Startup/ActivationRouter.cs:106-125):
- 들어오는 요청을 하나씩 **순서대로**, 앞 요청의 처리가 끝난 뒤 다음을 처리한다.
- 요청 하나의 처리가 예외로 실패하면(취소 제외) **조용히 삼키고 다음 요청을 계속 받는다.** 알릴 창이 있다는 보장이 없으므로 사용자에게 알리지 않는다.
- 실패 지점 이후의 단계는 그 요청에서 일어나지 않는다. 예: 사용 기록 쓰기가 실패하면 그 요청의 창 표시와 폴더 열기도 일어나지 않는다; 다음 요청은 정상 처리된다 (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:250-264).
- 연속 요청 `C:\A` → `C:\B` 이면 사용 기록 2건, 최종 폴더는 `C:\B` (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:235-248).
- 이미 취소된 상태로 시작하면 아무것도 처리하지 않고(사용 기록 0건) 취소로 끝난다 (tests/FlexDir.Host.Tests/Startup/ActivationRouterTests.cs:266-278).
- 이 루프는 수명 취소로만 끝난다 (src/FlexDir.Host/Startup/ActivationRouter.cs:103-105).

## 6. 메인 창의 상주 규약

메인 창은 프로세스당 **한 번만** 만들어지고 프로세스가 끝날 때까지 재사용된다. 닫기는 숨기기다 (src/FlexDir.Host/Program.cs:71-72), (src/FlexDir.App/Views/ResidentWindow.cs:12-19).

### 6.1 닫기 = 숨기기

창 닫기 요청(캡션의 닫기, Alt+F4, 작업표시줄의 "창 닫기" 등 모든 닫기)이 오면 (src/FlexDir.App/Views/ResidentWindow.cs:96-112):
1. 지금 창 배치를 기록한다 (§6.3) — 닫는 순간의 배치가 정본.
2. 닫기를 취소한다.
3. 창을 숨긴다 (프로세스·트레이 아이콘·모든 탭 상태는 그대로 산다).
4. 전역 상태 저장을 **기다리지 않고** 시작한다. 저장 실패는 저장 쪽이 삼킨다 — 닫기를 막지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:501-517).

- 닫기를 숨기기로 바꾸지 않으면 상주가 깨진다: 닫힌 창은 다시 보일 수 없어 다음 활성화가 실패한다 (src/FlexDir.App/Views/ResidentWindow.cs:15-17).
- 완전 종료 경로에서는 닫기 취소가 무시되어 종료가 막히지 않는다 (src/FlexDir.App/Views/ResidentWindow.cs:17-18).

### 6.2 그 밖의 저장 입구

| 사건 | 동작 | 출처 |
|---|---|---|
| 창이 비활성화됨(다른 앱으로 전환) | 배치를 기록하고, **바뀐 것이 있을 때만** 전역 상태를 저장(기다리지 않음). 바뀐 것이 없으면 파일에 닿지 않는다 | (src/FlexDir.App/Views/ResidentWindow.cs:85-94), (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:532-535) |
| 창 이동·크기 변경·상태 변경 | 배치를 **기록만** 한다 (저장하지 않음 — 끌기 중 초당 수십 번 오므로) | (src/FlexDir.App/Views/ResidentWindow.cs:72-83) |
| 창 닫기 | §6.1 | |
| 세션 종료 | §10.3 | |
| 완전 종료 | §10.2 | |

### 6.3 창 배치 기록 (창 → 배치)

| 입력(복원 시 경계 `RestoreBounds`, 상태) | 기록되는 배치 | 출처 |
|---|---|---|
| (10, 20, 900×600), 일반 | `(10, 20, 900, 600, 최대화=false)` | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:24-30) |
| (10, 20, 900×600), 최대화 | `(10, 20, 900, 600, 최대화=true)` — 최대화 상태의 실측(모니터 전체)이 아니라 **풀었을 때의 자리** | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:32-40) |
| 어떤 경계든, 최소화 | 기록 안 함 — 직전의 일반/최대화 배치를 유지 | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:42-49) |
| 빈 경계 또는 폭·높이 ≤ 0 | 기록 안 함 — 크기 0 을 저장하면 다음 실행에서 창이 안 보인다 | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:51-58), (src/FlexDir.App/Views/ResidentWindow.cs:159-168) |

- 최소화 중에 저장해도 저장 파일에는 최소화 직전 배치가 남는다 (일반·최대화 양쪽) (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:97-115).
- 배치 좌표 단위는 WPF 의 장치 독립 픽셀(DIP)이다 (src/FlexDir.App/Views/ResidentWindow.cs:159-168, 205-221).

### 6.4 창 배치 복원 (배치 → 창)

- 창을 만들 때 한 번, 그리고 복원이 저장된 배치를 읽어 온 순간 다시 한 번 창에 적용한다. 두 번째 적용은 UI 스레드로 옮겨서 한다 (복원 알림은 UI 밖 스레드에서 온다; 거기서 창을 직접 만지면 스레드 예외가 삼켜져 창이 영영 안 뜬다) (src/FlexDir.App/Views/ResidentWindow.cs:33-44).
- 첫 표시는 복원 뒤이므로(복원 → 활성화 순서) 창이 뜬 뒤 자리를 옮기며 뛰지 않는다 (src/FlexDir.App/Views/ResidentWindow.cs:35-36).
- 저장된 배치가 없으면 아무것도 하지 않는다 — XAML 기본 크기(1280×800)와 OS 기본 위치로 뜬다 (src/FlexDir.App/Views/ResidentWindow.cs:207-211).
- 배치가 있으면: 시작 위치를 수동으로 두고 좌·상·폭·높이를 넣는다 (src/FlexDir.App/Views/ResidentWindow.cs:213-220).
- **최대화 배치는 창이 처음 뜬 뒤에 최대화한다.** 아직 뜨지 않은 창은 일반 상태로 두고, 처음 로드되는 순간 최대화한다(한 번만 걸리도록 중복 등록을 막는다). 이미 뜬 창에는 바로 최대화를 건다 (src/FlexDir.App/Views/ResidentWindow.cs:175-185, 221-240).
  - 함정: 뜨기 전의 창에 최대화를 걸면 창이 **주 모니터** 작업영역으로 최대화되고 저장된 좌표가 버려진다 — 보조 모니터에 최대화해 두고 다시 켜면 주 모니터로 옮겨 간다 (src/FlexDir.App/Views/ResidentWindow.cs:176-183).

| 상태, 이미 뜸? | 처음 거는 상태 | 출처 |
|---|---|---|
| 최대화, 아니오 | 일반 (로드 후 최대화) | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:169-178) |
| 최대화, 예 | 최대화 | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:180-188) |
| 일반, 아니오/예 | 일반 | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:190-195) |

- 기록(창 → 배치)이 낸 변경 알림은 복원으로 되돌리지 않는다. 복원 적용 도중 생긴 위치/크기 이벤트가 또 복원을 부르지도 않는다(복원 1회). 큐에 들어간 복원은 요청 당시의 배치를 그대로 적용한다 (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:83-165), (src/FlexDir.App/Views/ResidentWindow.cs:115-149).

### 6.5 화면 밖 창 끌어오기

창이 **보이게 될 때마다**(첫 표시 포함, 숨김에서 다시 보일 때 포함) 창이 어느 모니터에도 걸치지 않는지 본다 (src/FlexDir.App/Views/ResidentWindow.cs:46-56, 242-283):

1. 창의 물리 픽셀 사각형을 `GetWindowRect` 로 읽는다.
2. `MonitorFromRect(rect, MONITOR_DEFAULTTONULL=0)` 가 모니터를 돌려주면(한 픽셀이라도 걸치면) **그대로 둔다.**
3. 아니면 주 모니터를 `MonitorFromPoint((0,0), MONITOR_DEFAULTTOPRIMARY=1)` 로 얻고 `GetMonitorInfo` 의 작업영역(`rcWork`)을 읽는다. 실패하면 아무것도 하지 않는다.
4. 아래 맞춤 규칙으로 새 사각형을 구해 `SetWindowPos(hwnd, NULL, x, y, w, h, SWP_NOZORDER(0x0004) | SWP_NOACTIVATE(0x0010))` 로 옮긴다. 좌표는 정수로 버림 변환.

맞춤 규칙 (`Fit`): 폭 = min(창 폭, 작업영역 폭), 높이 = min(창 높이, 작업영역 높이); 작업영역 안 가운데 — x = 작업.x + (작업.폭 − 폭)/2, y = 작업.y + (작업.높이 − 높이)/2 (src/FlexDir.App/Views/ResidentWindow.cs:193-203).

| 창 사각형 | 작업영역 | 결과 | 출처 |
|---|---|---|---|
| (136, −1589, 1350×1020) | (0, 0, 2560×1380) | (605, 180, 1350×1020) | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:199-211) |
| (0, −5000, 3000×2000) | (0, 0, 2560×1380) | (0, 0, 2560×1380) | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:213-223) |
| (−9000, −9000, 800×600) | (100, 48, 1000×700) | (200, 98, 800×600) | (tests/FlexDir.App.Tests/Views/ResidentWindowTests.cs:225-235) |

- 함정: 숨은 창은 모니터 구성이 바뀌어도 Windows 가 옮겨 주지 않는다. 상주 중 며칠 숨어 있던 창은 다음 표시 때 사라진 모니터 좌표로 나간다 — 그래서 매 표시마다 검사한다 (src/FlexDir.App/Views/ResidentWindow.cs:46-49).
- 함정: 모니터가 L 자로 놓이면 가상 화면 경계 상자 안에도 모니터 없는 구멍이 있다. 경계 상자로 판정하지 말고 OS 에 묻는다 (src/FlexDir.App/Views/ResidentWindow.cs:250-253).
- 함정: 화면 밖 창의 DIP 좌표는 "가장 가까운" 모니터 배율로 환산된 값이라 주 모니터 배율과 다를 수 있다. 물리 픽셀로 재고 물리 픽셀로 옮긴다 (src/FlexDir.App/Views/ResidentWindow.cs:244-249).

### 6.6 창이 보일 때마다 하는 일

창이 보이게 될 때마다(첫 표시 포함) 모든 페인(접힌 페인 포함)의 모든 탭에 외부 도구 다시 찾기를 요청한다 — 숨어 있는 사이 외부 도구가 설치·삭제됐을 수 있다. 기다리지 않고, 탭 하나의 실패가 창 표시를 막지 않는다. 창 활성화(다른 앱에서 돌아옴)에는 하지 않는다 (src/FlexDir.App/Views/ResidentWindow.cs:58-70), (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:575-593).

## 7. 창 표시 (활성화 시)

- 활성화의 창 표시는 UI 스레드에서 **`Show()` 다음 `Activate()`** 를 하는 것이 전부다 (src/FlexDir.Host/Program.cs:109-114).
- 창 상태(`WindowState`)를 바꾸지 않는다 — **최소화된 창을 일반 상태로 되돌리는 코드가 없다** (src/FlexDir.Host/Program.cs:110-114). 최소화 상태에서 활성화했을 때의 실제 결과는 `## 불확실한 것` 참조.
- 두 번째 실행은 포그라운드 권한 양도(`AllowSetForegroundWindow`)를 하지 않는다. 상주 쪽도 `SetForegroundWindow` 를 직접 부르지 않는다 (WPF `Activate()` 에 맡김) (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:118-156), (src/FlexDir.Host/Program.cs:110-114).
- 표시에 걸린 시간을 `WindowShown` 으로 기록한다 (§12.3).

## 8. 트레이 아이콘과 메뉴

| 항목 | 값 | 출처 |
|---|---|---|
| 아이콘 | 제품 .ico 의 16×16 프레임 (부를 때마다 새 인스턴스) | (src/FlexDir.Host/Startup/ProductIcon.cs:26-41), (src/FlexDir.Host/Program.cs:157) |
| 툴팁 | `flex-dir` | (src/FlexDir.Host/Program.cs:162) |
| 표시 시점 | 상주 프로세스 시작 시(메시지 펌프 전)부터 프로세스 정리 끝까지 항상 보임 | (src/FlexDir.Host/Program.cs:159-167) |
| 더블클릭 | "창 열기" 와 같은 동작 — 인자 없는 활성화(§5: 사용 기록 + 창 표시) | (src/FlexDir.Host/Program.cs:155, 168) |
| 단일 클릭(왼쪽) | 처리기 없음 — 아무 일도 하지 않는다 | (src/FlexDir.Host/Program.cs:159-168) |
| 오른쪽 클릭 | 컨텍스트 메뉴 | (src/FlexDir.Host/Program.cs:163-165) |

메뉴 항목 (위에서 아래 순서) (src/FlexDir.Host/Startup/TrayMenu.cs:26-34), (tests/FlexDir.Host.Tests/Startup/TrayMenuTests.cs:20-31):

| 순서 | 문구 | 동작 |
|---|---|---|
| 1 | `창 열기` | 인자 없는 활성화 (더블클릭과 같음) — 종료하지 않음 |
| 2 | (구분선) | — |
| 3 | `완전 종료` | 애플리케이션 종료 (§10.2) — 창을 열지 않음 |

- 첫 항목은 아이콘의 기본 동작(더블클릭)과 같은 동작이다 (src/FlexDir.Host/Startup/TrayMenu.cs:28-30).
- **"완전 종료" 가 유일한 사용자 종료 조작이다.** 창의 어떤 닫기도 프로세스를 끝내지 않는다 (src/FlexDir.Host/Startup/TrayMenu.cs:7-11, 20).
- 메뉴 이벤트는 UI 스레드로 온다 (아이콘이 UI 스레드 소유) (src/FlexDir.Host/Program.cs:154).
- 아이콘 인스턴스는 공유하지 않는다 — 한쪽이 해제하면 다른 쪽 핸들이 죽는다. 테스트: 두 번 읽으면 서로 다른 인스턴스 (src/FlexDir.Host/Startup/ProductIcon.cs:13-16), (tests/FlexDir.Host.Tests/Startup/ProductIconTests.cs:51-59).
- .ico 에서 16·32·48 크기를 요청하면 정확히 그 크기 프레임이 나온다 (tests/FlexDir.Host.Tests/Startup/ProductIconTests.cs:28-40). 리소스가 없으면 오류 `제품 아이콘 리소스가 없다: FlexDir.Host.flex-dir.ico. csproj 의 EmbeddedResource 를 본다.` (src/FlexDir.Host/Startup/ProductIcon.cs:36-38).

## 9. 소유 창 핸들

- 용도: shell 파일 조작 대화상자(진행률·충돌 확인)와 shell 컨텍스트 메뉴의 **소유 창(부모)** 으로 쓴다. 소유 창이 없으면 이 대화상자들이 별도 작업표시줄 항목으로 뜬다 (src/FlexDir.Host/Composition/AppComposition.cs:119-124).
- 값은 메인 창의 HWND 다. 창 핸들이 처음 생기는 순간(`SourceInitialized`)에 기록한다. 그 전에는 **0** 이고, shell 은 0 을 "부모 없음" 으로 받는다 — 실패하지 않고 소유 창 없이 뜬다 (src/FlexDir.Host/Startup/OwnerWindow.cs:24-28, 39-48), (tests/FlexDir.Host.Tests/Startup/OwnerWindowTests.cs:22-28).
- shell 구현체는 값이 아니라 "지금 값을 묻는 함수" 를 들고 매번 묻는다. 조립 시점에는 창이 없어 값을 넘기면 0 이 박힌다 (src/FlexDir.Host/Startup/OwnerWindow.cs:30-34), (tests/FlexDir.Host.Tests/Startup/OwnerWindowTests.cs:52-62).
- 다시 기록하면 새 값이 이긴다 (11 → 22 이면 22) (tests/FlexDir.Host.Tests/Startup/OwnerWindowTests.cs:40-50).
- UI 스레드가 쓰고 STA 워커 스레드가 읽는다 — 원자적(volatile) 읽기·쓰기 (src/FlexDir.Host/Startup/OwnerWindow.cs:22-37).
- 함정: 창 객체에서 핸들을 매번 꺼내려 하면 창 소유 스레드가 아닌 곳(STA 워커)에서 스레드 친화성 예외가 난다. 핸들은 UI 스레드에서 한 번 잡아 값으로 보관한다 (src/FlexDir.Host/Startup/OwnerWindow.cs:14-18).

## 10. 종료

### 10.1 종료 경로 요약

| 경로 | 무엇이 일어나는가 | 출처 |
|---|---|---|
| 창 닫기 | 종료가 아니다. 숨기기 (§6.1) | (src/FlexDir.App/Views/ResidentWindow.cs:96-112) |
| 트레이 "완전 종료" | 애플리케이션 종료 → §10.2 정리 순서 | (src/FlexDir.Host/Program.cs:165) |
| 세션 종료(로그오프·재부팅) | 전역 상태 저장을 **동기로 기다린** 뒤 §10.3 | (src/FlexDir.Host/Program.cs:102-107) |
| 업데이트 "지금 설치" | Velopack 이 업데이트를 적용하고 프로세스를 교체·재시작 — 호출은 돌아오지 않는다 | (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:111-117) |
| 치명 예외(fatal) | 오류 로그 한 줄을 동기로 쓴 뒤 프로세스가 죽는다 (§11) | (src/FlexDir.Host/Program.cs:93-100) |

### 10.2 완전 종료의 정리 순서

메시지 펌프가 끝난 뒤 (src/FlexDir.Host/Program.cs:179-192):

1. 수명 토큰을 취소한다 — 두 번째 실행 받기 루프(파이프 서버 대기)·활성화 처리·업데이트 확인·진행 중인 `ColdStart` 기록이 멈춘다 (src/FlexDir.Host/Program.cs:181).
2. 진행 중인 `FirstItem` 계측 기록을 끝까지 기다린다 — 종료 직전의 폴더 전환이 마지막 수치다 (src/FlexDir.Host/Program.cs:183-184).
3. 전역 상태(마지막 폴더·스플리터·창 배치 등)를 저장하고 기다린다 — 다음 실행의 시작 상태다. 페인을 접기 전이다 (src/FlexDir.Host/Program.cs:186-187).
4. 조립을 해제한다 (src/FlexDir.Host/Program.cs:189-190), (src/FlexDir.Host/Composition/AppComposition.cs:223-244):
   1. 모든 페인을 해제한다 — **화면에 보이는 페인만이 아니라 접힌 페인까지 전부**, 그리고 각 페인의 모든 탭(배경 탭 포함). 진행 중인 열기·썸네일 작업을 먼저 끊는다.
   2. 그 다음 STA 스레드를 든 shell 구현체 7개를 이 순서로 닫는다: 유형 이름 조회 → 썸네일 → 파일 조작 → 클립보드 → 항목 실행 → 컨텍스트 메뉴 → 네트워크 위치 목록 (tests/FlexDir.Host.Tests/Composition/AppCompositionTests.cs:280-302).
   3. 순서가 뒤집히면 진행 중인 썸네일·유형 이름 요청이 닫힌 STA 큐에 들어가 관측되지 않는 예외가 된다 (src/FlexDir.Host/Composition/AppComposition.cs:211-214). 테스트: 2분할에 탭 4개를 열고 새 탭이 폴더를 여는 중에 1분할로 접은 뒤 해제해도 예외 없이 끝나고, 썸네일 구현체는 닫혀 있다 (tests/FlexDir.Host.Tests/Composition/AppCompositionTests.cs:236-278).
   4. 두 번 해제해도 안전하다 (두 번째는 아무 일도 안 함) (src/FlexDir.Host/Composition/AppComposition.cs:225-230), (tests/FlexDir.Host.Tests/Composition/AppCompositionTests.cs:304-312).
5. 트레이 아이콘이 사라진다 (해제는 선언 역순: 트레이 → 트레이 아이콘 이미지 → 수명 토큰 → `FirstItem` 계측기 구독 해제) (src/FlexDir.Host/Program.cs:131-167).
6. **마지막에** 단일 인스턴스 뮤텍스가 놓인다 (src/FlexDir.Host/Program.cs:40).
7. 종료 코드는 메시지 펌프의 반환값이다 (src/FlexDir.Host/Program.cs:179, 192).

사용자에게 보이는 결과:
- 트레이 아이콘은 저장과 정리가 끝날 때까지 남아 있다 (5번이 3·4번 뒤) (src/FlexDir.Host/Program.cs:157-190).
- **정리 도중(1번 이후 6번 이전)에 앱을 실행하면** 뮤텍스는 아직 잡혀 있고 파이프 서버는 이미 닫혀 있다. 그 실행은 두 번째 실행으로 판정되어 최대 3초 기다린 뒤 코드 1 로 끝나고, **창은 뜨지 않는다** (src/FlexDir.Host/Program.cs:40-50), (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:28-32, 139-143).
- shell 구현체(STA 워커)는 창이 닫힐(숨을) 때 닫지 않는다. 닫는 시점은 완전 종료 하나뿐이다 (src/FlexDir.Host/Composition/AppComposition.cs:53-58, 218-221).

### 10.3 세션 종료

- 로그오프·재부팅 신호를 받으면 전역 상태 저장을 **끝날 때까지 기다린다.** 창을 띄워 둔 채 재부팅하는 사용자에게는 이것이 마지막 저장 기회다 (닫기가 숨기기이므로) (src/FlexDir.Host/Program.cs:102-107).
- 종료를 취소하거나 지연 사유를 OS 에 등록하지 않는다 (src/FlexDir.Host/Program.cs:106-107).

## 11. 처리되지 않은 예외와 오류 로그

### 11.1 무엇을 잡는가

- **UI 스레드(디스패처) 미처리 예외 하나만** 잡는다 (src/FlexDir.Host/Program.cs:93-100).
- 다른 스레드의 미처리 예외(`AppDomain.UnhandledException`), 관측되지 않은 Task 예외(`TaskScheduler.UnobservedTaskException`)에는 처리기가 없다 (src/FlexDir.Host/Program.cs 전체).
- 따라서 버려지는 비동기 작업(첫 활성화 §2.3, 활성화 루프, 업데이트 확인, 계측 기록) 안의 실패는 알림 바에도 `error.log` 에도 나타나지 않는다 (src/FlexDir.Host/Program.cs:138-150, 172-176).

### 11.2 처리 순서

UI 스레드 예외 하나가 오면 (src/FlexDir.Host/Program.cs:93-100):
1. **살릴지 판정한다** (충돌 알림 판정, §11.3). 판정이 먼저인 것은 그 결과를 로그 줄에 적기 때문이다.
2. 오류 로그에 **동기로** 한 항목을 쓴다 (판정 결과 포함).
3. 살리기로 했으면 예외를 처리됨으로 표시한다 → 앱이 계속 돈다. 아니면 처리되지 않은 채 두어 → 프로세스가 죽는다.

- 함정: 기록이 비동기면, 치명 판정일 때 처리기가 끝나자마자 프로세스가 죽어 **정확히 가장 필요한 줄**을 잃는다. 기록은 반드시 동기로 끝낸 뒤 처리기를 빠져나간다 (src/FlexDir.Host/Program.cs:88-90), (src/FlexDir.Host/Diagnostics/ErrorLog.cs:20-25).
- 함정: 예외를 처리됨으로 표시하면 Windows 이벤트 로그의 `.NET Runtime` 항목(관리 스택)이 남지 않는다. 살리기와 남기기는 짝이어야 한다 (src/FlexDir.Host/Diagnostics/ErrorLog.cs:9-14).

### 11.3 살릴지 판정 (충돌 한도)

| 상수 | 값 | 출처 |
|---|---|---|
| 한도 안에서 살려 주는 횟수 | 5 | (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:47) |
| 시간 창 | 1분 | (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:53) |

알고리즘 (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:102-131):
1. 현재 시각(UTC)을 읽는다.
2. 기억된 "살려 준 시각" 들 가운데 `지금 − 그 시각 > 1분` 인 것을 앞에서부터 버린다 (정확히 1분 된 것은 아직 센다).
3. 남은 개수가 5 이상이면 **포기(false)** — 알림 바를 건드리지 않고(마지막 문구 유지), 시각도 더하지 않는다.
4. 아니면 지금 시각을 더하고, 알림 바 문구를 바꾸고 보이게 한 뒤 **살림(true)**.

- 예외의 종류로 가르지 않는다. 빈도만 본다 (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:25-29).
- 한도는 프로세스 평생 예산이 아니라 각 사고 시각 기준의 이동 창이다. "마지막 사고로부터 1분" 이 아니다 (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:49-62).
- 한도 판정은 UI 스레드에서만 일어난다 (잠금 없음) (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:97-100).

| 시나리오 | 결과 | 출처 |
|---|---|---|
| 처음 상태 | 바 숨김, 문구 없음 | (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:28-35) |
| 첫 사고 | 살림, 바 보임 | (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:39-49) |
| 같은 순간 5번 | 5번 모두 살림 | (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:147-156) |
| 같은 순간 6번째 | 포기, 문구는 5번째 것 그대로 | (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:158-189) |
| 5번 뒤 1분 1초 경과 후 | 다시 살림 | (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:193-208) |
| 1분 1초 간격으로 15번 | 매번 살림 | (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:210-222) |
| 6초 간격으로 5번 뒤 6번째 | 포기 (모두 1분 안) | (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:224-239) |
| 사고 → 닫기를 5번 반복 후 6번째 | 포기 — 닫기는 한도를 되돌리지 않는다 | (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:129-143) |
| 사고 → 닫기 → 사고 | 다시 살리고 바가 다시 뜬다 | (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:115-127) |

### 11.4 충돌 알림 바 (같은 프로세스 안에서만)

- 문구: `문제가 생겼지만 계속 쓸 수 있습니다 — {예외 타입 짧은 이름} (error.log)` — 대시는 U+2014(—). 예: `문제가 생겼지만 계속 쓸 수 있습니다 — InvalidOperationException (error.log)`. 예외 메시지 전문은 넣지 않는다 (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:124-127).
- 실제 예외의 타입 이름을 쓴다. 두 번째 사고는 첫 문구를 **대체**한다(쌓이지 않음) (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:63-99).
- 위치: 메인 창의 새 버전 알림 바 바로 아래, 상태표시줄 바로 위. 배경은 선택 색 토큰, 위쪽 1px 테두리(선 색 토큰), 안쪽 여백 좌우 12·상하 6, 글자는 오류 색 토큰, 한 줄(넘치면 말줄임표). 오른쪽 끝에 `닫기` 버튼 (src/FlexDir.App/Views/MainWindow.xaml:2602-2623).
- `닫기`: 문구를 지우고 바를 숨긴다. "봤다" 일 뿐 다음 사고는 다시 뜬다 (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:133-145).
- **다음 실행에 뜨는 충돌 알림은 없다.** 알림 상태는 메모리에만 있고, 시작 경로 어디에서도 `error.log` 나 지난 충돌 여부를 읽지 않는다. 치명 예외로 죽은 뒤 다시 실행해도 아무 알림이 없다 (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:55-65), (src/FlexDir.Host/Program.cs 전체).

### 11.5 오류 로그 파일 (`error.log`)

| 항목 | 값 | 출처 |
|---|---|---|
| 경로 | `%APPDATA%\flex-dir\error.log` | (src/FlexDir.Host/Program.cs:63, 91), (src/FlexDir.Host/Diagnostics/ErrorLog.cs:45) |
| 쓰기 방식 | 덧붙이기, 동기, 잠금 없음 | (src/FlexDir.Host/Diagnostics/ErrorLog.cs:71-92) |
| 인코딩 | UTF-8, BOM 없음 (.NET 기본) | (src/FlexDir.Host/Diagnostics/ErrorLog.cs:86) |
| 폴더 없음 | 먼저 만든다 | (tests/FlexDir.Host.Tests/Diagnostics/ErrorLogTests.cs:114-123) |
| 쓰기 실패 | 조용히 삼킨다 — 예외 처리기 안에서 던지면 살리려던 프로세스를 로그가 죽인다 | (tests/FlexDir.Host.Tests/Diagnostics/ErrorLogTests.cs:125-137) |
| 크기 제한·회전 | 없음 (계속 덧붙인다) | (src/FlexDir.Host/Diagnostics/ErrorLog.cs:71-92) |

항목 형식 (src/FlexDir.Host/Diagnostics/ErrorLog.cs:33-37, 76-86):

```
{시각}\t{recovered|fatal}\t{예외 전문}\r\n\r\n
```

- 시각: `yyyy-MM-ddTHH:mm:sszzz`, 불변 문화권, 로컬 시각과 오프셋. 예 `2026-08-11T14:23:11+09:00`.
- 판정: 살렸으면 `recovered`, 포기했으면 `fatal`.
- 예외 전문: .NET `Exception.ToString()` — 첫 줄이 `전체 타입 이름: 메시지` 이고 그 뒤로 내부 예외와 **스택 트레이스**가 여러 줄 이어진다. 타입을 따로 적지 않는다.
- 항목은 **빈 줄 하나**로 끝난다 (줄바꿈 두 번). 2건을 쓰면 `\r\n\r\n` 구분이 정확히 2개 (tests/FlexDir.Host.Tests/Diagnostics/ErrorLogTests.cs:102-112).

| 테스트 입력 | 파일 내용 | 출처 |
|---|---|---|
| 2026-08-11 14:23:11 +09:00, 살림, `InvalidOperationException("우클릭 한 번에 죽었다")` | `2026-08-11T14:23:11+09:00\trecovered\t` 로 시작, 타입 이름·메시지 포함 | (tests/FlexDir.Host.Tests/Diagnostics/ErrorLogTests.cs:50-62) |
| 같은 시각, 포기 | `2026-08-11T14:23:11+09:00\tfatal\t` 로 시작 | (tests/FlexDir.Host.Tests/Diagnostics/ErrorLogTests.cs:76-86) |
| 던져서 만든 예외 | 스택에 던진 함수 이름이 남음 | (tests/FlexDir.Host.Tests/Diagnostics/ErrorLogTests.cs:64-74) |

- 파일 이름 `error.log` 는 충돌 알림 문구가 가리키는 이름과 같아야 한다 (tests/FlexDir.Host.Tests/Diagnostics/ErrorLogTests.cs:143-149).

## 12. 성능 로그 (`perf.log`)

### 12.1 파일과 줄 형식

| 항목 | 값 | 출처 |
|---|---|---|
| 경로 | `%APPDATA%\flex-dir\perf.log` | (src/FlexDir.Host/Program.cs:63, 82), (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:36) |
| 쓰기 방식 | 한 측정당 한 줄 덧붙이기, 비동기, **한 번에 하나씩 직렬화** | (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:40-48, 100-117) |
| 하루 한 줄로 접기 | 없음 — 매번의 수치를 모두 남긴다 | (tests/FlexDir.Host.Tests/Diagnostics/PerformanceLogTests.cs:77-87) |
| 폴더 없음 | 먼저 만든다 | (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:104) |
| 쓰기 실패 | 조용히 삼킨다 (취소만 예외로 나감) — 계측 때문에 앱이 안 뜨면 안 된다 | (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:110-113), (tests/FlexDir.Host.Tests/Diagnostics/PerformanceLogTests.cs:103-116) |
| 음수 시간 | 거부(예외) — 파일에 남기지 않는다 | (tests/FlexDir.Host.Tests/Diagnostics/PerformanceLogTests.cs:118-128) |
| 크기 제한·회전 | 없음 | (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:80-118) |

줄 형식 (탭 구분, 줄 끝 `\r\n`) (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:28-32, 92-98):

```
{시각}\t{지점}\t{걸린 ms}\t{예산 ms}\t{ok|over}
```

- 시각: `yyyy-MM-ddTHH:mm:sszzz`, 불변 문화권, 로컬 시각과 오프셋.
- 지점: `ColdStart` | `WindowShown` | `FirstItem` (영문 그대로).
- 걸린 ms·예산 ms: 정수 밀리초, **소수점 버림**.
- 판정: `걸린 시간 <= 예산` 이면 `ok`(같으면 ok), 아니면 `over`. 버림 전 시간으로 비교한다.

| 지점 | 예산 | 무엇을 재는가 |
|---|---|---|
| `ColdStart` | 1500 ms | 프로세스 생성 → 조립 완료 (상주 프로세스당 1회) |
| `WindowShown` | 100 ms | 활성화가 창 표시를 맡긴 순간 → 표시 호출 완료 (매 활성화) |
| `FirstItem` | 150 ms | 폴더 전환 → 첫 항목이 목록에 붙음 (매 폴더 전환) |

(src/FlexDir.Host/Diagnostics/PerformanceLog.cs:10-20, 65-71), (tests/FlexDir.Host.Tests/Diagnostics/PerformanceLogTests.cs:41-50)

| 테스트 입력 | 줄 | 출처 |
|---|---|---|
| `ColdStart`, 812ms, 2026-08-05 09:00:00 +09:00 | `2026-08-05T09:00:00+09:00\tColdStart\t812\t1500\tok` | (tests/FlexDir.Host.Tests/Diagnostics/PerformanceLogTests.cs:56-64) |
| `FirstItem`, 400ms | `…\tFirstItem\t400\t150\tover` | (tests/FlexDir.Host.Tests/Diagnostics/PerformanceLogTests.cs:66-75) |
| `WindowShown`, 42ms | `…\tWindowShown\t42\t100\tok` | (tests/FlexDir.Host.Tests/Startup/WindowPresenterTests.cs:63-75) |
| `FirstItem`, 0ms | `…\tFirstItem\t0\t150\tok` | (tests/FlexDir.Host.Tests/Diagnostics/FirstItemMeterTests.cs:59-69) |
| 동시에 20번 기록 | 20줄 모두 남음 | (tests/FlexDir.Host.Tests/Diagnostics/PerformanceLogTests.cs:92-101) |

- 함정: 기록을 겹쳐 부르면 같은 파일을 두 곳에서 열어 공유 위반이 나는데, 실패를 삼키므로 **줄이 조용히 사라진다.** 기록은 직렬화해야 한다 (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:40-48).
- 계측 파일은 하나다. 지점마다 기록기를 따로 만들지 않는다 (src/FlexDir.Host/Program.cs:81-82).
- 별도 측정 도구·명령은 없다. 앱이 실사용 중에 남기고, 읽는 방법은 파일을 여는 것뿐이다 (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:24-27).

### 12.2 `ColdStart`

- **트레이 아이콘을 만든 직후, 메시지 펌프를 돌리기 직전**에 잰다 (src/FlexDir.Host/Program.cs:170-176).
- 값 = 지금 벽시계(로컬) − 이 프로세스의 시작 시각(OS 가 기록한 프로세스 생성 시각). 따라서 Velopack 훅 처리·뮤텍스·조립·창 생성·트레이 생성이 포함되고, 창이 실제로 보이는 시간은 포함되지 않는다 (src/FlexDir.Host/Program.cs:174).
- 기록은 기다리지 않는다. 수명 토큰을 넘기므로 매우 빠른 종료 시 취소될 수 있다 (src/FlexDir.Host/Program.cs:172-176).
- 두 번째 실행은 `ColdStart` 를 남기지 않는다 (src/FlexDir.Host/Program.cs:43-50).

### 12.3 `WindowShown`

- 활성화마다 잰다 (첫 실행·두 번째 실행·트레이) (tests/FlexDir.Host.Tests/Startup/WindowPresenterTests.cs:77-87).
- 시작: 활성화가 창 표시를 맡긴 순간(단조 타임스탬프). 끝: UI 스레드에서 `Show()`+`Activate()` 호출이 끝나 그 결과가 돌아온 순간. **화면에 실제로 그려진 시점이 아니다** — UI 큐 대기 + 표시 호출 시간이다 (src/FlexDir.Host/Startup/WindowPresenter.cs:37-48), (src/FlexDir.Host/Program.cs:109-116).
- 단조 타임스탬프로 잰다. 벽시계로 재면 표시 중 시각 조정(NTP)으로 음수가 될 수 있고 그 값은 기록이 거부한다 (src/FlexDir.Host/Startup/WindowPresenter.cs:39-41).
- 표시가 실패(예외)하면 기록하지 않고 예외를 그대로 낸다 — 뜨지 않은 창의 시간은 수치가 아니다 (tests/FlexDir.Host.Tests/Startup/WindowPresenterTests.cs:89-99).
- 첫 실행의 창 표시는 메시지 펌프가 돌기 전에 큐에 들어가므로, **첫 `WindowShown` 값에는 펌프가 시작될 때까지의 대기가 섞인다** (src/FlexDir.Host/Program.cs:135-138, 178-179).

### 12.4 `FirstItem`

- **조립 시점의 활성 탭 하나(0번 페인의 첫 탭)만** 관찰한다. 런타임에 생긴 탭·페인, 탭 전환으로 활성이 된 다른 탭은 재지 않는다 (src/FlexDir.Host/Program.cs:124-131).
- 시작 때의 계측은 정상이다. 복원은 조립 때 만든 탭을 활성 자리의 탭으로 **그대로 쓰고**(버리고 새로 만들지 않는다), 시작 폴더 열기도 그 탭에서 일어난다. 0번 페인은 복원이 새로 만들지 않는다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:702-708, 742 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:969-996).
- 규칙 (src/FlexDir.Host/Diagnostics/FirstItemMeter.cs:56-100):
  1. 그 탭의 **현재 위치가 바뀌면** 계측을 켜고(armed) 시작 타임스탬프를 잡는다. 같은 폴더 다시 읽기(새로 고침·감시 갱신)는 위치가 바뀌지 않으므로 재지 않는다.
  2. 켜진 상태에서 탭 상태가 `Empty` 또는 `Error` 가 되면 계측을 끈다 (빈 폴더·열기 실패).
  3. 켜진 상태에서 **목록에 첫 변경 이벤트**가 오면 계측을 끈다. 이때 목록 항목 수가 0 이면 아무것도 남기지 않는다(0ms 로 남기면 평균이 거짓말한다). 1 이상이면 그 순간의 경과 시간과 시각으로 `FirstItem` 을 기록한다.
  4. 기록은 앞선 기록 뒤에 이어 붙인다 — 진행 중 기록 전체를 기다릴 수 있다(종료 경로 §10.2-2). 경과 시간과 시각은 이벤트 순간 값이다(앞 기록을 기다린 시간이 섞이지 않는다) (src/FlexDir.Host/Diagnostics/FirstItemMeter.cs:96-113).

| 시나리오 | 결과 | 출처 |
|---|---|---|
| 항목 있는 폴더 열기 | 1줄 | (tests/FlexDir.Host.Tests/Diagnostics/FirstItemMeterTests.cs:59-69) |
| 빈 폴더 열기 | 0줄 | (tests/FlexDir.Host.Tests/Diagnostics/FirstItemMeterTests.cs:71-82) |
| 빈 폴더 연 뒤 5분 지나 감시가 항목을 붙임 | 0줄 | (tests/FlexDir.Host.Tests/Diagnostics/FirstItemMeterTests.cs:84-98) |
| 두 폴더를 차례로 열기 | 2줄 | (tests/FlexDir.Host.Tests/Diagnostics/FirstItemMeterTests.cs:100-111) |
| 8번 연속 전환 | 8줄 (마지막 것만이 아님) | (tests/FlexDir.Host.Tests/Diagnostics/FirstItemMeterTests.cs:113-130) |
| 계측기 해제 후 열기 | 0줄 | (tests/FlexDir.Host.Tests/Diagnostics/FirstItemMeterTests.cs:132-143) |

- 함정: 위치가 바뀐 뒤 첫 배치보다 먼저 "항목 0개짜리 목록 변경"(비우기 등)이 오면 그 전환의 수치는 남지 않는다. 판정은 "전환 뒤 첫 목록 변경" 하나뿐이다 (src/FlexDir.Host/Diagnostics/FirstItemMeter.cs:86-94).
- 두 신호는 모두 UI 스레드에서 오므로 잠금이 없다 (src/FlexDir.Host/Diagnostics/FirstItemMeter.cs:17-18).

## 13. 앱 데이터 폴더

| 항목 | 값 | 출처 |
|---|---|---|
| 위치 | `%APPDATA%\flex-dir` (Roaming AppData) | (src/FlexDir.Host/Composition/AppComposition.cs:90-91), (tests/FlexDir.Host.Tests/Composition/AppCompositionTests.cs:314-323) |
| 설치 폴더와 다를 것 | `%LOCALAPPDATA%\flex-dir` 가 **아니다** — 그곳은 설치기가 관리하는 폴더라 갱신·제거 때 사용자 데이터가 사라질 수 있다 | (tests/FlexDir.Host.Tests/Composition/AppCompositionTests.cs:325-338), (src/FlexDir.Host/Composition/AppComposition.cs:79-88) |
| 만드는 시점 | 경로를 정할 때 만들지 않는다. 각 파일을 처음 쓸 때 쓰는 쪽이 만든다 | (src/FlexDir.Host/Composition/AppComposition.cs:77-78), (src/FlexDir.Host/Diagnostics/ErrorLog.cs:84) |
| 포터블·설치 구분 | 없음 — 어떻게 실행하든 같은 폴더 | (src/FlexDir.Host/Program.cs:63) |

이 폴더에 생기는 파일 (형식은 각 담당 명세 영역):

| 파일 | 쓰는 곳 | 출처 |
|---|---|---|
| `error.log` | 오류 로그 (§11.5) | (src/FlexDir.Host/Diagnostics/ErrorLog.cs:45) |
| `perf.log` | 성능 로그 (§12) | (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:36) |
| `usage.log` | 사용 기록 (활성화마다) | (src/FlexDir.Shell/Usage/FileUsageLog.cs:23) |
| `view-state.json` | 전역·폴더별 뷰 상태 | (src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:21) |
| `favorites.json` | 즐겨찾기 | (src/FlexDir.Shell/Favorites/JsonFavoriteStore.cs:25) |
| `settings.json` | 설정 | (src/FlexDir.Shell/Settings/JsonSettingsStore.cs:31) |

- 함정: `PerformanceLog.cs` 의 주석과 일부 테스트 주석은 `%LOCALAPPDATA%\flex-dir\perf.log` 라고 적고 있지만 **낡은 서술이다.** 실제 경로는 조립이 넘기는 `%APPDATA%\flex-dir` 다 (src/FlexDir.Host/Diagnostics/PerformanceLog.cs:23), (src/FlexDir.Host/Program.cs:63, 82).
- 함정: 상태 폴더를 Velopack 설치 폴더(`%LOCALAPPDATA%\flex-dir`)와 같은 경로에 두면 사용자 파일이 `current\`·`packages\`·`Update.exe` 와 섞이고, 갱신·제거가 그것을 지울 수 있다 (src/FlexDir.Host/Composition/AppComposition.cs:79-88).
- `%LOCALAPPDATA%\flex-dir` 쪽에 있는 상태 파일은 읽지도 옮기지도 않는다 (src/FlexDir.Host/ 전체).

## 14. 설치와 업데이트

### 14.1 설치

| 항목 | 값 | 출처 |
|---|---|---|
| 설치 기술 | Velopack | (src/FlexDir.Shell/FlexDir.Shell.csproj:20) |
| 패키지 id | `flex-dir` | (tests/FlexDir.Host.Tests/Composition/AppCompositionTests.cs:328-330) — 테스트 주석에만 있음 |
| 설치 위치 | `%LOCALAPPDATA%\flex-dir` (사용자별). 그 안에 `current\`, `packages\`, `Update.exe` | (tests/FlexDir.Host.Tests/Composition/AppCompositionTests.cs:328-335), (src/FlexDir.Host/Composition/AppComposition.cs:80-83) — 주석에만 있음 |
| 설치 중 호출 처리 | §2.1-1 (Velopack 훅, 창을 띄우지 않고 끝남) | (src/FlexDir.Host/Program.cs:35-38) |

### 14.2 업데이트 원본

| 항목 | 값 | 출처 |
|---|---|---|
| 피드 | GitHub 릴리스, 저장소 `https://github.com/solitasroh/flex-dir` | (src/FlexDir.Host/Composition/AppComposition.cs:62-66) |
| 인증 토큰 | 없음 (공개 저장소) | (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:69-70) |
| 프리릴리스 | 받지 않음 (`prerelease: false`) | (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:70) |
| 비교 기준 | 설치된 버전과 피드 최신 버전 비교 — 버전 정본은 `Directory.Build.props` 의 `0.9.4`. 올리지 않고 릴리스하면 아무도 갱신되지 않는다 | (Directory.Build.props:8-18) |

### 14.3 업데이트 확인 흐름

언제: **상주 프로세스 시작 때 한 번**(기다리지 않음)과 **설정 창의 수동 확인**뿐이다. 상주 중 주기적 확인은 없다 (src/FlexDir.Host/Program.cs:147-150), (src/FlexDir.App/ViewModels/UpdateViewModel.cs:89-101).

1. 취소됐으면 즉시 취소 (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:75).
2. **설치된 실행인지 네트워크보다 먼저 본다.** Velopack 로케이터가 없거나(부트스트랩 전 — 테스트·`dotnet run`) 설치되지 않은 실행이면 "새 버전 없음" 으로 끝난다. 네트워크에 닿지 않는다(2초 미만) (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:52-82), (tests/FlexDir.Shell.Tests/Updates/VelopackUpdateSourceTests.cs:25-43).
   - 함정: 업데이트 매니저를 Velopack 부트스트랩 전에 만들면 던진다. 조립 시점에 만들면 업데이트와 무관한 앱 전체가 못 뜬다 — 처음 필요할 때 만든다 (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:52-61).
3. 피드를 확인한다(워커 스레드, Velopack 확인 자체에는 취소가 없어 취소는 결과를 버리는 것까지) (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:84-88).
4. 결과가 없거나 **다운그레이드**면 "새 버전 없음". 피드에서 릴리스를 내리면 다운그레이드가 되는데, 그것을 새 버전으로 알리지 않는다 (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:91-96).
5. 새 버전이 있으면 **알리기 전에 먼저 내려받는다** (진행률 표시 없음) (src/FlexDir.App/ViewModels/UpdateViewModel.cs:106-113), (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:101-109).
6. 받은 뒤 UI 스레드에서 알림 바를 띄운다 (src/FlexDir.App/ViewModels/UpdateViewModel.cs:115-120).
7. 어떤 실패(피드 불통·받기 중단·취소)도 **조용하다** — 자동 확인은 아무것도 알리지 않고, 다음 실행이 다시 확인한다 (src/FlexDir.App/ViewModels/UpdateViewModel.cs:41-46, 124-133).

- 받기·적용은 마지막 확인이 찾은 버전과 정확히 같은 버전 문자열에 대해서만 된다. 확인하지 않은 버전을 요구하면 오류 `확인이 찾은 버전이 아니다: '{버전}'. 받기·적용은 CheckAsync 가 낸 것만 받는다.` (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:126-140), (tests/FlexDir.Shell.Tests/Updates/VelopackUpdateSourceTests.cs:89-99).

### 14.4 새 버전 알림 바와 적용

- 문구: `새 버전 {버전} 이 준비됐습니다.` — 버전은 굵게(SemiBold). 버튼은 오른쪽에 `지금 설치`, 그보다 더 바깥 오른쪽 끝에 `나중에` (src/FlexDir.App/Views/MainWindow.xaml:2585-2598).
- 위치: 상태표시줄 바로 위(충돌 알림 바보다 위). 목록을 밀어내며 가리지 않는다. 배경 선택 색 토큰, 위쪽 1px 테두리, 여백 12·6 (src/FlexDir.App/Views/MainWindow.xaml:2578-2584).
- `지금 설치`: 받아 둔 업데이트를 적용하고 앱을 재시작한다. 돌아오지 않는다(프로세스 교체). 받아 둔 것이 없으면(알림을 접은 뒤) 아무 일도 하지 않는다 (src/FlexDir.App/ViewModels/UpdateViewModel.cs:136-149).
- `나중에`: 알림만 접는다. **설치를 미루는 것이 아니라 재시작을 미루는 것이다** — 받아 둔 패키지는 다음 실행의 시작 지점(§2.1-1)에서 적용되므로 그 실행은 이미 새 버전이고 알림은 다시 뜨지 않는다. 앱이 스스로 재시작하는 일은 없다 (src/FlexDir.App/ViewModels/UpdateViewModel.cs:151-167).

### 14.5 설치되지 않은 실행 (빌드 산출물 직접 실행 등)

- Velopack 훅 처리는 아무것도 하지 않는다 (src/FlexDir.Host/Program.cs:37).
- 업데이트 확인은 네트워크 없이 "새 버전 없음" 으로 끝나고 알림 바는 뜨지 않는다 (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:77-82).
- 단일 인스턴스·트레이·앱 데이터 폴더(`%APPDATA%\flex-dir`)는 설치본과 **같다** — 설치본과 직접 실행본을 동시에 켜면 같은 뮤텍스 이름이라 하나만 상주한다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:26), (src/FlexDir.Host/Program.cs:63).

## 15. 제품 버전 표기

- 표시 문자열은 실행 파일에 실린 정보 버전(`AssemblyInformationalVersion`)에서 만든다. 상수를 따로 두지 않는다 (src/FlexDir.Host/Startup/ProductVersion.cs:20-29).
- 이 문자열은 설정 창의 정보 영역에 표시된다 (설정 명세 영역) (src/FlexDir.Host/Composition/AppComposition.cs:188-198).

규칙 (src/FlexDir.Host/Startup/ProductVersion.cs:42-54):
1. 정보 버전이 비어 있지 않으면: 첫 `+` 부터 끝까지(빌드 메타데이터, 커밋 해시 등)를 잘라 낸다. `-` 프리릴리스 꼬리는 남긴다.
2. 정보 버전이 없거나 공백뿐이면 어셈블리 버전을 쓴다.
3. 둘 다 없으면 `알 수 없음`. 던지지 않는다 (던지면 조립 경로에서 앱이 안 뜬다).

| 정보 버전 | 어셈블리 버전 | 표시 | 출처 |
|---|---|---|---|
| `0.3.1` | `1.2.3.4` | `0.3.1` | (tests/FlexDir.Host.Tests/Startup/ProductVersionTests.cs:23-27) |
| `0.3.1+7f2c9a1e0b5d4c3a2b1908f7e6d5c4b3a2910fed` | `1.2.3.4` | `0.3.1` | (tests/FlexDir.Host.Tests/Startup/ProductVersionTests.cs:29-36) |
| `0.4.0-rc.1` | `1.2.3.4` | `0.4.0-rc.1` | (tests/FlexDir.Host.Tests/Startup/ProductVersionTests.cs:38-44) |
| (없음) 또는 `   ` | `1.2.3.4` | `1.2.3.4` | (tests/FlexDir.Host.Tests/Startup/ProductVersionTests.cs:46-52) |
| (없음) | (없음) | `알 수 없음` | (tests/FlexDir.Host.Tests/Startup/ProductVersionTests.cs:54-59) |

- 현재 빌드에서는 `0.9.4` 가 표시된다 (`+` 가 들어가지 않음) (Directory.Build.props:18), (tests/FlexDir.Host.Tests/Startup/ProductVersionTests.cs:61-78).

## 16. 기존 설치본이 새 버전으로 갱신될 때 유지해야 하는 것

새 구현이 같은 설치본 위에 Velopack 업데이트로 올라가려면(또는 같은 사용자 데이터를 이어 쓰려면) 아래가 바뀌지 않아야 한다.

| 유지할 것 | 값 | 바뀌면 | 출처 |
|---|---|---|---|
| 패키지 id | `flex-dir` | 기존 설치본이 새 패키지를 자기 업데이트로 인식하지 못한다 | (tests/FlexDir.Host.Tests/Composition/AppCompositionTests.cs:328-330) |
| 피드 | `https://github.com/solitasroh/flex-dir` GitHub 릴리스, 토큰 없음, 프리릴리스 제외 | 기존 설치본(0.9.4 이하)은 이 피드만 본다 — 새 릴리스를 여기 올리지 않으면 아무도 갱신되지 않는다 | (src/FlexDir.Host/Composition/AppComposition.cs:66), (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:69-70) |
| 버전 | `0.9.4` 보다 큰 semver, 프리릴리스 꼬리 없이 | 같거나 낮으면 갱신이 아니거나 다운그레이드로 무시된다 | (Directory.Build.props:18), (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:91-96) |
| 앱 데이터 폴더 | `%APPDATA%\flex-dir` 와 그 안 파일 이름 6개(§13) | 사용 기록·뷰 상태·즐겨찾기·설정이 이어지지 않는다 | (src/FlexDir.Host/Composition/AppComposition.cs:90-91) |
| 단일 인스턴스 이름 | 뮤텍스·파이프 `flex-dir-single-instance`, 파이프 형식(§3.2) | 업데이트 적용 순간 옛 버전과 새 버전이 서로를 못 알아봐 둘 다 상주할 수 있다 | (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:26) |
| 실행 파일 이름 | `FlexDir.Host.exe` | Velopack 의 바로가기·시작 경로가 가리키는 주 실행 파일 이름. 바꾸면 기존 바로가기가 깨질 수 있다 (`## 불확실한 것` 참조) | (src/FlexDir.Host/FlexDir.Host.csproj:4-16) |
| Velopack 훅 처리 위치 | 진입 직후, 다른 무엇보다 먼저 | 설치·갱신 중 창이 뜨고 뮤텍스가 잡힌다 | (src/FlexDir.Host/Program.cs:35-38) |

## 불확실한 것

코드에서 읽었으나 실제 결과가 OS·라이브러리 동작에 달려 확정할 수 없는 것들이다.

1. **최소화된 창의 재활성화.** 활성화는 `Show()`+`Activate()` 만 하고 창 상태를 바꾸지 않는다(§7). 최소화(작업표시줄 최소화) 상태에서 두 번째 실행·트레이 더블클릭을 했을 때 창이 펼쳐지는지, 작업표시줄에 머문 채 활성화만 되는지 코드만으로는 알 수 없다. 숨김(닫기) 상태에서 다시 보이는 경로는 확실히 동작한다(§6.1).
2. **포그라운드 가져오기.** 두 번째 실행이 `AllowSetForegroundWindow` 를 부르지 않으므로, 상주 프로세스의 `Activate()` 가 Windows 포그라운드 잠금에 막혀 창이 앞으로 오지 않고 작업표시줄만 깜박일 수 있다. 실제로 어떻게 보이는지 확인되지 않았다.
3. **세션 간 이름 충돌.** (두 번째 실행 쪽에서 접근 거부 같은 예외가 나면 §3.2 대로 그 프로세스가 조용히 죽는다.) 뮤텍스 이름에 접두사가 없어 세션별(Local) 네임스페이스에 생기지만, 파이프 `\\.\pipe\flex-dir-single-instance` 는 기계 전체에서 하나다. 같은 기계에서 두 사용자가 동시에 쓰면 (a) 두 번째 사용자의 상주 프로세스가 파이프 서버를 못 만들 수 있고 — 서버 생성은 `IOException` 처리 범위 밖이라 받기 루프가 끝나 그 프로세스는 이후 두 번째 실행을 모두 잃는다 (src/FlexDir.Host/SingleInstance/SingleInstanceGate.cs:78-92), (b) 두 번째 사용자의 두 번째 실행이 첫 사용자의 프로세스로 연결될 수 있다. 실제로 깨지는지 확인되지 않았다.
4. **파이프 서버 생성 실패 시.** 위 3과 별개로, 서버 생성이 어떤 이유로든 실패하면 활성화 루프(`RunAsync`)가 기다리는 쪽 없이 실패한 채 끝난다 (src/FlexDir.Host/Program.cs:142). 사용자에게는 "두 번째 실행이 아무것도 안 한다" 로 보일 것으로 추론한다.
5. **완전 종료 때 닫기 처리기.** WPF 는 종료 중 닫기 취소를 무시하지만 닫기 처리기 자체는 불릴 수 있다. 불리면 숨기기와 "기다리지 않는 저장" 이 한 번 더 일어나 §10.2-3 의 저장과 겹친다 (src/FlexDir.App/Views/ResidentWindow.cs:96-112). 뷰 상태 저장소가 쓰기를 직렬화한다는 주석이 있으나 이 겹침의 실제 순서는 확인하지 않았다.
6. **세션 종료 뒤 정리.** 세션 종료 처리기에서 저장을 기다린 뒤 WPF 가 애플리케이션을 종료시켜 §10.2 정리 순서까지 이어지는지, 그 전에 OS 가 프로세스를 끝내는지는 OS 타이밍에 달려 있다.
7. **"지금 설치" 와 정리 순서.** `ApplyUpdatesAndRestart` 가 프로세스를 바로 끝내는지(§10.2 의 저장·해제를 건너뛰는지), 애플리케이션 종료를 거치는지는 Velopack 내부 동작이다. 저장을 건너뛴다면 마지막 창 닫기·비활성화 이후의 변경이 사라진다.
8. **상주 중 두 번째 실행이 받아 둔 업데이트를 적용하는가.** 두 번째 실행도 `VelopackApp.Build().Run()` 을 먼저 지난다(§2.1). 받아 둔 패키지가 있는 상태에서 상주 프로세스가 살아 있을 때 두 번째 실행이 적용을 시도하는지, 시도하면 상주 프로세스와 어떻게 맞물리는지 코드로는 알 수 없다.
9. **포장 세부.** 포장 스크립트가 작업 트리에서 지워져 다음을 확인할 수 없다: vpk 의 주 실행 파일 지정값(설치본 안의 exe 이름이 `FlexDir.Host.exe` 그대로인지, 다른 이름으로 바꿔 실었는지), 바로가기의 위치·이름(시작 메뉴·바탕화면 여부와 표시 이름), 채널 이름, 포터블 zip 제공 여부와 포터블판에서 Velopack 의 "설치됨" 판정 값. 포터블판에서 업데이트 확인이 동작하는지는 그 판정 값에 달려 있다.
11. **DPI 인식 수준.** manifest 가 없어 .NET 9 WPF 기본값을 따른다. 그 기본값(시스템 DPI 인식인지 모니터별 인식인지)을 코드에서 확인하지 않았다. 화면 밖 창 끌어오기(§6.5)는 물리 픽셀로 계산하므로 이 값과 무관하게 설계되어 있다.
12. **치명 예외 뒤 트레이 아이콘.** 치명 예외로 프로세스가 죽으면 트레이 아이콘 해제가 일어나지 않는다. 알림 영역에 아이콘이 마우스를 올릴 때까지 남는지는 OS 동작이다.
