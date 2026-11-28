# Windows shell·OS 연동 동작 명세

이 문서는 flex-dir 이 Windows shell·Win32·COM·레지스트리·디스크 파일과 주고받는 동작을 적는다.
출처는 `src/FlexDir.Shell/` 와 `tests/FlexDir.Shell.Tests/` 이고, 저장 위치·피드 주소처럼 조립에서
정해지는 값은 `src/FlexDir.Host/` 에서 함께 옮겼다. 포트의 의미가 필요한 곳은 `src/FlexDir.Core/` 를
참고했다.

---

## 0. 공통 규칙

### 0.1 경로 표기

- 내부 위치 값(`LocationId.Value`)은 `\\?\C:\…` 또는 `\\?\UNC\server\share\…` 형태다. 사용자에게 보이는
  형태(`DisplayPath`)는 `C:\…` 또는 `\\server\share\…` 다. (src/FlexDir.Core/Locations/LocationId.cs:91-138)
- **shell·Win32·프로세스에 넘기는 경로는 전부 `DisplayPath` 다.** `\\?\` 접두사를 붙여 넘기는 곳은 없다.
  해당 지점: 폴더 열거·단건 조회, 감시, 썸네일·항목 아이콘, 컨텍스트 메뉴 폴더 파싱, 클립보드 `CF_HDROP`,
  파일 조작 항목 열기, 항목 실행(`lpFile`·`lpDirectory`), 외부 도구 작업 디렉터리, 드라이브 용량, 저장 파일
  안의 경로.
  - 함정: shell 파서는 `\\?\` 확장 접두사를 모른다. 내부 표현을 그대로 넘기면 붙여넣기·실행·메뉴가 조용히
    실패한다. (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:101, src/FlexDir.Shell/Activation/ShellItemActivator.cs:105, src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:175, src/FlexDir.Shell/Operations/ShellFileOperations.cs:287, src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:183,408, src/FlexDir.Shell/Tools/ProcessToolLauncher.cs:92-94)
  - 테스트 고정값: 작업 디렉터리 `C:\Temp` → `C:\Temp`, `\\10.10.10.23\home` → `\\10.10.10.23\home`,
    어느 쪽에도 `\\?\` 가 없다. (tests/FlexDir.Shell.Tests/Tools/ProcessToolLauncherTests.cs:70-81)
- 위치 동등성은 `Value` 의 대소문자 무시 비교다. (src/FlexDir.Core/Locations/LocationId.cs:428-431)

### 0.2 스레드 배치

UI 스레드에서 저장소(디스크·네트워크·shell)에 닿는 호출은 하나도 없다. 기능별 실행 위치는 다음과 같다.

| 기능 | 실행 위치 | 스레드 수 | 스레드 이름 |
|---|---|---|---|
| 유형 이름 (`SHGetFileInfoW`) | 전용 STA 워커 | 1 | `flex-dir shell type-names 0` |
| 형식 아이콘·항목 아이콘·썸네일 | 전용 STA 워커 | 4 | `flex-dir shell thumbnails 0..3` |
| 파일 조작 (`IFileOperation`) | 전용 STA 워커 | 2 | `flex-dir shell file operations 0..1` |
| 클립보드 | 전용 STA 워커 | 1 | `flex-dir shell clipboard 0` |
| 항목 실행 (`ShellExecuteExW`) | 전용 STA 워커 | 2 | `flex-dir shell activation 0..1` |
| 컨텍스트 메뉴 | 전용 STA 워커 | 1 | `flex-dir shell context menu 0` |
| 네트워크 위치 (`IShellLinkW`) | 전용 STA 워커 | 1 | `flex-dir shell network places 0` |
| 폴더 열거·단건 조회 | 스레드풀 | — | — |
| 서버 공유 목록 (`WNet*`) | 스레드풀 | — | — |
| 폴더 감시 | `FileSystemWatcher` 자체 I/O 스레드 | — | — |
| 드라이브 목록·용량, 알려진 폴더, 시스템 테마, 외부 도구 탐지·실행, 업데이트 확인 | 스레드풀 | — | — |

(src/FlexDir.Shell/Presentation/ShellTypeNameProvider.cs:28, src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:35-37, src/FlexDir.Shell/Operations/ShellFileOperations.cs:35-37, src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:34-36, src/FlexDir.Shell/Activation/ShellItemActivator.cs:30-32, src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:29-31, src/FlexDir.Shell/Storage/ShellNetworkPlaceList.cs:53-55, src/FlexDir.Shell/Interop/StaWorkQueue.cs:43)

- 워커 수의 근거가 동작을 정한다:
  - 썸네일 4개: 호출자가 동시 요청을 4개로 묶는다. 하나가 네트워크 항목에서 초 단위로 막혀도 나머지가
    돈다. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:30-35)
  - 파일 조작 2개: 두 페인에서 하나씩 걸 수 있어야 하고, 분 단위 복사 중에도 반대편 페인의 조작이 막히면
    안 된다. (src/FlexDir.Shell/Operations/ShellFileOperations.cs:30-35)
  - 항목 실행 2개: shell 이 '연결 프로그램' 대화상자를 띄우면 그 호출이 사용자 답을 기다리며 막힌다.
    그동안 다음 실행이 갇히지 않게 한다. (src/FlexDir.Shell/Activation/ShellItemActivator.cs:26-30)
  - 클립보드 1개: 클립보드는 한 번에 한 스레드만 연다. (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:33-34)
  - 컨텍스트 메뉴 1개: 메뉴는 한 번에 하나다. 메뉴가 떠 있는 동안 워커 하나가 통째로 묶이는 것은 의도다.
    (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:21-29)
- STA 가 필요한 이유: `SHGetFileInfo`·`IFileOperation`·`IContextMenu`·`ShellExecuteEx`(`SEE_MASK_INVOKEIDLIST`)·
  `IShellLink` 는 STA 를 요구한다. 스레드풀은 MTA 다. 모든 STA 기능 테스트가 "작업이 STA 스레드에서 돈다"를
  고정한다. (src/FlexDir.Shell/Interop/StaWorkQueue.cs:5-11, tests/FlexDir.Shell.Tests/Activation/ShellItemActivatorTests.cs:36-51, tests/FlexDir.Shell.Tests/Operations/ShellClipboardBridgeTests.cs:42-73)
- STA 가 필요 없는 기능(드라이브·테마·알려진 폴더·외부 도구)은 블로킹 때문에만 UI 밖으로 보낸다.
  외부 도구 실행은 스레드풀 스레드에서 도는 것을 테스트가 고정한다. (tests/FlexDir.Shell.Tests/Tools/ProcessToolLauncherTests.cs:252-269)
- 함정: 네이티브 핸들(`HICON`·`HBITMAP`·DC·COM 객체·PIDL)은 만든 작업 안에서 해제한다. 워커 밖으로 내보내지
  않는다. 밖으로 나가는 것은 바이트 배열·문자열·HRESULT·위치 값뿐이다. (src/FlexDir.Shell/Interop/StaWorkQueue.cs:17-21, src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:13-17)

### 0.3 Win32 오류 분류

모든 기능이 같은 표로 Win32 코드를 오류 종류로 바꾼다(`Win32ErrorMapping.Classify`). 공유 목록만 자기 표를
따로 쓴다(§3.3).

| Win32 코드 | 이름 | 종류 |
|---|---|---|
| 0 | ERROR_SUCCESS | None |
| 2 | ERROR_FILE_NOT_FOUND | NotFound |
| 3 | ERROR_PATH_NOT_FOUND | NotFound |
| 15 | ERROR_INVALID_DRIVE | NotFound |
| 5 | ERROR_ACCESS_DENIED | AccessDenied |
| 19 | ERROR_WRITE_PROTECT | AccessDenied |
| 1314 | ERROR_PRIVILEGE_NOT_HELD | AccessDenied |
| 21 | ERROR_NOT_READY | DeviceNotReady |
| 32 | ERROR_SHARING_VIOLATION | Sharing |
| 53 | ERROR_BAD_NETPATH | NotFound |
| 67 | ERROR_BAD_NET_NAME | NotFound |
| 1219 | ERROR_SESSION_CREDENTIAL_CONFLICT | CredentialConflict |
| 그 밖 | — | Unknown |

(src/FlexDir.Core/Errors/Win32ErrorMapping.cs:38-65)

- HRESULT 에서 Win32 코드를 꺼내는 규칙: `(hr & 0xFFFF0000) == 0x80070000` 일 때만 `hr & 0xFFFF` 이고, 그
  밖에는 0 이다. 예: `0x80004005`(E_FAIL) → 코드 0, 종류 Unknown. (src/FlexDir.Shell/Operations/ShellFileOperations.cs:223-241, tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:355-367)
  - 함정: 마스크를 32비트 부호 있는 정수로 고정해야 한다. 부호 없는 리터럴과 섞어 64비트로 승격되면 음수
    HRESULT 가 부호 확장되어 비교가 늘 거짓이 되고 코드가 조용히 0 으로 남는다. (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:252-256)
- 분류 결과가 None(코드 0 또는 모르는 코드가 None 으로 오는 경로)인 실패는 Unknown 으로 바꿔 던진다.
  None 을 그대로 오류 객체에 담으면 오류 생성 자체가 인자 오류로 실패해 원인이 사라진다.
  (src/FlexDir.Shell/Activation/ShellItemActivator.cs:82-92, src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:148-153)
- 오류 객체는 (종류, 위치, Win32 코드)를 싣고, 메시지에 위치의 표시 경로가 들어간다(문구는 Core 소관).
  (tests/FlexDir.Shell.Tests/Activation/ShellItemActivatorTests.cs:152-165)

### 0.4 취소 규칙

- 모든 비동기 진입점은 시작 전에 취소 토큰을 본다. 이미 취소된 토큰이면 OS·shell 호출을 하나도 하지 않고
  취소 예외를 낸다. (tests/FlexDir.Shell.Tests/Activation/ShellItemActivatorTests.cs:169-188, tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:426-443, tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:196-217)
- 이미 시작한 동기 OS 호출(`WNetOpenEnum`, `GetDiskFreeSpaceEx`, shell 조회, `IFileOperation`, Velopack 확인)은
  끊을 수 없다. 취소는 결과를 버리는 것까지다. (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:24-28, src/FlexDir.Shell/Storage/FileSystemDriveSpace.cs:24-28, src/FlexDir.Shell/Operations/ShellFileOperations.cs:22-26)
- 취소는 실패가 아니다. 썸네일·아이콘·유형 이름은 실패를 `null`·빈 문자열로 내지만, 취소만은 예외로 낸다.
  조용히 `null` 로 돌아오면 호출자가 "시도했고 없었다"로 캐시해 다시 묻지 않는다.
  (tests/FlexDir.Shell.Tests/Presentation/ShellThumbnailSourceTests.cs:366-393, tests/FlexDir.Shell.Tests/Presentation/ShellTypeNameProviderTests.cs:185-193)
- 감시 스트림만 예외다: 취소되면 예외 없이 스트림이 끝난다(§4).

---

## 1. STA 작업 큐

전용 STA 스레드 N개가 하나의 작업 큐를 나눠 비운다.

- 생성: 스레드 수 ≥ 1(0 이하면 인자 오류), 이름 꼬리표는 비어 있으면 안 된다. 스레드마다
  `ApartmentState.STA` 로 설정하고 background 스레드(프로세스 종료를 붙잡지 않음)로 시작한다.
  (src/FlexDir.Shell/Interop/StaWorkQueue.cs:32-54, tests/FlexDir.Shell.Tests/Interop/StaWorkQueueTests.cs:124-126)
- 작업 제출(`RunAsync`):
  - 해제 뒤에 제출하면 `ObjectDisposedException`. (src/FlexDir.Shell/Interop/StaWorkQueue.cs:62,74-80, tests/FlexDir.Shell.Tests/Interop/StaWorkQueueTests.cs:112-122)
  - 취소 토큰에 콜백을 걸어 **큐에서 기다리는 동안에도** 취소되면 결과를 즉시 취소로 끝낸다. 앞 작업이
    초 단위로 막혀 있어도 기다리던 요청은 풀린다. (src/FlexDir.Shell/Interop/StaWorkQueue.cs:66-68, tests/FlexDir.Shell.Tests/Interop/StaWorkQueueTests.cs:76-95)
  - 결과 완료는 호출자 스레드에서 이어 실행하지 않는다(continuation 비동기). (src/FlexDir.Shell/Interop/StaWorkQueue.cs:64)
- 작업 실행(워커 안):
  1. 토큰이 이미 취소됐으면 작업을 실행하지 않고 취소로 끝낸다. (src/FlexDir.Shell/Interop/StaWorkQueue.cs:115-120, tests/FlexDir.Shell.Tests/Interop/StaWorkQueueTests.cs:62-74)
  2. 현재 스레드가 STA 가 아니면 작업을 실행하지 않고 실패로 끝낸다. 문구:
     `shell 워커가 STA 로 초기화되지 않았다. SHGetFileInfo·IFileOperation·IContextMenu 는 STA 를 요구한다.`
     큐는 멈추지 않고 다음 작업을 계속 비운다. (src/FlexDir.Shell/Interop/StaWorkQueue.cs:122-130)
  3. 작업의 예외는 결과로 그대로 전달한다(예외 타입·메시지 유지). (src/FlexDir.Shell/Interop/StaWorkQueue.cs:134-137, tests/FlexDir.Shell.Tests/Interop/StaWorkQueueTests.cs:50-60)
  4. 이미 실행 중인 작업은 취소해도 끝까지 돈다. 그 결과는 버려진다(결과가 이미 취소로 확정됨).
- 동시성: 스레드 N개면 작업 N개가 실제로 겹쳐 돈다. (tests/FlexDir.Shell.Tests/Interop/StaWorkQueueTests.cs:97-110)
- 작업은 호출 스레드가 아닌 스레드에서 돈다. (tests/FlexDir.Shell.Tests/Interop/StaWorkQueueTests.cs:30-40)
- 해제(`Dispose`): 두 번 불러도 조용하다. 새 제출을 막고, 각 워커를 최대 **2초** 기다려 합류한다. 큐에 이미
  들어간 작업은 워커가 마저 비운다. 큐 자료구조 자체는 해제하지 않는다 — 시간 안에 못 끝난 워커가 해제된
  큐를 건드려 잡히지 않는 예외로 프로세스가 죽는 것을 막기 위해서다. (src/FlexDir.Shell/Interop/StaWorkQueue.cs:85-105)
- 워커 루프는 큐가 닫힐 때의 예외만 정상 종료로 삼킨다. 작업은 자기 예외를 스스로 결과에 담는다.
  (src/FlexDir.Shell/Interop/StaWorkQueue.cs:144-159)
- 해제 시점: 창을 닫을 때가 아니라 프로세스 완전 종료 때만 해제한다(상주 프로세스). 완전 종료 때는 모든
  탭·페인을 먼저 접고 그 뒤에 shell 서비스를 해제한다. (src/FlexDir.Host/Composition/AppComposition.cs:205-234)
- 이 큐를 쓰는 서비스는 전부 `Dispose` 를 두 번 불러도 조용하고, 해제 뒤 호출은 `ObjectDisposedException` 이다.
  (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:496-514, tests/FlexDir.Shell.Tests/Operations/ShellClipboardBridgeTests.cs:307-324)

---

## 2. `SHGetFileInfoW` 직렬화 관문

- 프로세스 전체에 잠금 하나를 두고 `SHGetFileInfoW` 를 쓰는 경로(유형 이름·형식 아이콘·항목 아이콘)를
  한 번에 하나만 들여보낸다. 아이콘 경로는 `SHGetFileInfoW` 뿐 아니라 그 뒤의 이미지 리스트 조회와 픽셀
  변환까지 잠금 안에서 한다. (src/FlexDir.Shell/Interop/ShellInfoGate.cs:22-35, src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:145-161,178-192, src/FlexDir.Shell/Presentation/ShellTypeNameProvider.cs:94-118)
- 함정: 두 STA 워커가 같은 순간에 `SHGetFileInfoW` 를 부르면 한쪽이 예외도 오류 코드도 없이 `0` 을 내고
  아이콘 인덱스가 -1 로 온다. 그 뒤의 시스템 이미지 리스트 조회는 던진다. 실패는 호출자 캐시에 남아 다시
  묻지 않으므로 그 페인의 아이콘이 끝까지 비었다. STA 큐는 아파트먼트만 보장하고 동시성은 남는다.
  (src/FlexDir.Shell/Interop/ShellInfoGate.cs:5-20)
- 썸네일(`IShellItemImageFactory`)은 이 관문을 지나지 않는다. (src/FlexDir.Shell/Interop/ShellInfoGate.cs:14-15)
- 관문 안에서 예외가 나도 잠금은 풀리고 다음 호출자가 들어간다. 결과값은 그대로 돌려준다. 64개 병렬 호출에서
  겹침이 없어야 한다. (tests/FlexDir.Shell.Tests/Interop/ShellInfoGateTests.cs:22-66)

---

## 3. 폴더 열거

### 3.1 라우팅

- 위치가 **서버 자체**(`\\server`, 서버 뒤에 구분자가 없음)면 공유 목록 열거로, 그 밖(로컬, `\\server\share`,
  `\\server\share\…`)은 파일시스템 열거로 보낸다. 단건 조회도 같은 규칙이다.
  (src/FlexDir.Shell/Enumeration/RoutingFolderSource.cs:36-38, src/FlexDir.Core/Locations/LocationId.cs:107)

| 입력 | 열거 | 단건 조회 |
|---|---|---|
| `C:\Temp` | 파일시스템 | 파일시스템 |
| `\\server\share` | 파일시스템 | 파일시스템 |
| `\\server` | 공유 목록 | 공유 목록 |
| `\\server\share\a.txt` | — | 파일시스템 |

(tests/FlexDir.Shell.Tests/Enumeration/RoutingFolderSourceTests.cs:20-63)

- 폴더 트리도 같은 라우팅을 쓴다(트리가 UNC 를 따로 알지 않는다). (src/FlexDir.Host/Composition/AppComposition.cs:110-113,175-182)

### 3.2 파일시스템 열거

**API**: .NET `FileSystemEnumerator<T>`(Windows 에서 `NtQueryDirectoryFile` 로 내려간다; 8.3 단축 이름을 묻지
않고 항목마다 예외를 만들지 않는다). (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:12-31)

| 설정 | 값 | 효과 |
|---|---|---|
| 하위 폴더 재귀 | 끔 | 폴더 하나만. 하위 폴더 안의 파일은 나오지 않는다 |
| 건너뛸 속성 | 0 (없음) | 숨김·시스템 항목도 전부 낸다. 보일지는 UI 정책 |
| 권한 없는 항목 무시 | 끔 | 권한 실패를 빈 폴더로 보이지 않고 오류로 낸다 |
| `.`·`..` 반환 | 끔 | |
| 한 번에 받는 디렉터리 버퍼 | 64 KiB (65,536 바이트) | `FIND_FIRST_EX_LARGE_FETCH` 와 같은 목적 |
| 앞질러 쌓는 항목 상한 | 512 | 소비자가 안 읽은 항목이 512개면 생산자가 기다린다 |

(src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:34-60, tests/FlexDir.Shell.Tests/Enumeration/FileSystemFolderSourceTests.cs:63-117)

- 열거 대상 경로는 `DisplayPath` 다. (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:290-291)
- 항목 하나의 값: (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:295-306)
  - 이름: 디렉터리 항목의 파일 이름 그대로.
  - 위치: 폴더 위치에 이름을 붙인 것. (tests/FlexDir.Shell.Tests/Enumeration/FileSystemFolderSourceTests.cs:119-127)
  - 크기: 디렉터리는 0(폴더 크기를 계산하지 않음), 파일은 파일 길이.
  - 수정 시각: 마지막 쓰기 시각(UTC).
  - 플래그: Win32 속성 비트에서 옮긴다 — `0x10` 디렉터리, `0x2` 숨김, `0x4` 시스템, `0x400` 재분석 지점,
    `0x1000` 오프라인, `0x40000`·`0x400000` 중 하나라도 있으면 클라우드 자리표시자. (src/FlexDir.Core/Model/FileAttributeMapping.cs:9-54)
  - 테스트 고정값: 1,234바이트·수정 시각 2026-03-04 05:06:07 UTC 파일 → 크기 1234, 시각 동일. 숨김 속성 파일은
    숨김 플래그와 함께 나온다. 디렉터리는 크기 0, 확장자 빈 문자열. 2,000개 파일 → 2,000개 전부.
    (tests/FlexDir.Shell.Tests/Enumeration/FileSystemFolderSourceTests.cs:66-140)
- 순서: 파일시스템이 준 순서 그대로 흘린다. 정렬은 Core 가 한다. (tests/FlexDir.Core.Tests/Enumeration/FolderSourceContract.cs:49-51)
- **흐름**: 디렉터리 읽기(동기 블로킹)는 스레드풀 생산자가 하고 크기 512의 채널로 소비자에게 넘긴다. 소비자는
  비동기 스트림으로 받는다. (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:79-109)
- **취소**: (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:83,96-104,161-174)
  - 시작 전 취소 → 취소 예외.
  - 생산자는 항목마다 취소를 본다(네트워크에서 한 항목이 초 단위로 걸릴 수 있다).
  - 소비자도 항목마다 다시 본다. 함정: 채널은 취소 뒤에도 이미 쌓인 항목을 먼저 내보낸다. 다시 보지 않으면
    폴더를 떠난 뒤 이전 폴더의 항목이 새로 그려진다.
  - 한 항목을 받고 취소하면 그 뒤로 항목이 하나도 더 나오지 않고 취소 예외로 끝난다. (tests/FlexDir.Core.Tests/Enumeration/FolderSourceContract.cs:72-91)
  - 생산자 쪽 취소 예외는 삼킨다(소비자가 이미 관측한다).
- **실패**: 오류는 결과 항목에 섞지 않고 스트림 끝에서 예외로 낸다. 이미 내보낸 항목 뒤에 예외가 온다. 열기부터
  실패하면 항목 없이 곧바로 예외다. (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:106-108,175-178)
  - Win32 코드는 열거자가 잡아 둔 코드를 먼저 쓰고, 없으면 예외의 HRESULT 에서 꺼낸다(§0.3).
  - 분류가 None 이면 예외 종류로 정한다: 디렉터리/파일 없음 → NotFound, 권한 → AccessDenied, 그 밖 → Unknown.
    (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:248-279)
  - 없는 폴더 → NotFound, 오류의 위치는 요청한 폴더. (tests/FlexDir.Core.Tests/Enumeration/FolderSourceContract.cs:97-113)
  - 파일을 폴더로 열거하면 ERROR_DIRECTORY(267)가 나오고 코드가 0 이 아니어야 하며 종류가 None 이 아니어야 한다.
    (tests/FlexDir.Shell.Tests/Enumeration/FileSystemFolderSourceTests.cs:142-161)
  - 열거 도중 오류: 오류 코드를 기록하고 열거를 멈춘다(계속 진행하지 않음). (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:308-313)
- **SMB 삭제 대기(delete-pending) 재시도**: (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:111-159)
  - 조건: 위치가 네트워크 경로(UNC)이고, **열기 단계**의 실패가 권한 거부(UnauthorizedAccess)일 때만.
  - 동작: **250 ms** 기다린 뒤(취소 가능) 딱 한 번 다시 연다. 두 번째 실패는 평소대로 분류한다.
  - 로컬 경로의 권한 거부, 네트워크 경로의 디렉터리 없음·파일 없음·기타 IO 오류는 재시도하지 않는다.
    (tests/FlexDir.Shell.Tests/Enumeration/FileSystemFolderSourceTests.cs:215-242)
  - 함정: SMB 서버는 삭제를 접수하고 끝내기 전(delete-pending) 새로 여는 요청을 ACCESS_DENIED(5)로 튕긴다. 실측:
    삭제 후 367 ms 에 5, 414 ms 에 3. 로컬 NTFS 에는 이 중간 상태가 없다. 감시 알림에 곧장 재열거하면 그 창에
    들어가 사라진 폴더에 "액세스가 거부되었습니다"가 뜨고, NotFound 가 아니라 상위 폴더로 올라가지도 않는다.
  - 함정: 없는 서버(53)는 한 번 묻는 데 42초가 걸린다. 그래서 다른 실패는 다시 묻지 않는다.
- **단건 조회**(`TryGetItem`, 감시 알림 후 항목 하나 갱신용): 스레드풀에서. (src/FlexDir.Shell/Enumeration/FileSystemFolderSource.cs:69-77,186-240)
  1. `DisplayPath` 의 속성을 읽는다. 파일 없음·디렉터리 없음 → `null`(예외 아님). 권한 거부 → AccessDenied(코드 5)
     예외. 그 밖 IO 오류 → 분류해서 예외.
  2. 마지막 쓰기 시각(UTC)을 읽고, 디렉터리가 아니면 파일 길이를 읽는다. 이 사이에 사라지면 `null`.
  3. 결과: 이름 = 위치의 마지막 구성요소, 위치 = 요청 그대로, 크기, 시각, 속성 플래그.
  - 테스트: 폴더 → 디렉터리 플래그·이름 `sub`; 77바이트 파일 → 크기 77, 시각이 기본값이 아님; 없는 폴더 안의
    항목 → `null`. (tests/FlexDir.Shell.Tests/Enumeration/FileSystemFolderSourceTests.cs:165-201)

### 3.3 서버의 공유 목록 (`\\server`)

**API**: `mpr.dll` 의 `WNetOpenEnumW`·`WNetEnumResourceW`·`WNetCloseEnum`. `NetShareEnum`(netapi32)은 쓰지 않는다.
(src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:11-22)

- 함정: `NetShareEnum` 은 LANMAN 명명 파이프로 RPC-over-SMB 를 직접 부르는데, 현대 NAS·SMB2 전용 호스트는 그 경로를
  막으면서 일반 SMB 파일 작업은 허용한다. `WNet*` 는 `net view \\server` 와 같은 길이다. 실측: 같은 NAS 에서
  `net view` 는 공유 13개를 내고 `Win32_Share` 는 실패했다.
- 호출 인자: (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:38-48,103-138)
  - `WNetOpenEnumW(dwScope = RESOURCE_GLOBALNET(2), dwType = RESOURCETYPE_DISK(1), dwUsage = 0, lpNetResource, &hEnum)`
  - `lpNetResource` = `NETRESOURCEW { dwScope = 2, dwType = 1, dwDisplayType = RESOURCEDISPLAYTYPE_SERVER(2),
    dwUsage = RESOURCEUSAGE_CONTAINER(2), lpRemoteName = "\\server"(DisplayPath), 나머지 NULL }`
  - 열기 실패(0 이 아님) → 아래 표로 분류한 예외.
- 읽기 루프: 버퍼 처음 16 KiB(16,384 바이트), `count = -1`(가능한 만큼)로 `WNetEnumResourceW` 를 반복한다.
  (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:140-182)
  - 259(ERROR_NO_MORE_ITEMS) → 끝.
  - 234(ERROR_MORE_DATA) → 버퍼를 `max(요구 크기, 현재 × 2)` 로 늘려 다시 부른다.
  - 0 → 받은 `count` 개 `NETRESOURCEW` 를 처리하고 계속.
  - 그 밖 → 분류한 예외.
  - 끝나면 반드시 `WNetCloseEnum`.
- 항목 처리: `lpRemoteName`(`\\server\share` 전체)의 마지막 `\` 뒤만 이름이다. `lpRemoteName` 이 NULL·빈 문자열이거나,
  이름이 비었거나, **`$` 로 끝나는 관리 공유**는 버린다(탐색기와 같다). 순서는 받은 순서다. (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:191-220)
- 공유 목록은 다 모은 뒤 흘린다(수십 개 규모). 호출 전체를 스레드풀에서 한다. (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:30-34,50-65)
- 공유 항목의 모양: 이름 = 공유 이름, 위치 = 서버 위치에 이름을 붙인 것, 디렉터리 플래그, **크기 0·수정 시각
  기본값(없음)** — 화면에는 빈 칸으로 그린다. (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:81-90)
  - 테스트: `ShareItem(\\server, "공유")` → 디렉터리, 이름 `공유`, 표시 경로 `\\server\공유`, 크기 0, 시각 기본값.
    (tests/FlexDir.Shell.Tests/Enumeration/NetworkShareSourceTests.cs:116-128)
- 서버가 아닌 위치를 받으면 `ArgumentException`(문구 `서버가 아닌 위치다: {DisplayPath}`). 라우팅이 잘못 붙은 것을
  드러내기 위해서다. 열거·단건 조회 둘 다. (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:92-101, tests/FlexDir.Shell.Tests/Enumeration/NetworkShareSourceTests.cs:23-43)
- 단건 조회(`\\server` 자신)는 언제나 `null` 이다. 공유 목록에는 감시가 없다. (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:67-79)
- 취소: 시작 전 취소 → 취소 예외. 진행 중인 `WNet*` 호출은 끊지 못한다. 항목을 낼 때마다 취소를 본다.
  (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:55-62, tests/FlexDir.Shell.Tests/Enumeration/NetworkShareSourceTests.cs:48-61)
- 도달할 수 없는 서버(`\\flex-dir-nowhere.invalid`)는 0 이 아닌 코드를 가진 위치 접근 오류다.
  (tests/FlexDir.Shell.Tests/Enumeration/NetworkShareSourceTests.cs:67-81)
- 공유 목록 전용 오류 표 (위치는 서버): (src/FlexDir.Shell/Enumeration/NetworkShareSource.cs:227-246)

| Win32 코드 | 이름 | 종류 |
|---|---|---|
| 5 | ERROR_ACCESS_DENIED | AccessDenied |
| 1326 | ERROR_LOGON_FAILURE (자격증명 거부) | AccessDenied |
| 1311 | ERROR_NO_LOGON_SERVERS | AccessDenied |
| 1219 | ERROR_SESSION_CREDENTIAL_CONFLICT | CredentialConflict |
| 52 | ERROR_DUP_NAME | NotFound |
| 53 | ERROR_BAD_NETPATH | NotFound |
| 64 | ERROR_NETNAME_DELETED | NotFound |
| 67 | ERROR_BAD_NET_NAME | NotFound |
| 1231 | ERROR_NETWORK_UNREACHABLE | NotFound |
| 1232 | ERROR_HOST_UNREACHABLE | NotFound |
| 그 밖 | — | Unknown |

  - 1219 의 문구는 5 의 문구와 달라야 하고 `net use \\10.10.10.23 /delete` 를 포함한다(서버 `\\10.10.10.23` 일 때).
    비밀번호도 주소도 고칠 수 없고 기존 세션을 끊어야 하기 때문이다(문구 자체는 Core 소관).
    (tests/FlexDir.Shell.Tests/Enumeration/NetworkShareSourceTests.cs:100-112)

---

## 4. 폴더 감시

**API**: .NET `FileSystemWatcher`(내부적으로 `ReadDirectoryChangesW` + IOCP). (src/FlexDir.Shell/Watching/FileSystemFolderWatcher.cs:9-17)

| 설정 | 값 |
|---|---|
| 감시 경로 | `DisplayPath` |
| 내부 버퍼 | 기본 64 KiB(65,536). 최소 4,096. 4,096 미만을 주면 생성 시 인자 오류 |
| 알림 필터 | 파일 이름 · 디렉터리 이름 · 마지막 쓰기 · 크기 (`FILE_NOTIFY_CHANGE_FILE_NAME | DIR_NAME | LAST_WRITE | SIZE`) |
| 하위 폴더 포함 | 아니오 |

(src/FlexDir.Shell/Watching/FileSystemFolderWatcher.cs:20-36,68-76)

- 함정: 기본 버퍼(8 KiB)는 파일 100개를 한 번에 복사하면 넘친다. 넘친 뒤에는 개별 변경을 잃는다.
- 함정: 알림 필터에서 마지막 쓰기·크기가 빠지면 내용만 바뀐 파일이 갱신되지 않는다. (tests/FlexDir.Shell.Tests/Watching/FileSystemFolderWatcherTests.cs:129-138)
- 이벤트 → 변경 종류 (이름은 폴더 안의 이름이고 전체 경로가 아니다):

| OS 이벤트 | 변경 | 이름 | 이전 이름 |
|---|---|---|---|
| Created | Added | 새 이름 | — |
| Deleted | Removed | 지운 이름 | — |
| Changed | Changed | 이름 | — |
| Renamed | Renamed | 새 이름 | 이전 이름 |
| Error (버퍼 넘침·감시 끊김) | Overflow | 빈 문자열 | 빈 문자열 |

  이름이 비어 오면 빈 문자열로 싣는다. (src/FlexDir.Shell/Watching/FileSystemFolderWatcher.cs:78-88,114-115, src/FlexDir.Core/Watching/FolderChange.cs:39-46)
  - 이름변경을 Removed+Added 로 쪼개지 않는다(선택 유지에 이전 이름이 필요하다). (tests/FlexDir.Core.Tests/Watching/FolderWatcherContract.cs:101-118)
  - Error 는 무엇이든 Overflow 로 올린다. 삼키면 목록이 파일시스템과 어긋난 채 남는다. 소비자는 전체 새로고침한다.
- 스트림 흐름: (src/FlexDir.Shell/Watching/FileSystemFolderWatcher.cs:49-112)
  - 감시는 스트림을 처음 읽을 때 걸린다. 그래서 없는 폴더·권한 없는 폴더의 실패는 `WatchAsync` 호출이 아니라
    스트림을 읽을 때 난다. 없는 폴더는 `ArgumentException` 계열이다(위치 접근 오류가 아니다).
    (tests/FlexDir.Shell.Tests/Watching/FileSystemFolderWatcherTests.cs:159-175)
  - 이벤트는 감시자 스레드에서 무제한 채널에 넣는다(감시자 스레드를 막지 않는다 — 막히면 버퍼가 넘친다).
  - 취소되면 **예외 없이** 스트림이 끝나고 감시자를 해제한다. 이미 취소된 토큰이면 아무것도 내지 않고 끝난다.
    폴더 전환마다 예외 경로를 타지 않기 위해서다. (tests/FlexDir.Core.Tests/Watching/FolderWatcherContract.cs:54-85)
  - 실제 파일시스템은 한 조작에 여분의 이벤트를 낸다(파일 생성이 Created 와 Changed 를 함께 내는 등).
    (tests/FlexDir.Shell.Tests/Watching/FileSystemFolderWatcherTests.cs:177-181)
  - 하위 폴더 안의 변경은 보고되지 않는다. (tests/FlexDir.Shell.Tests/Watching/FileSystemFolderWatcherTests.cs:140-157)
- 디바운스·병합·재시도 백오프는 이 계층에 없다. 소비자(Core·App)의 정책이다. (src/FlexDir.Core/Watching/FolderChange.cs:34-37)

---

## 5. 형식 이름 ("유형" 컬럼)

**API**: `SHGetFileInfoW(pszPath, dwFileAttributes, &SHFILEINFOW, sizeof, SHGFI_TYPENAME(0x400) | SHGFI_USEFILEATTRIBUTES(0x10))`.
(src/FlexDir.Shell/Presentation/ShellTypeNameProvider.cs:89-131)

- 입력: 확장자(점 없음)와 디렉터리 여부. 확장자는 소문자로 바꿔(`ToLowerInvariant`) 키로 쓴다.
- 경로 인자: 실제 파일을 열지 않도록 **존재하지 않는 센티널 이름**을 준다.
  - 디렉터리이거나 확장자가 빈 문자열 → `"x"`
  - 그 밖 → `"x." + 확장자`
- 속성 인자: 디렉터리 → `FILE_ATTRIBUTE_DIRECTORY(0x10)`, 파일 → `FILE_ATTRIBUTE_NORMAL(0x80)`.
- 반환값이 0 이면 빈 문자열. 아니면 `szTypeName`(80 UTF-16 코드 단위 고정 버퍼)을 첫 NUL 까지 읽는다.
- `SHGFI_ICON` 을 주지 않으므로 `HICON` 이 만들어지지 않는다.
- 실행 위치: STA 워커 1개, 그리고 `SHGetFileInfoW` 관문(§2) 안에서. (src/FlexDir.Shell/Presentation/ShellTypeNameProvider.cs:27-28,59-62)
- 캐시: 키 (소문자 확장자, 디렉터리 여부). 프로세스 수명 동안 지우지 않는다. (src/FlexDir.Shell/Presentation/ShellTypeNameProvider.cs:25,45-87)
  - 캐시에 있으면 워커로 가지 않고 즉시 동기 완료한다.
  - **실패도 캐시한다**(빈 문자열). 확장자마다 한 번이 실패에도 적용된다.
  - 조회 중 어떤 예외든 빈 문자열로 접는다.
- 테스트 고정값: (tests/FlexDir.Shell.Tests/Presentation/ShellTypeNameProviderTests.cs)
  - 같은 확장자 10번 → 조회 1번. 디렉터리/파일 같은 빈 확장자 → 조회 2번(따로 캐시).
  - 실패 조회 → 빈 문자열, 두 번째 요청은 조회 안 함.
  - `txt` 와 `TXT` → 같은 결과. `txt` 와 `exe` → 다른 이름. 빈 확장자 디렉터리 vs 파일 → 둘 다 비어 있지 않고 서로 다름.
  - 등록 안 된 `zzzzz`, `존재하지않는확장자` → 비어 있지 않은 이름(Windows 가 "ZZZZZ 파일" 같은 이름을 만든다).
  - 취소된 토큰 → 취소 예외. `null` 확장자 → 인자 오류.
- 문구 자체는 OS 로케일·설치 프로그램에 따라 달라진다(고정값 없음).

---

## 6. 아이콘·썸네일

세 기능 모두 STA 워커 4개에서 돈다. 공통 규칙: (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:69-123)

- 요청 크기 ≤ 0 → 인자 오류. 위치·확장자 `null` → 인자 오류. 시작 전 취소 → 취소 예외.
- 실패는 예외가 아니라 `null` 이다. 조회 중 취소 예외가 아닌 모든 예외를 `null` 로 접는다.
- 결과 픽셀: 위에서 아래로(top-down) 채운 BGRA 32비트, stride = 너비 × 4, 길이 = 너비 × 높이 × 4(어긋나면 생성 오류).
  (src/FlexDir.Core/Presentation/IThumbnailSource.cs:5-40)
- **알파는 미리 곱해져 있다(premultiplied).** 두 경로 모두 GDI 알파 블렌드 계열을 거친다. 화면에 올릴 때 straight
  알파로 해석하면 반투명 가장자리가 어둡게 번진다. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:22-26)
- 이 계층은 캐시를 만들지 않는다. shell 캐시를 쓰고, 확장자별 아이콘 캐시는 호출자가 든다. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:18-21)

### 6.1 형식 아이콘 (확장자마다 하나)

1. 확장자를 소문자로 바꾼다. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:89-91)
2. 관문(§2) 안에서 `SHGetFileInfoW(센티널, 속성, &info, sizeof, SHGFI_SYSICONINDEX(0x4000) | SHGFI_USEFILEATTRIBUTES(0x10))`.
   센티널·속성 규칙은 §5 와 같다(`"x"` / `"x.ext"`, `0x10` / `0x80`). 반환값 0 → `null`. 아니면 `iIcon` 을 쓴다.
   (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:137-162)
3. 요청 크기로 시스템 이미지 리스트를 고른다 — 요청을 담는 가장 작은 것: (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:200-206,531-534)

| 요청 크기 | 이미지 리스트 | 100% DPI 크기 |
|---|---|---|
| ≤ 16 | `SHIL_SMALL` (1) | 16 |
| ≤ 32 | `SHIL_LARGE` (0) | 32 |
| ≤ 48 | `SHIL_EXTRALARGE` (2) | 48 |
| 그 이상 | `SHIL_JUMBO` (4) | 256 |

   실제 픽셀 크기는 DPI 를 따른다. 큰 것을 골라 줄이면 버퍼가 커지고(점보 256×256 = 256 KB), 작은 것을 늘리면 뿌옇다.
4. `SHGetImageList(list, IID_IImageList {46eb5926-582e-4017-9fdf-e8998daa0950})` → `IImageList::GetIcon(index, ILD_TRANSPARENT(1))`
   로 `HICON`. 실패 → `null`. 이미지 리스트는 시스템 소유라 파괴하지 않고 참조만 놓는다. `HICON` 은 끝나면 `DestroyIcon`.
   (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:208-248)
5. 크기 재기: `GetIconInfo` → 컬러 비트맵(없으면 마스크)에 `GetObjectW(BITMAP)`. 너비 = 비트맵 너비, 높이 = 컬러가
   있으면 비트맵 높이, 마스크뿐이면 **마스크 높이 ÷ 2**(AND·XOR 가 세로로 붙어 있다). 0 이하면 `null`.
   `GetIconInfo` 가 새로 만든 `hbmColor`·`hbmMask` 는 반드시 `DeleteObject`. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:259-305)
6. 합성: `CreateCompatibleDC(NULL)` → `CreateDIBSection`(BITMAPINFOHEADER: 크기 = 헤더 크기 40, 너비, **높이 음수**(top-down),
   planes 1, 32bpp, `BI_RGB`, `DIB_RGB_COLORS`) → `SelectObject` → `DrawIconEx(dc, 0, 0, icon, w, h, 0, NULL, DI_NORMAL(3))`
   → 원래 객체 다시 선택 → `GdiFlush` → 픽셀 복사 → DIB·DC 해제. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:311-365,507-515)
   - 함정: `GdiFlush` 없이 읽으면 빈 픽셀을 본다(GDI 는 명령을 모아 둔다).
   - 함정: `BITMAPINFO` 는 헤더 뒤에 색 표 한 칸(4바이트)을 붙여 선언해야 한다. 32bpp `BI_RGB` 는 쓰지 않지만 자리가
     없으면 GDI 가 구조체 밖을 읽는다. `biSize` 에는 헤더 크기만 넣는다. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:743-763)
7. **불투명 보정**: 모든 픽셀의 알파가 0 이면 모든 알파를 `0xFF` 로 바꾼다. 하나라도 0 이 아니면 그대로 둔다.
   (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:367-394)
   - 함정: 32bpp 알파가 없는 레거시 아이콘은 `DrawIconEx` 가 `BitBlt` 로 그리고, `BitBlt` 는 알파 바이트를 건드리지 않아
     결과가 완전 투명(안 보임)이 된다. 대가로, 진짜 전부 투명한 아이콘은 검은 사각형이 된다.
- 테스트 고정값: (tests/FlexDir.Shell.Tests/Presentation/ShellThumbnailSourceTests.cs:117-208)
  - `txt` 16 → 너비·높이 > 0, 길이 = W×H×4.
  - `txt` vs `exe`(32) → 픽셀이 다르다. 빈 확장자 디렉터리 vs 파일(32) → 다르다.
  - `txt` 16 vs 96 → 96 쪽 너비가 더 크다(`SHGFI_ICON` 은 16·32 밖에 못 내므로 이미지 리스트를 써야 성립).
  - `txt` vs `TXT` → 픽셀이 같다.
  - `zzzzz`, `존재하지않는확장자` → `null` 이 아니다(일반 파일 아이콘).

### 6.2 항목 아이콘 (경로마다, 개수가 정해진 곳에서만)

- 형식 아이콘과 같되 `SHGetFileInfoW(DisplayPath, 0, &info, sizeof, SHGFI_SYSICONINDEX)` — **`SHGFI_USEFILEATTRIBUTES` 를
  주지 않는다.** 실제 항목을 봐야 다운로드 폴더의 화살표, 사진 폴더의 그림, `desktop.ini` 사용자 아이콘이 나온다.
  그 플래그가 있으면 모든 폴더가 같은 아이콘이 된다. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:164-193)
- 실제 항목을 보므로 네트워크·클라우드 경로에서 느릴 수 있다. 목록의 항목마다 부르지 않는다(트리처럼 개수가 정해진 곳).
  (src/FlexDir.Core/Presentation/IThumbnailSource.cs:88-118)
- 이미지 리스트 선택·합성·불투명 보정은 §6.1 3~7 과 같다. 관문(§2) 안에서 돈다.
- 테스트: 사용자 프로필 32 → 픽셀 있음; Downloads 폴더와 Pictures 폴더(둘 다 있을 때) → 픽셀이 다르다; 조회가 `null` 을
  내면 `null`; 조회가 던지면 `null`; 조회에 넘어가는 위치·크기는 요청 그대로. (tests/FlexDir.Shell.Tests/Presentation/ShellThumbnailSourceTests.cs:86-113,210-262)

### 6.3 썸네일 (실제 미리보기)

1. `SHCreateItemFromParsingName(DisplayPath, NULL, IID_IShellItemImageFactory {bcc18b79-ba16-442f-80c4-8a59c30c463b})`.
   HRESULT 가 0 이 아니면(S_FALSE 포함) `null` — 없는 파일·파싱 실패가 여기서 걸린다. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:406-448)
2. `IShellItemImageFactory::GetImage(SIZE{요청, 요청}, SIIGBF_THUMBNAILONLY(0x8))` → `HBITMAP`. 0 이 아닌 HRESULT 또는 NULL → `null`.
   끝나면 `DeleteObject(HBITMAP)`.
   - `SIIGBF_THUMBNAILONLY` 가 계약이다: 주지 않으면 썸네일이 없을 때 shell 이 형식 아이콘을 대신 돌려준다. 그러면
     "실제 썸네일, 없으면 `null`" 이 깨지고 호출자의 "실패는 재시도하지 않는다" 도 뜻을 잃는다.
   - 나머지 플래그는 0 이라 `SIIGBF_RESIZETOFIT` 동작이다 — 결과는 요청 크기를 넘지 않는다.
3. 비트맵 읽기: `GetObjectW(BITMAP)` → 너비, 높이 = |bmHeight|(bottom-up 이면 음수로 온다). 0 이하 → `null`.
   `CreateCompatibleDC(NULL)` → `GetDIBits(dc, bmp, 0, 높이, 버퍼, top-down 32bpp BI_RGB 헤더, DIB_RGB_COLORS)`. 복사된 줄 수가
   높이와 같아야 결과, 아니면 `null`. 알파를 보존한다. (src/FlexDir.Shell/Presentation/ShellThumbnailSource.cs:454-501)
- 테스트 고정값: (tests/FlexDir.Shell.Tests/Presentation/ShellThumbnailSourceTests.cs:264-327)
  - 32×32 24비트 BMP, 요청 96 → 결과 있음, 길이 = W×H×4.
  - 256×256 BMP, 요청 96 → 너비 ≤ 96, 높이 ≤ 96.
  - 없는 파일 → `null`. 처리기가 없는 확장자(`.flexdirtest`) → `null`. 디렉터리 → `null`(아이콘으로 대체되지 않음).
- 호출자는 클라우드 자리표시자 등 내용 접근이 위험한 항목에는 썸네일을 묻지 않는다(다운로드가 트리거된다).
  (src/FlexDir.Core/Presentation/IThumbnailSource.cs:59-66)

---

## 7. shell 컨텍스트 메뉴

**입력**: 대상 항목 목록, 그 항목들의 폴더, 화면 좌표(정수 X, Y), 앱 자체 항목 이름 목록. **출력**: 사용자가 고른 앱
항목의 인덱스, 또는 없음(`null` — shell 항목을 골랐거나 아무것도 고르지 않음). (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:63-107)

### 7.1 준비

- 항목 목록에서 **그 폴더의 직계 자식만** 남기고 이름(마지막 구성요소)으로 바꾼다. 선택 순서는 유지한다. 폴더 자신,
  드라이브 루트, 다른 폴더의 항목은 조용히 버린다. (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:114-123)
  - 테스트: 폴더 `C:\Temp`, 항목 [`C:\Temp\a.txt`, `C:\`, `C:\Other\b.txt`, `C:\Temp`] → [`a.txt`].
    [`C:\Temp\b.txt`, `C:\Temp\a.txt`] → [`b.txt`, `a.txt`]. (tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:109-130)
  - 함정: 빈 leaf 이름은 일부 네임스페이스에서 폴더 자신으로 해석된다. 다른 폴더의 항목이 섞이면 `ParseDisplayName` 이
    엉뚱한 것을 낸다.
- 이름 목록이 비면 **배경 메뉴**(빈 공간 우클릭), 있으면 **항목 메뉴**다. (tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:96-107)
- 소유 창 핸들은 **메뉴를 띄울 때마다 새로 묻는다**(생성 시점에 잡아 두면 완전 종료 뒤 재실행이 만든 새 창 대신 낡은
  핸들이 남는다). 묻는 시점은 STA 워커 안이다. 테스트: 공급자가 11, 22 를 차례로 내면 두 번의 메뉴가 11, 22 를 쓴다.
  (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:37-46,93-96, tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:150-170)
- 실행 위치: STA 워커 1개. 폴더 바인딩·PIDL 파싱·`QueryContextMenu`·`InvokeCommand` 가 모두 저장소에 닿을 수 있다.
  (tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:247-265)

### 7.2 메뉴 객체 얻기

(src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:164-254)

1. `SHGetDesktopFolder` → 데스크톱 `IShellFolder`.
2. `desktop.ParseDisplayName(hwnd = NULL, pbc = NULL, 폴더 DisplayPath, pchEaten = NULL, &pidl, pdwAttributes = NULL)`.
3. `desktop.BindToObject(pidl, NULL, IID_IShellFolder {000214E6-0000-0000-C000-000000000046})` → 폴더 `IShellFolder`.
4. 이름마다 `folder.ParseDisplayName(hwnd = 소유 창, NULL, 이름, NULL, &child, NULL)`. **실패한 이름은 건너뛴다** — 방금 삭제된
   파일이 선택에 남아 있어도 살아 있는 항목의 메뉴는 뜬다.
5. 이름이 하나 이상이었는데 하나도 파싱되지 않았으면 **메뉴를 띄우지 않고 성공(선택 없음)으로 끝낸다.** 배경 메뉴로 대신하지 않는다.
6. 배경: `folder.CreateViewObject(소유 창, IID_IContextMenu {000214e4-0000-0000-c000-000000000046})`.
   항목: `folder.GetUIObjectOf(소유 창, 개수, PIDL 포인터 배열, IID_IContextMenu, NULL, &menu)`.
   - 함정: PIDL 배열은 **C 포인터 배열**로 넘겨야 한다. COM 마샬링 기본값(SAFEARRAY)으로 넘기면 shell 이 그것을 그대로
     역참조해 프로세스가 죽는다(실물에서 우클릭 첫 시도가 접근 위반으로 끝났다). (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:687-701)
7. 끝나면 자식 PIDL·폴더 PIDL 을 `CoTaskMemFree`, COM 객체를 해제한다. 어느 단계든 HRESULT 가 음수이거나 결과가 NULL 이면
   그 HRESULT(0 이면 `E_UNEXPECTED` 0x8000FFFF)를 실패로 낸다.

### 7.3 메뉴 구성과 표시

(src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:264-341)

1. `CreatePopupMenu`. 실패 → `E_UNEXPECTED`.
2. `IContextMenu::QueryContextMenu(hmenu, indexMenu = 0, idCmdFirst = 1, idCmdLast = 0x7FFF, uFlags = CMF_NORMAL(0))`.
   음수 → 그 HRESULT 로 실패. (Shift+우클릭 확장 동사 `CMF_EXTENDEDVERBS`, `CMF_CANRENAME` 등은 주지 않는다.)
3. 앱 항목이 있으면 메뉴 **맨 위**에 넣는다: 먼저 위치 0 에 구분선(`MF_BYPOSITION | MF_SEPARATOR`), 그다음 마지막 항목부터
   첫 항목까지 차례로 위치 0 에 `InsertMenuW(MF_BYPOSITION | MF_STRING, id = 0x8000 + 인덱스, 이름)`. 결과 순서: 앱 항목(준 순서) →
   구분선 → shell 항목. 앱 항목이 없으면 구분선도 넣지 않는다. 이름은 한글이라 반드시 와이드(`W`) API 다.
   - 함정: 앱 항목 ID 는 shell 범위(1~0x7FFF)를 넘어야 한다. 겹치면 사용자가 고른 앱 항목을 shell 이 자기 동사로 알아듣는다.
4. 메뉴의 주인이 될 **숨은 창**을 이 워커 스레드에 만든다:
   - 창 클래스 `FlexDirContextMenuHost` 를 프로세스에서 한 번 등록(`RegisterClassW`, 스타일 0, hInstance NULL, 이미 등록돼
     있으면 실패를 무시). 창 프로시저와 클래스 이름 문자열은 프로세스 수명 내내 살아 있어야 한다.
   - `CreateWindowExW(WS_EX_TOOLWINDOW(0x80), 클래스, NULL, WS_POPUP(0x80000000), 0, 0, 0, 0, hWndParent = 소유 창, NULL, NULL, NULL)`.
     소유 창(앱 메인 창)을 owner 로 주므로 이 창이 foreground 가 돼도 앱의 활성 표시가 유지되고 작업표시줄 항목이 생기지 않는다.
   - 함정: 앱 메인 창을 메뉴 주인으로 쓰면 안 된다. 메뉴 루프와 오너드로 메시지는 창을 소유한 스레드로 가는데 그것은 UI 스레드이고,
     그러면 `QueryContextMenu` 같은 저장소 호출이 UI 스레드로 온다. (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:414-422)
5. 숨은 창의 프로시저는 다음 네 메시지를 shell 메뉴로 넘긴다: `WM_INITMENUPOPUP`(0x0117), `WM_DRAWITEM`(0x002B),
   `WM_MEASUREITEM`(0x002C), `WM_MENUCHAR`(0x0120). 그 밖(예: `WM_CLOSE` 0x0010, `WM_NULL` 0)은 넘기지 않는다.
   (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:125-134, tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:134-146)
   - `IContextMenu3`(IID {bcfce0a0-ec17-11d0-8d10-00a0c90f2719})이 있으면 `HandleMenuMsg2(msg, wParam, lParam, &result)`,
     성공(≥0)이면 `result` 를 돌려준다. 없고 `IContextMenu2`(IID {000214f4-0000-0000-c000-000000000046})가 있으면
     `HandleMenuMsg`, 성공이면 0 을 돌려준다(`WM_MENUCHAR` 결과는 다룰 수 없다). 처리하지 못했으면 `DefWindowProcW`.
     (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:373-412,458-461)
   - 함정: 넘기지 않으면 "연결 프로그램", "공유" 같은 오너드로 하위 메뉴 항목이 글자 없는 빈칸으로 그려진다.
   - 함정: `IContextMenu2/3` 참조는 메뉴 객체와 같은 COM 객체다. 따로 해제하면 과다 해제로 나중에 엉뚱한 곳에서 죽는다.
   - 현재 메뉴의 메시지 대상은 스레드별로 하나다(메뉴는 스레드당 하나의 모달 루프).
6. `SetForegroundWindow(숨은 창)` → `TrackPopupMenuEx(hmenu, TPM_RETURNCMD(0x100) | TPM_RIGHTBUTTON(0x2), X, Y, 숨은 창, NULL)` →
   `PostMessageW(숨은 창, WM_NULL, 0, 0)`.
   - 함정(KB135788): 소유 창을 foreground 로 올리지 않으면 메뉴 밖을 눌러도 메뉴가 닫히지 않는다. 뒤의 `WM_NULL` 은 메뉴
     루프가 완전히 풀리게 한다.
   - `TrackPopupMenuEx` 는 사용자가 고를 때까지 돌아오지 않는 모달 루프다(자동 테스트가 밟으면 매달린다).
7. 고른 결과:
   - 0(아무것도 고르지 않고 닫음) → 성공, `null`. 실패가 아니다. (tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:186-194)
   - ≥ 0x8000 → 앱 항목. 인덱스 = 고른 ID − 0x8000. **shell 에 넘기지 않고 실행하지도 않는다** — 부른 쪽이 메뉴가 완전히 풀린 뒤
     실행한다(이 안에서 실행하면 아직 메뉴 루프 안이다). 테스트: 0x8000 → 0, 0x8001 → 1; 1 과 0x7FFF → shell 항목.
     (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:343-347, tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:27-73)
   - 그 밖 → shell 동사를 실행하고 `null`.
8. 정리: 팝업 메뉴는 `DestroyMenu`. 숨은 창은 **`InvokeCommand` 가 끝난 뒤** 파괴한다 — shell 동사가 실행 중에 중첩 메뉴를
   펌프하면서 같은 오너드로 메시지를 또 내기 때문이다. (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:256-263,287,314-317)

### 7.4 shell 동사 실행

(src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:349-371,570-596)

- `IContextMenu::InvokeCommand(CMINVOKECOMMANDINFOEX)`:
  - `cbSize` = 구조체 크기(EX 형태), `fMask` = `CMIC_MASK_PTINVOKE(0x20000000)` **만**,
  - `hwnd` = 소유 창(앱 메인 창 — shell 확장이 띄우는 대화상자의 부모),
  - `lpVerb` = `MAKEINTRESOURCE(고른 ID − 1)`(즉 `idCmdFirst` 기준 오프셋),
  - `nShow` = `SW_SHOWNORMAL(1)`, `ptInvoke` = 메뉴 좌표,
  - `lpVerbW`·`lpParametersW`·`lpDirectoryW`·`lpTitleW` = NULL, `CMIC_MASK_UNICODE` 없음.
  - 함정: ID 로 부를 때 `lpVerbW` 를 채우면 일부 확장이 `IS_INTRESOURCE` 인데도 문자열로 역참조해 크래시한다.
- 반환 HRESULT 가 메뉴 전체의 결과다.

### 7.5 결과 변환

- 결과 HRESULT 가 음수면 위치 접근 오류(위치 = 폴더, 코드 = §0.3 규칙). 예: `0x80070005` → AccessDenied, 코드 5.
  (src/FlexDir.Shell/Operations/ShellContextMenuProvider.cs:96-104,141-156, tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:174-184)
- 앱 항목 이름 목록은 그대로 메뉴에 실린다(예: `즐겨찾기에 추가`, `고정` — 문구는 App 소관). (tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:43-52)
- 항목·폴더·앱 항목 목록이 `null` 이면 인자 오류, 소유 창 공급자가 `null` 이면 생성 시 인자 오류. 시작 전 취소면 shell 을
  건드리지 않는다. (tests/FlexDir.Shell.Tests/Operations/ShellContextMenuProviderTests.cs:196-243)
- 실물 메뉴는 합성 입력으로 밟을 수 없다(사람이 확인한다).

---

## 8. 클립보드 (탐색기 호환)

**형식**: 자체 형식을 만들지 않는다. `CF_HDROP`(15)로 경로를, 등록 형식 `"Preferred DropEffect"` 로 복사/잘라내기를
표시한다. 탐색기에서 복사해 flex-dir 에 붙여넣기, 그 반대가 모두 성립해야 한다. (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:11-17)

- `"Preferred DropEffect"` 번호는 `RegisterClipboardFormatW("Preferred DropEffect")` 로 프로세스 시작 시 한 번 얻는다.
  값은 0xC000 이상이어야 한다(0 이면 등록 실패 — 잘라내기 표시가 사라진다). (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:64-68, tests/FlexDir.Shell.Tests/Operations/ShellClipboardBridgeTests.cs:334-340)
- OLE 클립보드(`OleSetClipboard`)가 아니라 Win32 클립보드(`SetClipboardData`)를 쓴다. 넘긴 `HGLOBAL` 은 시스템이 가져가 프로세스가
  죽어도 남는다. 지연 렌더링은 없다. (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:18-24)
- 포트는 **동기**다. 호출 스레드(UI)가 STA 워커 1개에 작업을 넘기고 결과를 기다린다. 기다림은 열기 재시도 횟수로 유한하다.
  (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:25-29,136-140)

### 8.1 쓰기 (복사·잘라내기)

- 항목이 0개면 **클립보드를 건드리지 않는다**(다른 앱에서 복사해 둔 것이 지워지지 않게). `null` 이면 인자 오류.
  (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:86-95, tests/FlexDir.Shell.Tests/Operations/ShellClipboardBridgeTests.cs:284-305)
- 싣는 것은 정확히 두 형식이다: (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:97-116, tests/FlexDir.Shell.Tests/Operations/ShellClipboardBridgeTests.cs:77-103)

| 형식 | 내용 |
|---|---|
| `CF_HDROP` (15) | `DROPFILES` 바이트 (아래) |
| `Preferred DropEffect` | 4바이트 little-endian uint32. 복사 = `1`(DROPEFFECT_COPY), 잘라내기 = `2`(DROPEFFECT_MOVE) |

- `DROPFILES` 바이트 배치: (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:146-173,370-374)

| 오프셋 | 크기 | 필드 | 값 |
|---|---|---|---|
| 0 | 4 | `pFiles` (u32) | 20 (목록 시작 오프셋 = 헤더 크기) |
| 4 | 4 | `pt.x` | 0 |
| 8 | 4 | `pt.y` | 0 |
| 12 | 4 | `fNC` | 0 |
| 16 | 4 | `fWide` (i32) | 1 |
| 20 | … | 목록 | UTF-16LE. 경로마다 NUL 1개로 끝내고, 목록 끝에 NUL 하나를 더 붙인다(이중 NUL) |

  - 경로는 `DisplayPath`(`\\?\` 없음). 테스트: [`C:\Temp\flex-dir\a.txt`, `C:\Temp\flex-dir\b.txt`] → 그 두 문자열, 끝이 `\0\0`.
    (tests/FlexDir.Shell.Tests/Operations/ShellClipboardBridgeTests.cs:105-140)
  - 함정: `fWide` 를 세우지 않으면 받는 쪽이 ANSI 로 읽어 한글 경로가 깨진다.
- 실제 쓰기 순서: (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:218-262,315-344)
  1. `OpenClipboard(NULL)` 을 최대 **5번** 시도, 실패마다 **20 ms** 잔다(최대 약 100 ms). 끝내 못 열면 **조용히 포기**한다(예외 없음 —
     Ctrl+C 한 번이 창을 무너뜨리면 안 된다). (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:346-363,381-382)
  2. `EmptyClipboard` — 실패하면 그만둔다.
  3. 형식마다 `GlobalAlloc(GMEM_MOVEABLE(0x2), 길이)` → `GlobalLock` → 복사 → `GlobalUnlock` → `SetClipboardData(형식, 핸들)`.
     할당·잠금 실패면 그만둔다. `SetClipboardData` 가 실패하면 그 `HGLOBAL` 을 `GlobalFree` 하고 그만둔다(성공해야 소유권이
     시스템으로 넘어간다).
  4. 언제나 `CloseClipboard`.

### 8.2 읽기 (붙여넣기)

- 결과: 항목 목록(언제나 `null` 이 아님)과 이동 여부. 항목이 1개 이상이면 `true`. (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:74-82,119-134)
- 형식 하나를 읽을 때: `IsClipboardFormatAvailable` 가 거짓이면 클립보드를 열지 않는다(여는 동안 다른 앱이 막힌다). 그다음
  같은 5×20 ms 열기 → `GetClipboardData` → `GlobalSize`(≤0 이면 없음) → `GlobalLock` → 복사 → `GlobalUnlock` → `CloseClipboard`.
  핸들은 클립보드 것이라 해제하지 않는다. 형식마다 따로 열고 닫는다. (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:264-313)
- `CF_HDROP` 해석: (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:175-214)
  - 길이 ≤ 20 → 빈 목록.
  - `fWide`(오프셋 16) = 0(ANSI 목록) → 빈 목록. 코드페이지를 짐작하지 않는다.
  - `pFiles` < 20 이거나 ≥ 전체 길이 → 빈 목록.
  - `pFiles` 부터 끝까지 UTF-16LE 로 읽어 NUL 로 나누고 빈 조각을 버린다. 조각마다 위치로 파싱하고, **파싱되지 않는 경로는 그것만
    건너뛴다.** 어떤 바이트가 와도 예외를 던지지 않는다.
- 이동 여부: `Preferred DropEffect` 가 4바이트 이상이면 앞 4바이트 LE uint32 를 읽고 `(값 & 2) != 0` 이면 이동. 형식이 없거나
  4바이트 미만이면 **복사**(이동으로 오해하면 남의 파일이 사라진다). `CF_HDROP` 이 없으면 (빈 목록, 복사).
- 테스트 고정값: (tests/FlexDir.Shell.Tests/Operations/ShellClipboardBridgeTests.cs:142-280)

| 클립보드 내용 | 결과 |
|---|---|
| 아무것도 없음 | `false`, 빈 목록, 복사 |
| `CF_HDROP` 만 (효과 없음) | `true`, 복사 |
| 효과 `4`(LINK) | 이동 아님 |
| 효과 `2|1` | 이동 |
| [`C:\Temp\a.txt:stream`, `C:\Temp\flex-dir\b.txt`] | `b.txt` 하나 |
| [`C:\Temp\a.txt:stream`] 만 | `false`, 빈 목록 |
| [`\\10.10.10.23\공유\a.txt`] | 그 UNC 하나 (UNC 를 읽는다) |
| 바이트 [1, 2, 3] | `false`, 빈 목록 |
| `fWide` = 0 | `false`, 빈 목록 |
| 복사 후 붙여넣기 | 같은 항목, 복사 |
| 잘라내기 후 붙여넣기 | 이동 |

- 이 계층에는 "클립보드 비우기"도 `Paste Succeeded`·`Performed DropEffect` 기록도 없다. 잘라내기 항목의 흐린 표시는 이 계층의 일이
  아니다(표시는 `Preferred DropEffect` 하나).

---

## 9. 파일 조작 (`IFileOperation`)

**원칙**: 진행률·충돌·오류 UI 를 앱이 만들지 않는다. shell 자신의 대화상자를 쓴다. 조작 결과로 목록을 고치지 않는다 — 화면 갱신은
폴더 감시가 한다(폴더 생성만 만들어진 위치를 돌려준다). (src/FlexDir.Shell/Operations/ShellFileOperations.cs:10-27)

### 9.1 공통 흐름

(src/FlexDir.Shell/Operations/ShellFileOperations.cs:250-423)

1. `CoCreateInstance(CLSID_FileOperation {3ad05575-8857-4850-9277-11b85bdb8e09}, NULL, CLSCTX_INPROC_SERVER(1), IID_IFileOperation {947aab5f-0a5c-4c13-b4d6-4bf7836fc9f8})`.
   실패 → 그 HRESULT(0 이면 `E_UNEXPECTED`).
2. `SetOperationFlags(플래그)` — 실패 → 그 HRESULT.
3. `SetOwnerWindow(소유 창)` — **결과를 무시한다**(대화상자의 부모일 뿐이다). 소유 창은 조작마다 새로 묻고, 없으면 0 이다.
   0 이면 대화상자가 소유 창 없이 뜨고 작업표시줄 항목이 하나 더 생긴다. (src/FlexDir.Shell/Operations/ShellFileOperations.cs:41-63,273-275)
4. 항목마다 `SHCreateItemFromParsingName(DisplayPath, NULL, IID_IShellItem {43826d1e-e718-42ee-bc55-a1e261c37bfe})`. **하나라도 열기에
   실패하면 그 HRESULT 로 즉시 끝낸다 — 아무 조작도 하지 않는다.** 이 단계 실패는 대화상자 없이 HRESULT 로만 온다.
   (src/FlexDir.Shell/Operations/ShellFileOperations.cs:279-301)
5. 조작 등록(아래 표). 등록 HRESULT 가 음수면 그것으로 끝낸다.
6. `PerformOperations()` 한 번. **모든 항목을 한 조작에 넣는다** — 항목마다 조작을 만들면 대화상자가 항목 수만큼 뜬다.
   (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:174-191)
7. 열었던 `IShellItem` 과 조작 객체를 해제한다.

| 조작 | 플래그 | 열기 순서 | 등록 |
|---|---|---|---|
| 복사 | `0` | 대상 폴더 → 원본들 | 원본마다 `CopyItem(원본, 대상, NULL, NULL)` |
| 이동 | `0` | 대상 폴더 → 원본들 | 원본마다 `MoveItem(원본, 대상, NULL, NULL)` |
| 삭제 | `FOF_ALLOWUNDO(0x40) | FOFX_RECYCLEONDELETE(0x80000)` | 항목들 | 항목마다 `DeleteItem(항목, NULL)` |
| 이름변경 | `0` | 항목 | `RenameItem(항목, 새 이름, NULL)` |
| 새 폴더 | `FOF_RENAMEONCOLLISION(0x8)` | 부모 | `NewItem(부모, FILE_ATTRIBUTE_DIRECTORY(0x10), 이름, NULL, 진행 싱크)` |

(src/FlexDir.Shell/Operations/ShellFileOperations.cs:103-168,305-394,565-581)

- **삭제는 언제나 휴지통이다.** 함정: `FOF_ALLOWUNDO` 만으로는 드라이브의 휴지통 할당량을 넘을 때 Windows 가 말없이 영구 삭제로
  바꾼다. `FOFX_RECYCLEONDELETE` 가 그것을 막는다. 되돌릴 수 없는 삭제 경로는 없다. (src/FlexDir.Shell/Operations/ShellFileOperations.cs:567-572, tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:231-247)
- **대화상자를 끄는 플래그는 어떤 조작에도 없다**: `FOF_SILENT(0x4)`, `FOF_NOCONFIRMATION(0x10)`, `FOF_NOERRORUI(0x400)` 모두 0.
  충돌·오류·진행률은 shell 의 대화상자가 처리한다. (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:249-271)
- **실행 취소**: 복사·이동·이름변경·새 폴더에는 `FOF_ALLOWUNDO` 를 주지 않는다(플래그 정확히 0 — 앱에 실행취소 명령이 없고, 주면
  탐색기의 Ctrl+Z 가 우리가 한 일을 되돌린다). 삭제만 `FOF_ALLOWUNDO` 가 있다(휴지통 복원). 이 계층에 앱 자체 실행 취소는 없다.
  (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:289-301)
- 실행 위치: STA 워커 2개. 대화상자는 shell 이 자기 모달 루프로 띄운다.

### 9.2 새 폴더의 실제 이름

- 진행 싱크(`IFileOperationProgressSink` {04b0f1a7-9490-44bc-96e1-4296a31252e2})를 `NewItem` 에 준다. 싱크의 모든 메서드는 S_OK 를
  돌려주고, `PostNewItem(…, hrNew, IShellItem* psiNewItem)` 에서만 일한다: (src/FlexDir.Shell/Operations/ShellFileOperations.cs:473-552)
  - `hrNew` 를 기록한다.
  - `psiNewItem` 이 있으면 `GetDisplayName(SIGDN_FILESYSPATH(0x80058000))` 으로 **경로**를 묻는다(받은 문자열은 `CoTaskMemFree`).
    파싱되면 그것이 만들어진 위치다. `pszNewName` 은 요청한 이름일 수 있어 쓰지 않는다.
- 결과 판정: 만들어진 위치가 있으면 성공·그 위치. 없으면 `hrNew` 가 음수면 그것, 아니면 `PerformOperations` 결과가 음수면 그것,
  아니면 `E_UNEXPECTED` 로 실패. 함정: `PerformOperations` 는 항목이 실패해도 S_OK 를 낼 수 있다. (src/FlexDir.Shell/Operations/ShellFileOperations.cs:396-414)
- 포트가 돌려주는 값: 만들어진 위치. 실제 shell 경로에서는 만들어진 위치의 보고가 없으면 위 판정대로 **실패**한다(코드가 모두 성공이어도 `E_UNEXPECTED`). (src/FlexDir.Shell/Operations/ShellFileOperations.cs:154-168, 405-414)
  - 요청한 `부모\이름` 을 돌려주는 것은 실행 결과에 만들어진 위치가 없는데 실패로도 치지 않는 두 경우뿐이다: 사용자 취소 HRESULT(취소는 실패가 아니다), 그리고 테스트가 끼우는 가짜 실행기가 "성공, 위치 없음" 을 낼 때. (src/FlexDir.Shell/Operations/ShellFileOperations.cs:167, 186-200)
- 테스트 고정값(가짜 실행기): shell 이 `부모\새 폴더 (2)` 를 보고하면 그것을 돌려준다; 보고가 없으면 `부모\새 폴더`. 실물: `새 폴더` 를 두 번
  만들면 두 위치가 다르고 둘 다 존재한다. 첫 번째 이름은 `새 폴더`. (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:303-331,528-552)

### 9.3 입력 검사와 빈 요청

- 복사·이동·삭제의 항목 목록이 비면 shell 을 부르지 않고 바로 끝난다(빈 진행률 대화상자가 뜨지 않게). (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:408-424)
- 이름변경·새 폴더의 이름이 비었거나 공백뿐이면 인자 오류. 하위 이름으로 쓸 수 없으면 shell 을 부르기 전에 인자 오류:
  `\` 또는 `/` 포함, `.`·`..`, `: * ? " < > |` 또는 제어 문자(코드 < 0x20) 포함. 예: `하위\b.txt`, `하위/b.txt`, `..`, `b:txt` → 오류,
  shell 호출 0번. (src/FlexDir.Shell/Operations/ShellFileOperations.cs:141-152,205-212, src/FlexDir.Core/Locations/LocationId.cs:385-424, tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:462-494)
  - 함정: 이름에 구분자가 섞이면 shell 은 이름변경이 아니라 **다른 폴더로의 이동**을 한다.
- `null` 인자 → 인자 오류. 시작 전 취소 → 취소 예외, shell 호출 없음.

### 9.4 결과와 오류

(src/FlexDir.Shell/Operations/ShellFileOperations.cs:172-241)

- HRESULT ≥ 0 → 성공.
- `0x800704C7`(HRESULT_FROM_WIN32(ERROR_CANCELLED)), `0x80270000`(COPYENGINE_E_USER_CANCELLED) → **성공으로 본다**(사용자가 shell
  대화상자에서 취소한 것). (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:369-379)
- 그 밖의 음수 → 위치 접근 오류. 오류의 위치("누구 탓")는: 복사·이동 = **대상 폴더**, 삭제 = **첫 항목**, 이름변경 = 항목,
  새 폴더 = **부모 폴더**. (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:381-406)
- 테스트 고정값:

| HRESULT | 종류 | Win32 코드 |
|---|---|---|
| `0x80070002` | NotFound | 2 |
| `0x80070003` | NotFound | 3 |
| `0x80070005` | AccessDenied | 5 |
| `0x80070015` | DeviceNotReady | 21 |
| `0x80070020` | Sharing | 32 |
| `0x80004005` (E_FAIL) | Unknown | 0 |

  (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:335-367)
- 항목별 실패는 shell 이 자기 대화상자로 이미 알렸으므로, `PerformOperations` 가 성공을 내면 다시 말하지 않는다.
- 취소는 shell 에 넘기기 전까지만 통한다. 넘긴 뒤에는 shell 진행률 대화상자의 취소 버튼이 유일한 수단이다.
- 실물 검증(%TEMP% 아래): 복사하면 원본이 남고 대상에 생긴다; 이동하면 원본이 사라진다; 이름변경; 없는 원본 복사 → NotFound(열기
  단계에서 걸려 대화상자가 뜨지 않음). 삭제는 사용자의 휴지통을 쓰므로 자동 검증하지 않는다. (tests/FlexDir.Shell.Tests/Operations/ShellFileOperationsTests.cs:524-611)
- 함정: COM 인터페이스 선언은 vtable 순서가 계약이다. 부르지 않는 메서드도 자리를 지켜야 한다. 진행 싱크는 shell 이 **우리를** 부르는
  쪽이라 모든 메서드를 실제로 구현해야 한다. (src/FlexDir.Shell/Operations/ShellFileOperations.cs:590-596,682-685)

---

## 10. 항목 실행 (더블클릭·Enter)

**API**: `ShellExecuteExW(SHELLEXECUTEINFOW)` 하나. (src/FlexDir.Shell/Activation/ShellItemActivator.cs:95-137)

| 필드 | 값 |
|---|---|
| `cbSize` | 구조체 크기 (모든 필드를 순서대로 선언해야 한다 — shell 은 크기로 버전을 판정한다) |
| `fMask` | `SEE_MASK_INVOKEIDLIST(0x0C) | SEE_MASK_NOASYNC(0x100)` |
| `hwnd` | NULL |
| `lpVerb` | NULL (기본 동사) |
| `lpFile` | 항목의 `DisplayPath` |
| `lpParameters` | NULL |
| `lpDirectory` | 항목의 부모 폴더 `DisplayPath`. 부모가 없으면(드라이브 루트·서버) NULL |
| `nShow` | `SW_SHOWNORMAL(1)` |

- `SEE_MASK_INVOKEIDLIST`: 항목의 `IContextMenu` 를 거쳐 탐색기의 더블클릭과 같은 동사를 고른다(그래서 STA 필요).
- `SEE_MASK_NOASYNC`: DDE 를 쓰는 옛 프로그램(Office 계열)이 대화를 끝낼 때까지 기다린다. 워커에 메시지 루프가 없어서 필요하다.
- **`SEE_MASK_NOCLOSEPROCESS` 를 주지 않는다**(프로세스 핸들을 받지 않고 기다리지 않는다).
- **`SEE_MASK_FLAG_NO_UI` 를 주지 않는다.** 연결 프로그램이 없으면 shell 이 '연결 프로그램' 대화상자를 띄운다. 주면 조용히 1155 로
  돌아와 더블클릭이 아무 일도 안 하는 것처럼 보인다. (src/FlexDir.Shell/Activation/ShellItemActivator.cs:17-22)
- 작업 디렉터리를 부모로 주는 이유: 주지 않으면 실행된 프로그램이 상주 프로세스의 현재 디렉터리(무관한 폴더)를 물려받는다.
- 실행 위치: STA 워커 2개. (tests/FlexDir.Shell.Tests/Activation/ShellItemActivatorTests.cs:36-51)
- 결과 변환 (실패 코드는 `GetLastError`): (src/FlexDir.Shell/Activation/ShellItemActivator.cs:63-93)

| 상황 | 결과 |
|---|---|
| 성공 | 성공 |
| 1155 (ERROR_NO_ASSOCIATION — shell 이 '연결 프로그램' 대화상자를 띄운 뒤) | 성공 (오류 아님) |
| 1223 (ERROR_CANCELLED — 사용자가 대화상자를 닫음) | 성공 (오류 아님) |
| 2, 3 | NotFound 오류 (코드 유지) |
| 5 | AccessDenied 오류 |
| 193 (ERROR_BAD_EXE_FORMAT) 등 표에 없는 코드 | Unknown 오류 (코드 유지) |
| 실패인데 코드 0 | Unknown 오류, 코드 0 |

  오류의 위치는 실행하려던 항목이고, 메시지에 그 표시 경로(예: `C:\Temp\없는파일.txt`)가 들어간다.
  (tests/FlexDir.Shell.Tests/Activation/ShellItemActivatorTests.cs:82-165)
- 시작 전 취소 → shell 호출 없음. `null` 항목 → 인자 오류. (tests/FlexDir.Shell.Tests/Activation/ShellItemActivatorTests.cs:169-197)

---

## 11. 드라이브 목록

(src/FlexDir.Shell/Storage/SystemDriveList.cs)

- 원천: .NET `DriveInfo.GetDrives()`(논리 드라이브 문자 순서). 열거 자체가 IO 오류로 실패하면 빈 목록. 스레드풀에서. (src/FlexDir.Shell/Storage/SystemDriveList.cs:39-72)
- 드라이브 이름(`C:\`)이 위치로 파싱되지 않으면 버린다.
- 라벨: `"{이름} ({문자})"`, 문자는 `C:` 형태(후행 `\` 제거). 이름은 볼륨 이름이고, 드라이브가 준비되지 않았거나 볼륨 이름이 비었거나
  읽다가 IO·권한·드라이브 없음 오류가 나면 유형 이름으로 대신한다. 같은 이름의 볼륨이 둘일 수 있어 문자는 항상 붙인다.
  (src/FlexDir.Shell/Storage/SystemDriveList.cs:74-101, tests/FlexDir.Shell.Tests/Storage/SystemDriveListTests.cs:28-42)

| 드라이브 유형 | 유형 이름 |
|---|---|
| Fixed | `로컬 디스크` |
| Removable | `이동식 디스크` |
| Network | `네트워크 드라이브` |
| CDRom | `DVD 드라이브` |
| Ram | `RAM 디스크` |
| 그 밖 | `드라이브` |

  예: `로컬 디스크 (C:)`, `Data (D:)`. (src/FlexDir.Shell/Storage/SystemDriveList.cs:103-111)
- 서버: 네트워크 드라이브에만 붙는다. `WNetGetConnectionW("Z:", 버퍼 260자, &길이)` 가 0 을 내면 원격 이름(`\\server\share`)을
  첫 NUL 까지 읽고, 그 위치의 **서버**(`\\server`)를 위치로 만든다. 실패(끊긴 매핑 포함)하거나 파싱되지 않으면 서버 없음.
  네트워크 드라이브가 아니면 서버 없음. (src/FlexDir.Shell/Storage/SystemDriveList.cs:113-160, tests/FlexDir.Shell.Tests/Storage/SystemDriveListTests.cs:44-69)
  - 예: `Z:` → `\\10.10.10.23`. 공유까지가 아니라 서버까지다 — 트리의 네트워크 항목은 서버이고, 그 아래 공유 목록은 라우팅이 낸다.
- 네트워크 이웃(`WNetOpenEnum` 으로 주변 훑기)은 하지 않는다. 없는 서버 하나에 42초를 쓴다. `WNetGetConnection` 은 이미 맺은 연결의
  이름을 되읽을 뿐이다. (src/FlexDir.Shell/Storage/SystemDriveList.cs:23-28)
- 함정: 드라이브마다 묻는 준비 여부·볼륨 이름은 저장소에 닿는다. 끊긴 매핑·빈 카드 리더에서 초 단위로 막힌다.
- 시작 전 취소 → 취소 예외. 실행 중인 드라이브가 목록에 반드시 있다. (tests/FlexDir.Shell.Tests/Storage/SystemDriveListTests.cs:17-26,71-80)

---

## 12. 드라이브 용량 (상태표시줄의 여유 공간)

(src/FlexDir.Shell/Storage/FileSystemDriveSpace.cs)

- 루트 = `DisplayPath` 의 경로 루트(.NET `Path.GetPathRoot`: `C:\` 또는 `\\server\share`). 비면 `null`. (src/FlexDir.Shell/Storage/FileSystemDriveSpace.cs:32-44)
- 루트가 `\\` 로 시작(UNC): 끝에 `\` 가 없으면 붙여 `GetDiskFreeSpaceExW(루트\, &호출자에게 가능한 여유, &전체, &전체 여유)`. 성공이면
  (여유 = 호출자에게 가능한 여유, 전체), 실패면 `null`. (src/FlexDir.Shell/Storage/FileSystemDriveSpace.cs:51-54,74-89)
  - 함정: 드라이브 문자 전용 API(`DriveInfo`)에 UNC 루트를 주면 인자 오류가 나고, 그것이 "모른다"로 접혀 여유 공간이 조용히 사라진다.
  - 함정: `\\server\share` 처럼 후행 구분자가 없으면 `GetDiskFreeSpaceEx` 가 공유 자체를 가리키지 못한다.
- 드라이브 문자: 드라이브가 준비됐으면 (호출자에게 가능한 여유 공간, 전체 크기), 아니면 `null`. IO·권한·인자 오류 → `null`.
  (src/FlexDir.Shell/Storage/FileSystemDriveSpace.cs:56-71)
- 실패는 던지지 않는다(`null` = 모른다). 스레드풀에서. 시작 전 취소만 예외. (tests/FlexDir.Shell.Tests/Storage/FileSystemDriveSpaceTests.cs)
  - 테스트: 임시 폴더 → 전체 > 0, 0 ≤ 여유 ≤ 전체. 깊은 폴더와 그 드라이브 루트 → 같은 전체 크기. 없는 드라이브 `Q:\nowhere` → `null`.

---

## 13. 네트워크 위치 ('네트워크 위치 추가'로 등록한 곳)

(src/FlexDir.Shell/Storage/ShellNetworkPlaceList.cs)

- 위치: `%APPDATA%\Microsoft\Windows\Network Shortcuts\`. Windows 는 마법사 결과를 **이름 폴더 하나 + 그 안의 `target.lnk`** 로 저장한다.
  드라이브 문자도 WNet 세션도 만들지 않아 드라이브 목록으로는 보이지 않는다. (src/FlexDir.Shell/Storage/ShellNetworkPlaceList.cs:13-18,77-81)
- 절차 (STA 워커 1개): (src/FlexDir.Shell/Storage/ShellNetworkPlaceList.cs:92-130)
  1. 그 폴더의 하위 폴더 목록(비재귀). 폴더가 없거나 IO·권한 오류면 빈 목록(오류 아님).
  2. 하위 폴더마다 `target.lnk` 가 없으면 건너뛴다(폴더 안에 `.lnk` 파일이 바로 놓인 다른 모양은 보지 않는다).
  3. 바로가기 해석 결과가 있고 위치로 파싱되면 (위치, **라벨 = 폴더 이름**)으로 넣는다. 아니면 건너뛴다.
  4. 라벨로 **자연 정렬**(목록·트리와 같은 비교기 — 정의는 Core 소관).
- 바로가기 해석: (src/FlexDir.Shell/Storage/ShellNetworkPlaceList.cs:132-162)
  - `CoCreateInstance(CLSID_ShellLink {00021401-0000-0000-C000-000000000046})` → `IShellLinkW`({000214F9-0000-0000-C000-000000000046}).
  - `IPersistFile::Load(링크 경로, STGM_READ(0))`.
  - `IShellLinkW::GetPath(버퍼 260자, 260, &WIN32_FIND_DATAW, SLGP_RAWPATH(0x4))` — 찾기 데이터 구조체는 쓰지 않지만 NULL 이 아니라
    실제 버퍼를 넘긴다(NULL 을 거부하는 구현이 있다). 첫 NUL 까지 읽고 비었거나 공백이면 없음.
  - **`IShellLink::Resolve` 를 부르지 않는다.** 링크가 살아 있는지 확인하러 네트워크로 나가 죽은 서버 하나에 수십 초를 쓴다. 저장된
    문자열만 꺼낸다.
  - COM 오류 → 없음(깨진 바로가기는 목록에서 빠진다). 객체는 끝나면 해제.
- 테스트 고정값: (tests/FlexDir.Shell.Tests/Storage/ShellNetworkPlaceListTests.cs)
  - 폴더 `NAS_HOME`(→ `\\10.10.10.23\home`), `DEV` → 2개, `NAS_HOME` 라벨·경로 일치.
  - 폴더 `dev-server` → `\\10.10.20.30\rsj0811\workspace\docker-imx6-zeus\work` 이면 라벨 `dev-server`(경로에서 유도하지 않음).
  - 라벨 `place10`, `place2`, `place1` → `place1`, `place2`, `place10` 순.
  - 링크 없는 폴더 → 빠짐. 해석 `null` → 빠짐. 대상 `::{20D04FE0-3AEA-1069-A2D8-08002B30309D}`(shell 네임스페이스) → 빠짐.
  - 등록 없음·폴더 없음 → 빈 목록. 시작 전 취소 → 취소 예외.

---

## 14. 알려진 폴더 (홈·바탕화면·문서·다운로드·사진)

(src/FlexDir.Shell/Locations/KnownFolderList.cs)

- 언제나 다섯 개를 이 순서로 낸다. 없는 폴더도 위치 `null` 로 자리를 지킨다(거르는 것은 호출자). (src/FlexDir.Shell/Locations/KnownFolderList.cs:41-52, tests/FlexDir.Shell.Tests/Locations/KnownFolderListTests.cs:22-45)

| 순서 | 종류 | 라벨(고정) | 원천 |
|---|---|---|---|
| 1 | Home | `홈` | .NET `SpecialFolder.UserProfile` |
| 2 | Desktop | `바탕화면` | .NET `SpecialFolder.DesktopDirectory` (가상 shell 폴더 `Desktop` 이 아님) |
| 3 | Documents | `문서` | .NET `SpecialFolder.MyDocuments` |
| 4 | Downloads | `다운로드` | `SHGetKnownFolderPath(FOLDERID_Downloads {374DE290-123F-4565-9164-39C4925E467B}, dwFlags = 0, hToken = NULL)` |
| 5 | Pictures | `사진` | .NET `SpecialFolder.MyPictures` |

- 라벨은 OS 언어와 무관하게 위 한국어 다섯이다(경로 조각을 쓰면 영문 Windows 에서 메뉴에 영문·한글이 섞인다).
- 다운로드: 반환값 0 이면 문자열을 읽고, 아니면 없음. **성공·실패와 무관하게 결과 포인터를 `CoTaskMemFree`** (NULL 이면 무해). (src/FlexDir.Shell/Locations/KnownFolderList.cs:77-93)
- 경로가 비었거나 파싱되지 않거나 조회가 던지면 위치 `null`. 던지지 않는다. (src/FlexDir.Shell/Locations/KnownFolderList.cs:54-75)
- 스레드풀에서 한다(리디렉션된 폴더 — OneDrive·로밍 프로필 — 는 네트워크로 내려가 초 단위로 막힌다). 동기 완료하지 않는다. 시작 전 취소 → 취소 예외.
  (tests/FlexDir.Shell.Tests/Locations/KnownFolderListTests.cs:116-140)
- 홈은 언제나 위치가 있다. 위치는 전부 절대 경로이고 표시 경로를 다시 파싱하면 자기 자신이다. 두 번 부르면 같은 결과.
  (tests/FlexDir.Shell.Tests/Locations/KnownFolderListTests.cs:47-114)

---

## 15. 외부 도구 찾기 (VS Code · 터미널)

(src/FlexDir.Shell/Tools/AppPathsToolCatalog.cs)

- "있는가"만 답한다. 프로세스를 띄우지 않는다. 스레드풀에서. **캐시하지 않는다** — 부를 때마다 레지스트리·디스크를 다시 본다.
  (src/FlexDir.Shell/Tools/AppPathsToolCatalog.cs:97-109, tests/FlexDir.Shell.Tests/Tools/AppPathsToolCatalogTests.cs:147-175)
- 후보를 앞에서부터 보고 **실제로 파일이 있는 첫 후보**의 경로를 낸다. 하나도 없으면 `null`(오류 아님). 후보마다 취소를 본다.
  (src/FlexDir.Shell/Tools/AppPathsToolCatalog.cs:111-129)
- 후보 하나의 판정: 값이 없거나 공백 → 없음. 값을 `Trim` → 양끝 `"` 제거 → `Trim`. 결과가 비지 않고 파일이 있으면 그 경로. 조회(레지스트리·
  파일 확인)가 **어떤 예외를 던져도 그 후보만 없음**으로 하고 다음 후보로 간다. (src/FlexDir.Shell/Tools/AppPathsToolCatalog.cs:131-167)
- App Paths 후보: 키 `{하이브}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{실행 파일}` 의 **기본값(이름 없는 값)** 문자열.
  키가 없으면 없음. (src/FlexDir.Shell/Tools/AppPathsToolCatalog.cs:56-59,169-174,238-242)
- 환경 변수 후보: 변수 값이 비어 있지 않으면 `값\상대경로`, 변수가 없거나 비면 그 후보를 건너뛴다. (src/FlexDir.Shell/Tools/AppPathsToolCatalog.cs:176-183)

| 도구 | 후보 순서 |
|---|---|
| 에디터 (`code.exe`) | App Paths HKCU → App Paths HKLM. **그 둘뿐**(PATH 를 보지 않는다) |
| WindowsTerminal | `%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe` → App Paths HKCU `wt.exe` → HKLM `wt.exe` |
| PowerShell7 | App Paths HKCU `pwsh.exe` → HKLM `pwsh.exe` → `%ProgramFiles%\PowerShell\7\pwsh.exe` |
| WindowsPowerShell | `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe` |
| CommandPrompt | `%SystemRoot%\System32\cmd.exe` |
| GitBash | `%ProgramFiles%\Git\git-bash.exe` → `%ProgramW6432%\Git\git-bash.exe` → `%ProgramFiles(x86)%\Git\git-bash.exe` |
| Custom | 언제나 `null`. 조회를 하나도 하지 않는다 |
| 정의되지 않은 값 | 범위 오류 (`알 수 없는 프리셋이다.`) |

(src/FlexDir.Shell/Tools/AppPathsToolCatalog.cs:185-236)

- 순서의 근거가 동작을 정한다: HKCU 가 먼저(VS Code 사용자 설치본은 HKLM 에 흔적이 없다); 에디터에 PATH 폴백이 없음(App Paths 를 치우면
  버튼이 실제로 비활성이 되어야 한다 — PATH 의 셸 래퍼 `code` 가 잡히면 안 된다); `wt.exe` 는 Store 앱 실행 별칭이 먼저; `git-bash.exe` 는
  App Paths 에 흔적을 남기지 않는다.
- 테스트 고정값 (`tests/FlexDir.Shell.Tests/Tools/AppPathsToolCatalogTests.cs`):
  - HKCU 와 HKLM 에 다 있으면 HKCU 값. 레지스트리에 있는데 파일이 없으면 `null`. PATH 에 `code.exe` 가 있어도 레지스트리에 없으면 `null`.
  - `"C:\…\Code.exe"`(따옴표) → 따옴표 벗긴 경로.
  - 레지스트리가 `SecurityException` 을 던지면 에디터 `null`; PowerShell7 은 `%ProgramFiles%` 후보로 넘어간다. 파일 확인이 던지면 `null`.
  - Windows Terminal 이 WindowsApps 에 없으면 App Paths 값. Git Bash 는 `ProgramFiles` → `ProgramW6432` → `ProgramFiles(x86)` 순 폴백.
    세 변수가 모두 없으면 `null`.
  - Custom → `null`, 레지스트리 조회 0번. 두 번 부르면 레지스트리 조회 2번.
  - 실물: CommandPrompt 는 이 기계에서 `cmd.exe` 로 끝나는 존재하는 파일.

---

## 16. 외부 도구 실행

(src/FlexDir.Shell/Tools/ProcessToolLauncher.cs)

- 입력: 실행 파일, 인자 한 줄(이미 `{path}` 치환이 끝난 것 — 치환은 Core 소관), 작업 폴더. 출력: 오류 종류(성공 = None). **실패를 던지지
  않는다**(취소만 예외). (src/FlexDir.Shell/Tools/ProcessToolLauncher.cs:65-83)
- 실행 파일이 `null`·빈 문자열·공백뿐이면 **아무것도 시도하지 않고** NotFound(사용자 지정을 고르고 아직 경로를 안 적은 정상 중간 상태).
  (tests/FlexDir.Shell.Tests/Tools/ProcessToolLauncherTests.cs:204-223)
- 시작 전 취소 → 취소 예외, 아무것도 띄우지 않음. 작업 폴더 `null` → 인자 오류.
- 프로세스 생성 (.NET `Process.Start`, 스레드풀에서): (src/FlexDir.Shell/Tools/ProcessToolLauncher.cs:85-140)
  - 파일 이름 = 실행 파일 그대로, 인자 = 인자 한 줄 **그대로**(쪼개거나 다시 따옴표를 붙이지 않는다), 작업 디렉터리 = 작업 폴더 `DisplayPath`.
  - **shell 실행을 쓰지 않는다**(`UseShellExecute = false`, 즉 `CreateProcessW` 경로). shell 실행은 작업 디렉터리를 무시하는 경우가 있고
    실패가 shell 대화상자(모달)로 나온다.
  - 받은 프로세스 핸들은 곧바로 놓는다. 종료를 기다리지 않는다(기다리면 터미널이 닫힐 때까지 묶인다).
- 테스트 고정값: (tests/FlexDir.Shell.Tests/Tools/ProcessToolLauncherTests.cs)
  - `C:\Program Files\WindowsApps\wt.exe`, 인자 `-d "C:\Temp\a b"` → 둘 다 바뀌지 않고 실린다. 인자 빈 문자열 → 빈 문자열로 실리고 성공.
  - 실행 지점이 돌아온 뒤 2초 안에 끝난다(기다리지 않음). 호출 스레드가 아닌 스레드풀 스레드에서 돈다.
- 실패 변환:

| 실행 중 예외 | 결과 |
|---|---|
| Win32 오류 2 | NotFound |
| Win32 오류 5 | AccessDenied |
| Win32 오류 1223 | Unknown (표에 없으므로) |
| Win32 오류 0 | Unknown (None 은 이 포트에서 성공이므로) |
| 파일 없음 · 디렉터리 없음 · 잘못된 작업(띄울 것 미정) · 플랫폼 미지원 | NotFound |
| 취소 예외 | 그대로 던진다 |
| 그 밖 모든 예외 | Unknown (예외 문자열을 상태표시줄에 흘리지 않는다) |

  Win32 코드 분류는 §0.3 표 하나만 쓴다. (src/FlexDir.Shell/Tools/ProcessToolLauncher.cs:101-134)

---

## 17. 시스템 테마 조회

(src/FlexDir.Shell/Settings/RegistrySystemThemeSource.cs)

- 레지스트리 `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` 의 DWORD 값 `AppsUseLightTheme`.
- 결과는 "다크인가": 값이 정수 **0** 이면 `true`(다크), 그 밖(1, 값 없음 — 기본 1 로 읽음, 정수가 아닌 값)은 `false`(라이트).
- 읽기가 보안·권한·IO 오류를 내면 `false`(라이트 — Windows 기본값). 던지지 않는다.
- 스레드풀에서 한다. 시작 전 취소 → 취소 예외. (tests/FlexDir.Shell.Tests/Settings/RegistrySystemThemeSourceTests.cs)
- 값의 변화 감지(테마 변경 알림)는 이 계층이 아니라 Host 소관이다.

---

## 18. 업데이트 (Velopack)

(src/FlexDir.Shell/Updates/VelopackUpdateSource.cs, src/FlexDir.Shell/FlexDir.Shell.csproj:20, src/FlexDir.Host/Composition/AppComposition.cs:62-66, src/FlexDir.Host/Program.cs:35-38)

- 패키지: Velopack 1.2.0.
- 피드: GitHub 저장소 `https://github.com/solitasroh/flex-dir`, 액세스 토큰 없음(public), 사전 릴리스 제외(`prerelease: false`).
  업데이트 원본은 `GithubSource(피드, accessToken: null, prerelease: false)`.
- 앱 진입점의 **가장 첫 줄**에서 Velopack 부트스트랩(`VelopackApp.Build().Run()`)을 돌린다. 설치·갱신·제거 때 Windows 가 이 exe 를 특별한
  인자로 부르는데 그 호출은 창 없이 끝나야 한다. 뒤로 밀면 설치 중에 앱이 뜨고 단일 인스턴스 뮤텍스가 잡힌다. 설치되지 않은 실행에서는
  아무 일도 하지 않는다.
- Velopack 설치 위치는 `%LOCALAPPDATA%\flex-dir` 다(그래서 사용자 데이터는 거기 두지 않는다 — §19.1). (src/FlexDir.Host/Composition/AppComposition.cs:79-88)
- 매니저 준비: 부트스트랩이 세운 locator 가 없으면(= 설치된 앱으로 실행되지 않음: `dotnet run`, 빌드 산출물 직접 실행, 테스트 실행기)
  매니저 없음. 있으면 처음 필요할 때 한 번 만들고 재사용한다. 생성 시점에 만들지 않는다(부트스트랩 전에 만들면 던져 앱 전체가 못 뜬다).
  (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:52-71)
- **확인**(`Check`): (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:73-99)
  1. 시작 전 취소 → 취소 예외.
  2. 매니저가 없거나 설치된 실행이 아니면 **네트워크에 닿지 않고** `null`(새 버전 없음). 2초 안에 끝난다. (tests/FlexDir.Shell.Tests/Updates/VelopackUpdateSourceTests.cs:25-53)
  3. 스레드풀에서 `CheckForUpdatesAsync()`(취소 불가 — 취소는 결과를 버리는 것까지). 끝난 뒤 취소를 다시 본다.
  4. 받은 결과를 "마지막 확인 결과"로 기억한다(다운그레이드여도 기억한다).
  5. 결과가 없거나 **다운그레이드**(`IsDowngrade`)면 `null`. 피드에서 릴리스를 내리면 여기로 온다 — 새 버전으로 그리면 사용자가 뒤로 가는
     설치를 승인하게 된다.
  6. 아니면 새 버전 = `TargetFullRelease.Version` 의 문자열.
- **받기**(`Download`): 요청한 버전 문자열이 마지막 확인 결과의 버전 문자열과 서수 비교로 같아야 한다. 확인한 적이 없거나 다르면
  `InvalidOperationException`(`확인이 찾은 버전이 아니다: '{버전}'. 받기·적용은 CheckAsync 가 낸 것만 받는다.`). 같으면
  `DownloadUpdatesAsync(그 결과, progress: null, cancelToken: 취소 토큰)`. (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:101-109,126-140, tests/FlexDir.Shell.Tests/Updates/VelopackUpdateSourceTests.cs:89-99)
- **적용**(`ApplyAndRestart`): 같은 검사 후 `ApplyUpdatesAndRestart(TargetFullRelease)`. 돌아오지 않는다(프로세스 교체). 설치된 실행이 아니면
  `InvalidOperationException`(`설치된 실행이 아니다. 업데이트를 적용할 수 없다.`). (src/FlexDir.Shell/Updates/VelopackUpdateSource.cs:111-124)
- 인자: 피드가 `null` → 인자 오류(null), 빈 문자열·공백 → 인자 오류. 받기·적용에 `null` 업데이트 → 인자 오류. (tests/FlexDir.Shell.Tests/Updates/VelopackUpdateSourceTests.cs:55-87)
- 확인 시작 시점(앱 시작 직후, 기다리지 않음)과 알림 표시는 Host·App 소관이다. (src/FlexDir.Host/Program.cs:144-150)

---

## 19. 디스크에 쓰는 파일

### 19.1 위치와 파일 목록

- 상태 폴더: **`%APPDATA%\flex-dir\`**(로밍 AppData, .NET `SpecialFolder.ApplicationData`). 설정·즐겨찾기·뷰 상태·사용 기록이 모두 이 한
  폴더에 있다. 이 속성을 읽는 것만으로 폴더를 만들지 않는다 — 각 저장소가 저장할 때 만든다. (src/FlexDir.Host/Composition/AppComposition.cs:75-91,115,180,191,207)
  - `%LOCALAPPDATA%\flex-dir\` 가 아니다. 그곳은 Velopack 설치 폴더(`current\`, `packages\`, `Update.exe`)이고, 갱신·제거가 그 폴더를
    건드리면 사용자 데이터가 사라진다.
  - 뷰 상태 저장소에 `%LOCALAPPDATA%\flex-dir` 를 가리키는 기본 위치 속성이 남아 있지만 조립에서 쓰지 않는다. 실제 위치는 위 상태 폴더다.
    (src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:48-50)

| 파일 | 내용 | 깨졌을 때 | 쓰기 방식 |
|---|---|---|---|
| `settings.json` | 설정 | `settings.json.bak` 으로 옮기고 기본값 | 임시 파일 `settings.json.tmp` 에 쓰고 교체 |
| `favorites.json` | 즐겨찾기 | `favorites.json.bak` 으로 옮기고 빈 목록 | 임시 파일 `favorites.json.tmp` 에 쓰고 교체 |
| `view-state.json` | 폴더별 뷰·창·페인·탭 | 옮기지 않고 기본값(다음 저장이 덮어씀) | 읽고-고치고-임시 파일 `view-state.json.tmp` 에 쓰고 교체 |
| `usage.log` | 사용한 날 (하루 한 줄) | 손상된 줄은 무시하고 덧붙임 | 덧붙이기 |
| `perf.log`, `error.log` | 계측·오류 기록 | — | Host 소관(이 문서 범위 밖) |

(src/FlexDir.Shell/Settings/JsonSettingsStore.cs:31,52-54, src/FlexDir.Shell/Favorites/JsonFavoriteStore.cs:25,46-48, src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:21,44-45, src/FlexDir.Shell/Usage/FileUsageLog.cs:23, src/FlexDir.Host/Diagnostics/PerformanceLog.cs:36, src/FlexDir.Host/Diagnostics/ErrorLog.cs:45)

- 설정·즐겨찾기·뷰 상태가 **서로 다른 파일**인 것이 동작이다: 뷰 상태는 캐시라 깨지면 기본값으로 접는데, 같은 파일에 설정·즐겨찾기가 있으면
  그 사건이 "숨김 파일을 보겠다", 모아 둔 즐겨찾기를 함께 지운다. 즐겨찾기를 저장해도 `view-state.json` 은 생기지 않는다.
  (tests/FlexDir.Shell.Tests/Favorites/JsonFavoriteStoreTests.cs:66-74)

### 19.2 JSON 공통 형식

(src/FlexDir.Shell/Settings/JsonSettingsStore.cs:34-38, src/FlexDir.Shell/Favorites/JsonFavoriteStore.cs:28-32, src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:25-30)

- 직렬화기: .NET `System.Text.Json`. 필드 이름 **camelCase**, **들여쓰기 출력**(사람이 열어 고칠 수 있어야 한다 — 되찾는 마지막 수단).
  들여쓰기 2칸, `"이름": 값` 처럼 콜론 뒤 공백 하나. 테스트가 `"theme": "Dark"`, `"terminalPreset": "WindowsTerminal"` 문자열과 줄바꿈의
  존재를 고정한다. (tests/FlexDir.Shell.Tests/Settings/JsonSettingsStoreTests.cs:87-95,156-167,260-272)
- 파일 인코딩: 쓰기는 UTF-8(BOM 없음). 읽기는 BOM 이 있으면 그것을 따른다(.NET `File.ReadAllTextAsync` 기본).
- 경로는 모두 **표시형**(`C:\work`, `\\10.10.10.23\home`)으로 저장한다. JSON 문자열 안에서 `\` 는 `\\` 로 이스케이프된다(파일에 `C:\\work`).
  (tests/FlexDir.Shell.Tests/Favorites/JsonFavoriteStoreTests.cs:76-83)
- 열거형은 **이름 문자열**로 저장한다(숫자로 저장하면 열거형 순서가 바뀌는 날 저장 파일의 뜻이 조용히 바뀐다).
- 저장 형식은 Core 타입과 분리된 별도 레코드다. 모든 필드를 관대하게(대부분 nullable) 읽고, 검증은 읽은 뒤 항목별로 한다 — 깨진 값 하나가
  전체를 막지 않게.
- 모르는 필드는 무시한다(옛/새 버전 호환). 없는 필드는 기본값.
- 쓰기 방식(세 JSON 파일 공통):
  1. 저장소 인스턴스마다 쓰기 잠금 하나(동시 저장 직렬화). 잠금 대기는 취소 가능.
  2. 상태 폴더가 없으면 만든다.
  3. `{파일}.tmp` 에 전체를 쓴다(취소 가능 — 쓰다 취소되면 `.tmp` 만 남고 정본은 그대로).
  4. `{파일}.tmp` → `{파일}` 로 **덮어쓰며 이동**(원자적 교체). 정상 저장 뒤 `.tmp` 는 남지 않는다.
  - 제자리에서 덮어쓰지 않는 이유: 쓰다 죽으면 반쪽 파일이 정본이 되고, 다음 실행에서 손상으로 읽혀 기억이 통째로 날아간다.
  (src/FlexDir.Shell/Settings/JsonSettingsStore.cs:107-122, tests/FlexDir.Shell.Tests/Settings/JsonSettingsStoreTests.cs:242-258, tests/FlexDir.Shell.Tests/ViewState/JsonViewStateStoreTests.cs:427-435)
- **디바운스는 저장소에 없다.** 저장할 때마다 곧바로 파일을 쓴다. 언제 저장하는지는 호출자(App·Host) 소관이다.
- 읽기에는 잠금이 없다. 원자적 교체라 읽는 쪽은 옛 파일이나 새 파일 중 하나를 본다.
- 읽기 실패 처리 공통: 파일·폴더 없음 → 첫 실행(오류 아님). 잠김·권한 등 IO 오류 → 파일을 건드리지 않고 이번만 기본값.

### 19.3 `settings.json`

(src/FlexDir.Shell/Settings/JsonSettingsStore.cs)

**스키마** (필드는 이 순서로 쓴다):

| 필드 | JSON 타입 | 쓰는 값 | 읽을 때 | 기본값 |
|---|---|---|---|---|
| `startMode` | string | `"LastFolder"` 또는 `"Fixed"` | 이름(대소문자 무시)·숫자 문자열 허용. 해석 안 되면 기본값 | `"LastFolder"` |
| `startFolder` | string \| null | 고정 시작 폴더 표시 경로, 없으면 `null` | 위치로 파싱 안 되면 `null`(정하지 않음) | `null` |
| `showHiddenItems` | bool \| null | `true`/`false` | `null`·없음 → 기본값 | `false` |
| `theme` | string | `"System"`, `"Light"`, `"Dark"` | 이름(대소문자 무시)·숫자 문자열 허용. 해석 안 되면 기본값 | `"System"` |
| `terminalPreset` | string | `"WindowsTerminal"`, `"PowerShell7"`, `"WindowsPowerShell"`, `"CommandPrompt"`, `"GitBash"`, `"Custom"` | 이름(대소문자 무시)으로 해석되고 **정의된 값**일 때만. 숫자 문자열 `"99"` 같은 정의 밖 값 → 기본값 | `"WindowsTerminal"` |
| `terminalExecutable` | string \| null | 사용자 지정 실행 파일. 빈 문자열·공백뿐이면 `null` 로 쓴다 | 빈 문자열·공백뿐 → `null` | `null` |
| `terminalArguments` | string \| null | 사용자 지정 인자 한 줄(`{path}` 가 현재 폴더로 바뀜). 빈 문자열·공백뿐이면 `null` | 빈 문자열·공백뿐 → `null` | `null` |

(src/FlexDir.Shell/Settings/JsonSettingsStore.cs:91-169,191-214, src/FlexDir.Core/Settings/ISettingsStore.cs:9-89, src/FlexDir.Core/Tools/ExternalToolCommand.cs:8-16)

**예시** (기본값을 저장한 파일):

```json
{
  "startMode": "LastFolder",
  "startFolder": null,
  "showHiddenItems": false,
  "theme": "System",
  "terminalPreset": "WindowsTerminal",
  "terminalExecutable": null,
  "terminalArguments": null
}
```

**예시** (사용자 지정 터미널·고정 시작 폴더):

```json
{
  "startMode": "Fixed",
  "startFolder": "C:\\work",
  "showHiddenItems": true,
  "theme": "Dark",
  "terminalPreset": "Custom",
  "terminalExecutable": "wezterm-gui.exe",
  "terminalArguments": "start --cwd \u0022{path}\u0022"
}
```

(값 안의 `"` 는 직렬화기 기본 설정상 `\u0022` 로 이스케이프되어 나간다 — 읽는 쪽은 `\"` 와 `\u0022` 를 모두 받아야 한다. §불확실한 것 참조.)

**버전 처리·호환** — 하나의 파일 형식이며 버전 필드가 없다. 필드가 늘어난 역사가 있고 옛 파일은 그대로 읽힌다:
- 테마가 들어오기 전 파일(`{"startMode": "Fixed", "showHiddenItems": true}`) → 테마 `System`. (tests/FlexDir.Shell.Tests/Settings/JsonSettingsStoreTests.cs:109-116)
- 터미널 설정이 들어오기 전 파일 → 프리셋 `WindowsTerminal`, 실행 파일·인자 `null`, 나머지는 파일 값. (tests/FlexDir.Shell.Tests/Settings/JsonSettingsStoreTests.cs:197-220)
- `{}` → 전부 기본값. (tests/FlexDir.Shell.Tests/Settings/JsonSettingsStoreTests.cs:320-328)

**항목별 판정** (파일이 JSON 으로 읽히기만 하면 값 하나가 깨져도 나머지는 산다):

| 파일 내용 | 결과 | `.bak` 생성 |
|---|---|---|
| `{ "theme": "Blah", "showHiddenItems": true }` | 테마 System, 숨김 true | 아니오 |
| `{ "terminalPreset": "Nonsense", "theme": "Dark", "showHiddenItems": true }` | 프리셋 WindowsTerminal, 테마 Dark, 숨김 true | 아니오 |
| `{ "terminalPreset": "99" }` | 프리셋 WindowsTerminal | 아니오 |
| `{ "startMode": "Blah", "showHiddenItems": true }` | 시작 LastFolder, 숨김 true | 아니오 |
| `{ "startMode": "Fixed", "startFolder": "||이건 경로가 아니다||", "showHiddenItems": true }` | 시작 Fixed, 시작 폴더 `null`, 숨김 true | **아니오** |
| `{ 이건 JSON 이 아니다` | 전부 기본값 | **예** |
| 파일 없음 | 전부 기본값 | 아니오 |

(tests/FlexDir.Shell.Tests/Settings/JsonSettingsStoreTests.cs:97-318)

- 함정: 숫자 문자열 프리셋(`"99"`)을 정의된 값인지 확인하지 않고 받으면, 그 값이 프리셋 이름을 만드는 곳(설정 패널 표시·[실행해 보기]·
  터미널 명령) 세 곳에서 던져 앱을 무너뜨린다.
- **깨진 파일(JSON 해석 실패)**: 원본을 `settings.json.bak` 으로 **덮어쓰며 옮기고**(이미 있던 `.bak` 은 대체됨) 기본값을 돌려준다. 옮기기가
  실패하면 원본이 그대로 남는다(그것도 보존이다). 조용히 덮어쓰지 않는다 — 기본값으로 읽은 뒤 다음 저장이 덮어쓰면 영영 사라진다.
  (src/FlexDir.Shell/Settings/JsonSettingsStore.cs:75-81,171-181, tests/FlexDir.Shell.Tests/Settings/JsonSettingsStoreTests.cs:274-285)
- 왕복 테스트는 반드시 새 인스턴스로 읽어 확인한다(같은 인스턴스는 메모리를 읽을 수 있다). 모든 프리셋이 왕복한다.
  (tests/FlexDir.Shell.Tests/Settings/JsonSettingsStoreTests.cs:118-154)
- 함정: 설정 항목을 늘릴 때 저장 레코드·저장·읽기 셋을 함께 고쳐야 한다. 하나라도 빠지면 화면에서는 골라지는데 저장도 복원도 되지 않는다.
  (src/FlexDir.Shell/Settings/JsonSettingsStore.cs:183-190)

### 19.4 `favorites.json`

(src/FlexDir.Shell/Favorites/JsonFavoriteStore.cs)

**스키마**:

| 필드 | JSON 타입 | 의미 |
|---|---|---|
| `favorites` | array \| null | 즐겨찾기 목록. 순서가 화면 순서다 |
| `favorites[].path` | string \| null | 위치 표시 경로 |
| `favorites[].label` | string \| null | 라벨 |

**예시**:

```json
{
  "favorites": [
    {
      "path": "C:\\work",
      "label": "\uC791\uC5C5"
    },
    {
      "path": "\\\\10.10.10.23\\home",
      "label": "NAS"
    }
  ]
}
```

(라벨 `작업` 이 `\uC791\uC5C5` 로 나가는 것은 직렬화기 기본 이스케이프다 — 읽는 쪽은 원문 한글과 `\u` 이스케이프를 모두 받아야 한다.)

- 저장: 받은 목록 순서대로 (`path` = 표시 경로, `label` = 라벨 그대로). 저장할 때 목록을 복사해 찍는다. 두 번 저장하면 목록 전체가 대체된다.
  (src/FlexDir.Shell/Favorites/JsonFavoriteStore.cs:85-112, tests/FlexDir.Shell.Tests/Favorites/JsonFavoriteStoreTests.cs:127-136)
- 읽기: (src/FlexDir.Shell/Favorites/JsonFavoriteStore.cs:114-138)
  - `favorites` 가 없거나 비면 빈 목록.
  - 항목마다 `path` 가 위치로 파싱되지 않으면 **그 항목만** 건너뛴다. 예: [`{"path":"??","label":"깨진 것"}`, `{"path":"C:\\work","label":"작업"}`] → [`작업`].
  - `label` 이 없거나 빈 문자열·공백뿐이면 **폴더 이름**(위치의 마지막 구성요소)으로 대신한다. 예: `{"path":"C:\\work"}` → 라벨 `work`.
  - 저장한 `C:\work`·`작업`, `\\10.10.10.23\home`·`NAS` 는 순서 그대로 왕복한다.
  (tests/FlexDir.Shell.Tests/Favorites/JsonFavoriteStoreTests.cs:45-125)
- 깨진 파일(JSON 해석 실패): `favorites.json.bak` 으로 덮어쓰며 옮기고 빈 목록. 옮기기 실패는 무시. 즐겨찾기는 파일시스템 어디에도 없어 되찾을
  곳이 없으므로 원본을 남긴다. (tests/FlexDir.Shell.Tests/Favorites/JsonFavoriteStoreTests.cs:85-96)
- 잠김·권한 오류: 파일을 건드리지 않고 빈 목록. 취소된 토큰으로 저장 → 취소 예외.
- 버전 필드 없음.

### 19.5 `view-state.json`

(src/FlexDir.Shell/ViewState/JsonViewStateStore.cs)

**성격**: 캐시다. 읽지 못하면 기본값으로 가고 예외를 밖으로 내지 않는다. 깨진 파일을 `.bak` 으로 옮기지 않는다. (src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:10-18)

**최상위 스키마**:

| 필드 | JSON 타입 | 의미 |
|---|---|---|
| `global` | object \| null | 전역 상태(창·분할·트리·페인) |
| `folders` | object(string → 폴더 기록) \| null | 폴더별 뷰 상태. 키는 아래 "폴더 키" |

**폴더 키**: 위치의 **내부 표현**(`\\?\` 접두사 포함)을 **대문자로 바꾼 것**(.NET `ToUpperInvariant`). 표시형이 아니다.
- 예: `C:\Temp\Docs` → `\\?\C:\TEMP\DOCS` (JSON 안에서는 `"\\\\?\\C:\\TEMP\\DOCS"`). UNC `\\server\share\dir` → `\\?\UNC\SERVER\SHARE\DIR`.
- 키 비교는 대소문자를 구분하는 서수 비교다 — 대소문자 무시는 키를 만들 때 대문자로 바꿔서 얻는다. 그래서 `C:\Temp\Photos` 로 저장하고
  `c:\temp\photos` 로 읽으면 같은 기록이다. (src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:135-139,83, tests/FlexDir.Core.Tests/ViewState/ViewStateStoreContract.cs:255-264)
- 함정: 대문자 변환은 UTF-16 코드 단위마다의 불변 문화권 단순 대문자 매핑이다(.NET `ToUpperInvariant`). 한 글자가 여러 글자로 바뀌는 완전
  대문자 변환(예: `ß` → `SS`)을 쓰면 기존 파일의 키와 어긋난다(추론 — 아래 불확실한 것).

**폴더 기록** (필드 순서대로 쓴다):

| 필드 | JSON 타입 | 쓰는 값 | 읽을 때 |
|---|---|---|---|
| `mode` | string | `"Details"`, `"List"`, `"Tiles"`, `"LargeIcons"` | 없으면 `Details`. 이름(대소문자 무시)·정수 허용(추론). 모르는 이름이면 **파일 전체** 해석 실패 |
| `sort` | array \| null | 정렬 기준 목록(앞부터 적용) | 없거나 빈 배열이면 이 폴더는 **기억 없음**으로 본다 |
| `sort[].key` | string | `"Name"`, `"Size"`, `"Type"`, `"Modified"` | 위와 같은 열거형 규칙 |
| `sort[].descending` | bool | 내림차순 여부 | 없으면 `false` |
| `groupBy` | string \| null | 그룹 기준(정렬 키와 같은 이름들), 그룹화 안 하면 `null` | 없음 → 그룹화 꺼짐 |
| `collapsed` | array of string \| null | 접힌 그룹 라벨. 하나도 없으면 `null` 로 쓴다 | 없음 → 빈 목록. 읽은 뒤 중복 제거·서수 정렬 |

(src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:72-96,141-153,420-428, src/FlexDir.Core/ViewState/FolderViewState.cs:9-114, src/FlexDir.Core/Sorting/FileItemComparer.cs:8-17)

- 기억 없는 폴더 → `null`(호출자가 기본값 Details·이름 오름차순·그룹 없음을 쓴다). 한 폴더의 기록이 깨져도(빈 정렬) 그 폴더만 기억 없음이고
  나머지 폴더 기록은 산다.
  - 예: `{ "folders": { "\\\\?\\C:\\TEMP\\DOCS": { "mode": "Tiles", "sort": [] } } }` → `C:\Temp\Docs` 는 `null`. (tests/FlexDir.Shell.Tests/ViewState/JsonViewStateStoreTests.cs:101-111)
  - 그룹화 이전 파일: `{ "mode": "Tiles", "sort": [ { "key": "Size", "descending": true } ] }` → Tiles, 크기 내림차순, 그룹 없음, 접힘 없음.
    (tests/FlexDir.Shell.Tests/ViewState/JsonViewStateStoreTests.cs:113-129)

**전역 기록** `global` (필드 순서대로 쓴다):

| 필드 | JSON 타입 | 쓰는 값 | 읽을 때 |
|---|---|---|---|
| `splitterRatio` | number | 왼쪽 열 비율 | **0 < 값 < 1** 이 아니면(없음 = 0 포함, NaN 포함) **전역 상태 전체를 기본값으로** |
| `window` | object \| null | 창 배치 | 없음 → 기억 없음 |
| `window.x`, `window.y`, `window.width`, `window.height` | number | 논리 픽셀 | — |
| `window.maximized` | bool | 최대화 여부 | — |
| `leftFolder`, `rightFolder` | string \| null | **언제나 `null`**(읽기 전용 옛 필드) | 탭 이전 파일의 단수 폴더 |
| `treeVisible` | bool \| null | 트리 보임 | 없음 → `true` |
| `treeWidth` | number \| null | 트리 폭 | 없음 → `220`. 검증하지 않는다(쓰는 쪽이 자른다) |
| `leftColumns`, `rightColumns` | object \| null | **언제나 `null`**(읽기 전용 옛 필드) | 분할 이전 파일의 좌·우 컬럼 폭 |
| `leftTabs`, `rightTabs` | object \| null | **언제나 `null`**(읽기 전용 옛 필드) | 분할 이전 파일의 좌·우 탭 목록 |
| `panes` | array \| null | 페인 목록(접힌 페인 포함). 기억이 없으면 `null` | 아래 규칙 |
| `paneCount` | int \| null | 보이는 페인 수 | 아래 규칙. 1~4 로 **자른다**(9 → 4, 0 → 1) |
| `rowRatio` | number \| null | 가로 스플리터 위 칸 비율 | 없음 → `0.5`. 0 < 값 < 1 이 아니면 전역 전체 기본값 |

(src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:108-133,155-182,373-404, src/FlexDir.Core/ViewState/FolderViewState.cs:251-381)

**페인 기록** `panes[]`:

| 필드 | JSON 타입 | 쓰는 값 | 읽을 때 |
|---|---|---|---|
| `tabs` | object \| null | 탭 목록 | 읽을 수 있는 탭이 없으면 **이 페인은 목록에서 빠진다** |
| `tabs.tabs` | array \| null | 탭들(순서 = 화면 순서) | — |
| `tabs.tabs[].folder` | string | 탭 폴더 표시 경로 | 파싱 안 되면(빈 문자열 포함) **그 탭만** 빠진다 |
| `tabs.tabs[].isPinned` | bool \| null | 고정이면 `true`, 아니면 `null` | 없음 → `false` |
| `tabs.tabs[].title` | string \| null | 사용자가 바꾼 제목, 없으면 `null`(폴더 이름 사용) | — |
| `tabs.activeIndex` | int \| null | 활성 탭 번호(언제나 정수로 쓴다) | 없음 → 0. 아래 규칙 |
| `columns` | object \| null | Details 컬럼 폭. **기본 폭과 같으면 `null`** | 없음 → 기본 폭 |
| `columns.name`, `columns.size`, `columns.type`, `columns.modified` | number | 픽셀 폭. 기본 320, 90, 120, 140 | 검증하지 않는다 |

(src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:234-241,309-371,406-418, src/FlexDir.Core/ViewState/FolderViewState.cs:129-219)

**예시** (2분할, 첫 페인 탭 2개·컬럼 폭 변경, 둘째 페인 기본, 폴더 기록 하나):

```json
{
  "global": {
    "splitterRatio": 0.5,
    "window": {
      "x": 100,
      "y": 80,
      "width": 1280,
      "height": 800,
      "maximized": false
    },
    "leftFolder": null,
    "rightFolder": null,
    "treeVisible": true,
    "treeWidth": 220,
    "leftColumns": null,
    "rightColumns": null,
    "leftTabs": null,
    "rightTabs": null,
    "panes": [
      {
        "tabs": {
          "tabs": [
            {
              "folder": "C:\\work",
              "isPinned": true,
              "title": "\uC77C\uAC10"
            },
            {
              "folder": "D:\\",
              "isPinned": null,
              "title": null
            }
          ],
          "activeIndex": 1
        },
        "columns": {
          "name": 400,
          "size": 70,
          "type": 200,
          "modified": 180
        }
      },
      {
        "tabs": {
          "tabs": [
            {
              "folder": "\\\\10.10.10.23\\home",
              "isPinned": null,
              "title": null
            }
          ],
          "activeIndex": 0
        },
        "columns": null
      }
    ],
    "paneCount": 2,
    "rowRatio": 0.5
  },
  "folders": {
    "\\\\?\\C:\\WORK": {
      "mode": "Details",
      "sort": [
        {
          "key": "Name",
          "descending": false
        }
      ],
      "groupBy": "Type",
      "collapsed": [
        "PNG"
      ]
    }
  }
}
```

(`null` 필드는 생략하지 않고 `null` 로 쓰인다 — 직렬화기 기본 설정에서 추론. 읽는 쪽은 생략과 `null` 을 같게 다뤄야 한다.)

**전역 상태 읽기 규칙**: (src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:98-106,155-352)

1. `global` 이 없거나 `null` → 기본값(비율 0.5, 창 없음, 페인 기억 없음, 보이는 페인 1, 행 비율 0.5, 트리 보임, 트리 폭 220).
   전역 상태 읽기는 `null` 을 내지 않는다.
2. 페인 목록:
   - `panes` 가 있으면(새 형식) — 옛 좌·우 필드는 **무시한다**(남아 있다면 낡은 값이다):
     - 각 페인 기록을 읽고 읽을 수 없는 페인은 빼고 나머지를 산다.
     - 하나도 읽지 못했으면(빈 배열 포함) 페인 기억 없음(`null`), 보이는 수 = `paneCount ?? 1`.
     - 아니면 그 목록, 보이는 수 = `paneCount ?? 읽은 페인 수`.
   - `panes` 가 없으면(옛 형식): 왼쪽 = 탭 목록(`leftTabs`, 없으면 `leftFolder`), 오른쪽 = (`rightTabs`, 없으면 `rightFolder`).
     - 둘 다 없음 → 페인 기억 없음, 보이는 수 = `paneCount ?? 1`.
     - 아니면 있는 쪽만 [왼쪽, 오른쪽] 순서로 담고(컬럼 = `leftColumns`/`rightColumns`, 없으면 기본 폭), 보이는 수 = `paneCount ?? 2`.
       옛 파일은 언제나 2분할이었으므로 한쪽만 읽혀도 2 다(모자란 자리는 호출자가 활성 페인을 복제해 채운다).
3. 탭 목록 하나 읽기(`tabs` 객체와 옛 단수 폴더):
   - `tabs.tabs` 가 없으면 옛 단수 폴더 하나를 "탭 1개(고정 아님, 제목 없음), 활성 0"으로 읽는다. 그것도 없거나 파싱 안 되면 없음.
   - 있으면 탭을 순서대로 읽고 폴더가 파싱 안 되는 탭은 뺀다. 활성 탭은 **번호가 아니라 그 탭 자체**로 따라간다: 원래 `activeIndex` 위치의
     탭이 살아남았으면 빠진 탭을 뺀 뒤의 새 번호, 그 탭이 빠졌으면 0.
   - 읽은 탭이 0개면 없음(탭 0개짜리 목록을 내면 복원이 그것을 기억으로 받아 시작 폴더 규칙을 지나지 못한다).
   - 활성 번호가 범위 밖이면 가장 가까운 자리로 자른다(음수 → 0, 너무 크면 마지막).
4. 비율 검증 실패(`splitterRatio`·`rowRatio` 가 (0,1) 밖) → 페인·창·트리까지 **전역 상태 전체가 기본값**이다. 보이는 페인 수 범위 밖은 자르기만
   하고 나머지를 살린다.

**전역 상태 테스트 고정값** (tests/FlexDir.Shell.Tests/ViewState/JsonViewStateStoreTests.cs:131-409):

| 파일 `global` 내용 | 결과 |
|---|---|
| `{ "splitterRatio": 0.4, "leftFolder": "C:\\Temp" }` | 비율 0.4, 페인 있음(1개), 보이는 수 2, 트리 보임, 트리 폭 220 |
| `{ "splitterRatio": 0.4, "leftFolder": "C:\\Temp", "rightFolder": "D:\\" }` | 페인 2개: [`C:\Temp` 탭 1개(고정 아님·제목 없음·활성 0)], [`D:\` 탭 1개] |
| `leftTabs` [`C:\Left`] + `rightTabs` [`D:\Right`] | 보이는 수 2, 페인 2개 순서대로 |
| 위 + `leftColumns {400,70,200,180}` + `rightColumns {200,60,90,100}` | 각 페인에 그 컬럼 폭 |
| `{ "splitterRatio": 0.4 }` | 보이는 수 1, 페인 `null` |
| `paneCount: 1`, `panes` 2개(`C:\Shown`, `C:\Folded`) | 보이는 수 1, 페인 2개(접힌 페인 유지) |
| `paneCount: 9`, `panes` 1개(`C:\Kept`) | 보이는 수 4, `C:\Kept` 유지 |
| `rowRatio: -3` | 전역 전체 기본값 |
| `splitterRatio: -3` | 전역 전체 기본값 |
| `leftFolder: "C:\\Old"` + `leftTabs` [`C:\New`] | `C:\New` 하나 (탭 목록이 이긴다) |
| `leftTabs` [`C:\Old`] + `panes` [[`C:\New`]] | 페인 1개 `C:\New` (페인 목록이 이긴다) |
| `leftTabs` [`""`, `C:\Good`], `activeIndex: 1` | 탭 `C:\Good` 하나, 활성 0 |
| `paneCount: 2`, `panes` [[`""`], [`C:\Good`]] | 페인 1개 `C:\Good`, 보이는 수 2 |
| `leftTabs` [`""`] 만 | 페인 `null` |

**폴더·전역 쓰기**: (src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:72-133,273-294,354-371)
- 저장은 쓰기 잠금 안에서 **파일을 새로 읽고 → 해당 부분만 바꾸고 → 전체를 임시 파일에 쓰고 → 교체**한다(읽고-고치고-쓰기라 겹치면 한쪽 변경이
  사라지므로 잠근다). 프로세스 안에서 이 파일의 저장소 인스턴스는 하나다(모든 페인이 공유). (src/FlexDir.Host/Composition/AppComposition.cs:115)
- 폴더 저장: `folders[키]` 를 새 기록으로 바꾼다. 다른 폴더 기록은 그대로 둔다.
- 전역 저장: `global` 전체를 새로 쓴다. 옛 좌·우 필드 여섯 개는 언제나 `null`. `panes` 는 상태가 기억 없음이면 `null`(빈 배열이 아님 —
  둘은 다른 사건이다), 탭의 `isPinned` 는 고정일 때만 `true`, 컬럼은 기본 폭이면 `null`.
- 매 읽기(`TryLoad`·`LoadGlobal`)마다 파일 전체를 다시 읽는다(메모리 캐시 없음).
- 함정: 깨진 파일(JSON 해석 실패 — 문법 오류뿐 아니라 모르는 열거형 이름·잘못된 타입 하나도 포함)은 빈 문서로 읽힌다. 그 뒤 첫 저장이 빈 문서에
  변경 하나만 얹어 덮어쓰므로 **다른 모든 폴더 기억과 전역 상태가 사라진다**. 테스트는 "깨진 파일 뒤에도 저장이 된다"를 고정한다.
  (src/FlexDir.Shell/ViewState/JsonViewStateStore.cs:243-271, tests/FlexDir.Shell.Tests/ViewState/JsonViewStateStoreTests.cs:81-99,411-423)
- 왕복 계약: 폴더 상태(모드·정렬·그룹·접힘), 전역(비율·창·페인별 컬럼·분할 수·행 비율·접힌 페인·트리 보임/폭·페인마다 모든 탭의 순서·활성·고정·제목)이
  새 인스턴스에서 그대로 읽힌다. 열거형은 이름으로 쓰인다(`LargeIcons`, `Modified` 가 파일에 나타남). (tests/FlexDir.Core.Tests/ViewState/ViewStateStoreContract.cs, tests/FlexDir.Shell.Tests/ViewState/JsonViewStateStoreTests.cs:46-79,437-452)
- 저장 후 상태 폴더에는 `view-state.json` 하나만 남는다. 폴더가 없으면 저장할 때 만든다.
- 취소된 토큰 → 읽기·쓰기 모두 취소 예외.

### 19.6 `usage.log`

(src/FlexDir.Shell/Usage/FileUsageLog.cs)

- **파일 모양이 계약이다**(읽는 것이 사람·스크립트다): 한 줄에 하루, 줄 앞 10자가 `yyyy-MM-dd`. JSON 이 아니다.
- 줄 형식: `yyyy-MM-ddTHH:mm:sszzz`(불변 문화권) + 줄바꿈(`Environment.NewLine` = CRLF). 시각은 넘겨받은 시각과 그 오프셋 그대로다.
  - 예: 2026-08-05 09:00 +09:00 → `2026-08-05T09:00:00+09:00`. (tests/FlexDir.Shell.Tests/Usage/FileUsageLogTests.cs:44-52)
- 기록(`Record(시각)`): (src/FlexDir.Shell/Usage/FileUsageLog.cs:50-79)
  1. 인스턴스 잠금(실행과 활성화가 겹칠 수 있다). 대기는 취소 가능 — 취소된 토큰이면 취소 예외.
  2. 날짜 = 넘겨받은 시각의 **그 오프셋 기준 달력 날짜**.
  3. 이 인스턴스가 처음 기록하는 것이면 파일에서 마지막 날을 읽는다: 파일이 없으면 없음; 길이 10 이상인 **마지막 줄**의 앞 10자를
     `yyyy-MM-dd` 로 해석, 실패면 없음. 읽기 오류도 없음. (src/FlexDir.Shell/Usage/FileUsageLog.cs:81-110)
  4. 마지막 날 = 오늘이면 아무것도 쓰지 않는다(하루 한 줄).
  5. 아니면 폴더를 만들고 한 줄 덧붙인다. 쓰기 오류는 **삼킨다**(취소만 예외). 그리고 오늘을 마지막 날로 기억한다(쓰기가 실패했어도).
- 테스트 고정값: (tests/FlexDir.Shell.Tests/Usage/FileUsageLogTests.cs)
  - 같은 날 09시·21시 → 한 줄. 새 인스턴스로 같은 날 다시 → 한 줄(재부팅해도 파일을 읽어 판정).
  - 5일, 6일 → 두 줄 `2026-08-05…`, `2026-08-06…`.
  - 파일 내용 `쓰레기\n` 뒤에 기록 → [`쓰레기`, `2026-08-05T09:00:00+09:00`].
  - 상태 폴더 자리에 파일이 있어 폴더를 못 만들어도 예외 없음.
  - 디렉터리 인자 `null` → 인자 오류(null), 공백 → 인자 오류.
- 호출 시점(앱 실행·활성화)은 Host 소관이다. (src/FlexDir.Host/Program.cs:118-122)

---

## 불확실한 것

코드에서 읽었지만 실행하지 않았거나, 동작이 코드만으로 정해지지 않는 곳이다.

1. **JSON 출력의 세부 바이트**: `System.Text.Json` 기본 설정에서 추론했다(실행하지 않음).
   - `null` 필드를 생략하지 않고 `null` 로 쓴다고 보았다(무시 조건 기본값). 주석은 "기본값은 아예 쓰지 않는다"고 적었지만, 코드가 하는 일은
     `null` 을 넣는 것까지다.
   - 기본 인코더가 한글 등 비ASCII 문자와 `"`, `'`, `<`, `>`, `&`, `+` 를 `\uXXXX` 로 이스케이프한다고 보았다.
   - 들여쓰기 줄바꿈이 CRLF(.NET 9 `Environment.NewLine` 기본)라고 보았다. 테스트는 `\n` 포함만 확인한다.
   - 읽을 때 필드 이름 대소문자를 구분한다고 보았다(`PropertyNameCaseInsensitive` 기본 false). `"Theme"` 처럼 대문자로 시작하면 무시될 수 있다.
   - 주석(`//`)·후행 쉼표는 기본적으로 해석 실패다 — 설정·즐겨찾기는 `.bak` 격리, 뷰 상태는 기억 전체 소실로 이어진다.
2. **설정 열거형의 숫자 문자열**: `startMode`·`theme` 은 정의된 값인지 확인하지 않는다. `"theme": "99"` 는 정의 밖 값으로 받아지고, 다크 판정에서는
   System 과 같게 동작한다(Core 의 분기 기본값). `"startMode": "1"` 은 Fixed 로 읽힌다. 의도된 동작인지 코드만으로는 알 수 없다.
   또 `startMode` 에 JSON 숫자(`1`, 따옴표 없음)나 `showHiddenItems` 에 문자열이 오면 타입 불일치로 **파일 전체가 깨진 것**으로 처리되어 `.bak` 으로 간다.
3. **뷰 상태 열거형 읽기**: `JsonStringEnumConverter` 기본값이 정수 값과 대소문자 무시 이름을 받아들인다고 보았다. 모르는 이름이 하나라도 있으면
   파일 전체가 빈 문서가 된다.
4. **폴더 키의 대문자 변환**: .NET `ToUpperInvariant` 는 UTF-16 코드 단위별 단순 매핑이다. 다른 대문자 규칙을 쓰면 비ASCII 이름이 든 기존 키와
   어긋날 수 있다. 어떤 문자에서 차이가 나는지는 확인하지 않았다.
5. **STA 워커의 대기 중 메시지 처리**: 큐에서 다음 작업을 기다리는 동안 .NET 런타임이 STA 스레드에서 COM 호출·일부 메시지를 펌프하는지(관리 대기의
   STA 동작)는 코드에 드러나지 않는 런타임 성질이다. 워커 위에서 만들어진 STA COM 객체(예: 컨텍스트 메뉴의 shell 동사가 내부적으로 쓰는 것)가 다른
   스레드의 호출을 받는 경우 이것이 동작을 가른다. 또 .NET 이 STA 스레드를 `CoInitializeEx` 로 여는지 `OleInitialize` 로 여는지도 코드에 없다 —
   컨텍스트 메뉴의 "복사"·"잘라내기" 같은 shell 동사가 OLE 클립보드를 쓸 때 영향이 있을 수 있다.
6. **`OpenClipboard(NULL)`**: 소유 창 없이 연다. Win32 문서는 NULL 소유자로 연 뒤 `EmptyClipboard` 하면 `SetClipboardData` 가 실패할 수 있다고
   적는다. 실물 확인은 사람이 프로브로 했다는 주석만 있다(테스트는 가짜 클립보드).
7. **클립보드 부분 쓰기**: `CF_HDROP` 은 실었는데 두 번째 형식(`Preferred DropEffect`) 쓰기가 실패하면 그대로 멈춘다. 그때 클립보드에는 경로만
   남아 잘라내기가 복사로 붙여넣어진다(코드에서 추론).
8. **클립보드 읽기 경합**: 두 형식을 따로 열고 닫아 읽으므로 그 사이에 다른 앱이 클립보드를 바꾸면 경로와 효과가 서로 다른 내용에서 올 수 있다.
9. **컨텍스트 메뉴 좌표 단위**: 화면 좌표(정수)를 그대로 `TrackPopupMenuEx`·`ptInvoke` 에 준다. 물리 픽셀인지 DPI 보정 좌표인지는 호출자(App)와
   프로세스 DPI 인식 설정에 달렸고 이 계층에서는 정해지지 않는다.
10. **소유 창 공급자**: 컨텍스트 메뉴는 STA 워커에서, 파일 조작도 STA 워커에서 소유 창 공급자를 부른다. 창이 숨겨졌거나 아직 없을 때 무엇을 내는지는
    Host 의 `OwnerWindow` 소관이다. 항목 실행은 `hwnd` 를 NULL 로 준다(소유 창을 쓰지 않는다).
11. **파일 조작 취소 후 새 폴더 결과**: 사용자가 shell 대화상자에서 새 폴더 만들기를 취소하면(취소 HRESULT) 실제로 만들어지지 않았는데도 요청한
    `부모\이름` 위치를 돌려준다(코드 흐름에서 추론).
12. **`SetOwnerWindow(0)`**: 소유 창이 0 일 때 이 호출이 실패해도 무시한다. shell 이 0 소유자를 어떻게 다루는지는 확인하지 않았다.
13. **열거 중 이상한 이름**: 항목 이름이 하위 이름 규칙(예: `:`·`*`·`?` 포함 — SMB 서버가 낼 수 있음)을 어기면 위치 생성이 인자 오류를 던지고,
    그것이 Unknown 오류로 바뀌어 **열거 전체가 실패**한다(코드에서 추론). 공유 이름도 같다.
14. **소비자가 취소 없이 열거를 중단할 때**: 소비자가 토큰을 취소하지 않고 스트림만 놓으면, 채널이 512개로 찬 상태에서 생산자가 쓰기 대기에 묶여
    디렉터리 핸들을 쥔 채 남을 수 있다(코드에서 추론). 호출자는 폴더를 떠날 때 토큰을 취소한다고 보았다.
15. **감시 오류 뒤의 감시**: Error(버퍼 넘침·감시 대상 삭제·네트워크 끊김)를 Overflow 로 올린 뒤 스트림은 끝나지 않고 계속 기다린다. `FileSystemWatcher`
    가 오류 뒤 다시 이벤트를 내는지, 감시가 사실상 죽었는지는 경우마다 다르다. 재시작·백오프는 Core 의 `WatchBackoff` 소관이다. 이름변경의 한쪽 이름만
    오는 경우(폴더 밖으로 이동 등)의 .NET 처리도 확인하지 않았다 — 코드는 `null` 이름을 빈 문자열로 싣는다.
16. **경로 길이**: 열거·단건 조회·감시는 `\\?\` 없는 `DisplayPath` 로 .NET 파일 API 를 부른다. .NET 은 긴 경로를 내부에서 처리하지만, 같은 경로를
    Win32 API 에 직접 넘기면 260자 제한에 걸릴 수 있다. 긴 경로에서의 실제 동작은 확인하지 않았다.
17. **관문 안의 항목 아이콘**: 항목 아이콘은 실제 항목을 보는 `SHGetFileInfoW` 를 관문 잠금 안에서 부른다. 네트워크 항목에서 초 단위로 막히면 그동안
    유형 이름·형식 아이콘 조회도 모두 기다린다(코드에서 추론).
18. **유형 이름 캐시의 동시 첫 요청**: 같은 확장자의 첫 요청 둘이 캐시가 채워지기 전에 들어오면 조회가 두 번 나갈 수 있다(워커가 하나라 순서대로
    돌지만, 실행 직전에 캐시를 다시 보지 않는다).
19. **.NET 이 대신 해 주는 것들**: 아래는 .NET 라이브러리 내부 동작으로 추론한 것이고 이 저장소 코드에는 없다 — `Environment.GetFolderPath` 가
    `SHGetKnownFolderPath(FOLDERID_Profile {5E6C858F-0E22-4760-9AFE-EA3317B67173} / FOLDERID_Desktop {B4BFCC3A-DB2C-424C-B029-7FE99A87C641} /
    FOLDERID_Documents {FDD39AD0-238F-46AF-ADB4-6C85480369C7} / FOLDERID_Pictures {33E28130-4E1E-4676-835A-98395C3BC3BB}, 플래그 0)` 을 쓰는 것,
    `Registry.GetValue` 가 `REG_EXPAND_SZ` 를 환경 변수 확장해 돌려주는 것(App Paths 값이 `%…%` 를 담을 때 영향), 64비트 프로세스의 HKLM 읽기가
    `WOW6432Node` 를 보지 않는 것, `Process.Start`(shell 실행 끔)가 `CreateProcessW` 에 파일 이름을 따옴표로 감싼 명령줄을 넘기고 콘솔 프로그램에
    새 콘솔 창을 여는 것, `DriveInfo` 의 준비 여부 판정 방식, `Path.GetPathRoot("\\server")` 의 결과(서버 위치에서 여유 공간이 `null` 이 되는지).
20. **네트워크 위치의 예외 범위**: 바로가기 해석은 COM 오류만 삼킨다. 그 밖의 예외가 나면 목록 전체가 실패한다(코드에서 추론).
21. **Velopack 의 내부 동작**: 확인·받기·적용이 어느 경로에 무엇을 쓰는지, `IsDowngrade` 판정 기준, 적용 시 재시작 인자는 Velopack 1.2.0 의 성질이라
    이 저장소 코드에는 없다.
