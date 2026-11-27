# 작업공간·탭·폴더 트리·설정·알림 동작 명세

창 전체에 하나뿐인 것들의 동작이다: 분할과 활성 페인, 페인 사이 명령, 시작 복원과 종료 저장, 탭, 폴더 트리와 즐겨찾기, 설정 화면, 테마, 업데이트 알림, 충돌 알림. 페인 하나의 내부 동작(열거·선택·정렬·파일 조작·주소줄·상태표시줄 문구)은 다른 명세가 다루고, 여기서는 작업공간이 페인에 **무엇을 시키는지**만 적는다. 알려진 폴더 메뉴와 외부 도구 버튼은 페인 툴바에 있지만 이 명세가 다룬다.

용어:
- **페인**: 화면의 칸 하나. 탭 목록 하나를 가진다.
- **탭**: 페인 안의 폴더 보기 하나. 탭마다 히스토리·선택·목록을 따로 가진다.
- **활성 페인 / 활성 탭**: 키보드 조작이 향하는 곳. 활성 페인은 항상 정확히 하나이고 화면에 보이는 페인 중 하나다.
- **다른 페인**: 페인 간 복사·이동·보내기의 대상. 아래 §2.3 규칙으로 정한다.
- **접힌 페인**: 분할 수를 줄여 화면에서 빠졌지만 살아 있는 페인.
- **대기 폴더(PendingLocation)**: 탭이 들고만 있고 아직 열지(열거하지) 않은 폴더.

출처 표기의 경로는 저장소 루트 기준이다.

---

## 1. 분할 (1~4 페인)

### 1.1 분할 수와 프리셋 배치

- 분할 수는 1~4. 앱 첫 실행(기억 없음)은 **1분할**이다 (src/FlexDir.Core/ViewState/FolderViewState.cs:268, :280 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:163-168).
- 배치는 분할 수 하나로 정해지는 프리셋이다. 페인 번호(슬롯 0~3)가 칸에 앉는 자리:

```
1분할        2분할        3분할        4분할
┌───────┐   ┌──┬──┐     ┌──┬──┐     ┌──┬──┐
│       │   │  │  │     │  │ 1│     │ 0│ 1│
│   0   │   │ 0│ 1│     │ 0├──┤     ├──┼──┤
│       │   │  │  │     │  │ 2│     │ 3│ 2│
└───────┘   └──┴──┘     └──┴──┘     └──┴──┘
```
(src/FlexDir.App/Views/SplitLayout.cs:82-121)

- 격자는 열 3개(왼쪽 `*` · 스플리터 6px · 오른쪽 `*`)와 행 3개(위 `*` · 스플리터 6px · 아래 `*`)로 고정이고, 분할 수가 바뀌면 각 페인이 차지하는 칸만 바뀐다. 열 최소 폭 320, 행 최소 높이 120 (src/FlexDir.App/Views/MainWindow.xaml:2498-2509).
- 칸 표 (행, 행 범위, 열, 열 범위). `없음` 은 그 분할에서 보이지 않는다 (src/FlexDir.App/Views/SplitLayout.cs:91-122):

| 요소 | 1분할 | 2분할 | 3분할 | 4분할 |
|---|---|---|---|---|
| 페인 0 | (0,3,0,3) | (0,3,0,1) | (0,3,0,1) | (0,1,0,1) |
| 페인 1 | 없음 | (0,3,2,1) | (0,1,2,1) | (0,1,2,1) |
| 페인 2 | 없음 | 없음 | (2,1,2,1) | (2,1,2,1) |
| 페인 3 | 없음 | 없음 | 없음 | (2,1,0,1) |
| 세로 스플리터(열) | 없음 | (0,3,1,1) | (0,3,1,1) | (0,3,1,1) |
| 가로 스플리터(행) | 없음 | 없음 | (1,1,2,1) 오른쪽 열만 | (1,1,0,3) 두 열 가로지름 |

- 분할 수 입력이 1 미만이면 1, 4 초과면 4로 본다 (배치 판정도 같다) (src/FlexDir.App/Views/SplitLayout.cs:95).
- 숨는 칸은 페인을 없애지 않고 감추기만 한다. 다시 보이면 스크롤 위치까지 그대로다 (src/FlexDir.App/Views/SplitLayout.cs:158-176).
- 창 기본 크기 1280×800, 최소 900×560 (src/FlexDir.App/Views/MainWindow.xaml:9). 트리 오른쪽 페인 영역 최소 폭 646 (src/FlexDir.App/Views/MainWindow.xaml:2416).

### 1.2 분할 수 바꾸기 (`SetSplit`)

입력 → 결과 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:609-639):

1. 요청 값을 1~4로 자른다. 지금 분할 수와 같으면 아무 일도 하지 않는다.

   | 요청 | 결과 분할 수 |
   |---|---|
   | 0 | 1 |
   | -3 | 1 |
   | 5 | 4 |
   (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:139-151)

2. 페인이 요청 수만큼 없으면 새로 만든다(§1.3).
3. 앞에서부터 요청 수만큼 보이게 하고 나머지는 접는다(§1.4).
4. 활성 페인이 접혔으면 **보이는 페인 중 가장 최근에 활성이었던 페인**으로 활성이 옮겨 간다. 활성 페인이 보이면 그대로다 (늘리기는 활성 페인을 바꾸지 않는다) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:631-634, :1110-1121 · tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:115-125, :218-233).
5. '다른 페인'이 다시 계산된다 (활성 페인이 같아도 바뀔 수 있다).

### 1.3 새 페인 만들기 (늘릴 때 처음 생기는 자리)

- 이미 있는 페인(접혀 있던 것 포함)은 새로 만들지 않는다. 한 번도 없던 슬롯만 만든다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:969-997).
- 새 페인은 탭 하나로 시작하고, **활성 페인을 복제**한다: 숨김 정책, 터미널 선택, 그리고 활성 탭의 폴더(`현재 폴더`가 있으면 그것, 없으면 활성 탭의 대기 폴더)를 새 페인 탭의 대기 폴더로 싣는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:977-982 · tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:100-113).
- 컬럼 폭은 복제하지 않는다 — 새 페인은 기본 폭(이름 320 · 크기 90 · 유형 120 · 수정한 날짜 140)이다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:53 · src/FlexDir.Core/ViewState/FolderViewState.cs:131). (코드에서 추론, 재현 안 함)
- 시작 폴더 설정은 새 페인에 적용하지 않는다. 복제만 한다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:981).
- 대기 폴더는 페인이 화면에 서는 순간(§1.4 펴기) 열린다.

### 1.4 접기와 펴기

- **줄이기는 닫기가 아니라 접기다.** 접힌 페인은 탭·히스토리·선택·스크롤을 그대로 들고 살아 있고, 다시 펴면 그 폴더로 돌아온다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:155-189).
- 순서: 목록을 바꾸기 **전에** 접힐 페인과 펴질 페인을 정한 뒤, 접기(감시 해제)를 먼저 걸고 펴기를 건다. 둘 다 끝나기를 함께 기다린다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1007-1024).
- 접기: 그 페인에서 진행 중인 탭 전환의 '여는' 쪽을 취소하고, 활성 탭의 폴더 감시를 놓는다. 접기가 끝났다는 것은 감시 루프가 **실제로 끝났다**는 뜻이다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:645-654 · tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:191-216).
- 펴기: 활성 탭에 대기 폴더가 있으면 대기 폴더를 지우고 히스토리에 남기며 연다. 없으면 새로 고침 한 번을 돌린다(감시가 다시 걸린다). 아무 곳도 연 적 없는 탭이면 새로 고침은 아무 일도 하지 않는다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:664-673, :929-945).

### 1.5 페인 닫기 (`ClosePane`)

- 1분할에서는 아무 일도 하지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:660-663).
- 대상: 지목한 페인, 지목이 없으면 활성 페인. 대상이 보이는 페인이 아니면 아무 일도 하지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:665-671).
- 프리셋에서 접히는 것은 항상 맨 뒤 슬롯이므로, 대상이 맨 뒤가 아니면 **대상과 맨 뒤 페인의 자리를 맞바꾼 뒤** 분할 수를 하나 줄인다. 화면 결과: 지목한 페인이 사라지고, 원래 맨 뒤에 있던 페인이 지목한 페인의 칸으로 옮겨 온다. 저장 순서도 같이 바뀐다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:675-683 · tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:247-275).
- 닫힌 페인도 접힌 페인으로 남는다. 다시 늘리면 맨 뒤 슬롯에 그 페인이 돌아온다.

### 1.6 분할 진입점과 문자열

| 진입점 | 동작 | 보임 조건 | 출처 |
|---|---|---|---|
| 타이틀바 메뉴 버튼 (글리프 U+E8A9, 툴팁·이름 `분할`) | 항목 `1분할` `2분할` `3분할` `4분할`. 지금 분할 수에 체크 표시. 고르면 그 수로 `SetSplit` | 항상 | src/FlexDir.App/Views/MainWindow.xaml:2372-2377, :643-655 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1057-1063 |
| 탭 우클릭 `여기서 분할` | 분할 수 +1 (4면 무시) | 분할 수 < 4 일 때만 보임 | src/FlexDir.App/Views/MainWindow.xaml:1808-1810 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:287, :645-646 |
| 탭 우클릭 `이 페인 닫기` | 우클릭한 탭이 속한 페인을 닫는다 (§1.5) | 분할 수 > 1 일 때만 보임 | src/FlexDir.App/Views/MainWindow.xaml:1814-1817 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:284 |

- 분할 메뉴 항목: 글꼴 `Segoe UI Variable Text, Segoe UI` 12, 최소 폭 120 (src/FlexDir.App/Views/MainWindow.xaml:643-655).
- 분할에는 **키보드 단축키가 없다** (src/FlexDir.App/Views/MainWindow.xaml:2367-2368).
- 메뉴 체크 상태는 분할 수가 바뀔 때마다 새로 만든다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:354-371).

### 1.7 비율 (스플리터)

- 두 값을 저장한다. `SplitterRatio` = 왼쪽 열이 차지하는 비율, `RowRatio` = 위 행이 차지하는 비율. 행 비율은 격자 전체에 하나다 — 4분할에서는 두 열이 같이 쓰고, 3분할에서는 오른쪽 열에만 쓰인다. 기본 0.5·0.5 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:110-111, :364-380 · src/FlexDir.Core/ViewState/FolderViewState.cs:238-241, :280).
- 값은 0.15~0.85 로 자른다. 예외를 던지지 않는다. NaN 은 0.15 가 된다. 자른 뒤 값이 같으면 변경 알림을 내지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:57-59, :1262-1265):

  | 넣은 값 | 결과 |
  |---|---|
  | 0.01 | 0.15 |
  | 0.0 | 0.15 |
  | -3.0 | 0.15 |
  | 0.15 | 0.15 |
  | 0.5 | 0.5 |
  | 0.85 | 0.85 |
  | 0.99 | 0.85 |
  | 12.0 | 0.85 |
  | NaN | 0.15–0.85 안 (코드상 0.15) |
  (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:293-335) — 0.99 다음 12.0 을 넣으면 알림은 한 번뿐이다.

- 화면 반영: 비율 r 이면 앞 칸 `r*`, 뒤 칸 `(1-r)*` 의 비례 폭 (src/FlexDir.App/Views/SplitterSync.cs:107-108).
- 끌기가 **끝났을 때만** 실측 폭(높이)으로 비율을 다시 잰다: `앞/(앞+뒤)`. 결과가 유한수가 아니면 0.5 (src/FlexDir.App/Views/SplitterSync.cs:71-76, :118-141).
- 함정: 끌기 종료 이벤트는 페인 안 스크롤바 썸에서도 같은 경로로 올라온다. **끌린 것이 스플리터일 때만**, 그리고 그 스플리터의 방향(열/행)에 맞는 비율만 갱신해야 한다. 스크롤바 썸이나 방향이 정해지지 않은 스플리터의 끌기를 비율로 읽으면, 열 최소 폭에 막힌 실측값이 저장 파일까지 간다 (src/FlexDir.App/Views/SplitterSync.cs:78-97).
- 스플리터: 배경 투명, 마우스를 올리거나 끄는 동안 강조색 (src/FlexDir.App/Views/MainWindow.xaml:2567-2574, :2470-2484).

---

## 2. 활성 페인과 '다른 페인'

### 2.1 활성 페인 바꾸기

| 행동 | 결과 | 출처 |
|---|---|---|
| 보이는 페인을 지정해 활성화 | 그 페인이 활성. 접힌 페인·없는 페인 지정은 무시 | src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:690-697 |
| 이미 활성인 페인 지정 | 아무 변경·알림 없음 | tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:128-138 |
| 비활성 페인 목록의 항목 클릭 | 그 항목 선택과 페인 활성화가 한 동작 | src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1080 · tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:904-917 |
| 탭 줄의 탭 클릭 | 그 페인 활성화가 **먼저**, 그다음 탭 전환 | src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:843-854 · tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:1266-1310 |
| 이미 보이는 탭을 클릭 | 전환은 없어도 그 페인은 활성 | tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:1298-1310 |
| 탭 줄 `+` 또는 빈 곳 더블클릭 | 그 페인 활성화 후 새 탭 | src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:860-866 |
| 닫은 탭 되살리기 | 되살린 탭의 페인이 활성 | §6.10 |
| 마우스 뒤로/앞으로 버튼 | 누른 자리의 페인이 활성 | §2.5 |

- 활성 전환은 **어느 페인의 선택도 건드리지 않는다.** 비활성 페인의 선택은 그대로 남고 표시만 비활성 색으로 바뀐다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:686-689 · tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:140-159).
- 활성 페인 표시: 페인 인스턴스가 활성 페인과 같은지로 가른다(번호가 아니다 — §1.5 의 자리 맞바꿈 때문). 활성 페인은 탭 줄 배경이 `ChromeBgBrush`, 비활성은 `WinBgBrush` (src/FlexDir.App/Views/MainWindow.xaml:2520-2563, :1884-1890).

### 2.2 페인 전환 키

- `Tab` (수식키 없음) 과 `F6`: **화면 순서(슬롯 번호)로 다음 페인**, 끝에서 처음으로 돈다. 최근 사용 순서가 아니다. 1분할이면 아무 일도 하지 않는다 (src/FlexDir.App/Views/MainWindow.xaml:65-66 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:708-717).
- 순서 예: 3분할에서 0 → 1 → 2 → 0 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:324-339). 4분할 화면에서는 슬롯 3 이 왼쪽 아래이므로 좌상 → 우상 → 우하 → 좌하 순서다.

### 2.3 '다른 페인' 규칙 (최근 사용 순서)

- 최근 사용 목록을 유지한다 (끝이 가장 최근). 활성 페인이 될 때마다 그 페인을 끝으로 옮긴다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1099-1103, :311).
- 새로 만든 페인은 목록 **맨 앞**(가장 오래된 자리)에 넣는다. 그래서 한 번도 가 보지 않은 페인들 사이에서는 번호가 작은 쪽이 먼저 '다른 페인'이 된다. 2분할에서 0번이 활성이면 1번이다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:986-991 · tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:127-137).
- '다른 페인' = 목록을 끝에서부터 훑어 **활성 페인이 아니고 지금 보이는** 첫 페인. 없으면(1분할) 없음 — 자기 자신을 내지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:339-355).
- 예: 4분할에서 1 → 2 → 0 순서로 활성화하면 '다른 페인'은 2 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:279-291). 3분할에서 2 → 0 순서로 다닌 뒤 2분할로 줄이면 2가 접혀 건너뛰고 1 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:293-306).
- '다른 탭' = '다른 페인'의 활성 탭 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:358).

### 2.4 페인 간 명령

| 명령 | 키 | 실행 조건 | 동작 | 출처 |
|---|---|---|---|---|
| 다른 페인으로 복사 | `Ctrl+Alt+C` | '다른 탭'이 있고 그 탭의 **현재 폴더**가 있음. 아니면 아무 일도 없음 | 활성 탭의 선택을 그 폴더로 복사하라고 활성 탭에 시킨다 | src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:939-945 · src/FlexDir.App/Views/MainWindow.xaml:67 |
| 다른 페인으로 이동 | `Ctrl+Alt+M` | 같음 | 활성 탭의 선택을 그 폴더로 이동하라고 활성 탭에 시킨다. 양쪽이 같은 폴더일 때의 제자리 이동 거르기는 페인의 몫 | src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:947-957 · src/FlexDir.App/Views/MainWindow.xaml:68 |
| 다른 페인 폴더 열기 | `Ctrl+Alt+O` | 같음 | 활성 탭이 그 폴더로 이동(히스토리에 남아 뒤로가 원래 폴더로 간다). 다른 페인은 움직이지 않는다 | src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:917-928 · tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:466-520 |

- 대상과 출발은 모두 '페인'이 아니라 **페인의 활성 탭**이다. 배경 탭은 대상이 되지 않는다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:280-330).
- '현재 폴더'만 본다 — 대기 폴더만 가진(한 번도 열지 않은) 탭은 '폴더 없음'으로 친다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:925, :942, :954).
- 1분할에서는 복사하지 않는다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:308-320).
- 다른 페인에 아무 폴더도 없으면 열기 명령은 열거를 다시 하지도 않는다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:505-520).

### 2.5 마우스 뒤로/앞으로 버튼

- 키보드(`Alt+←`/`Alt+→`)는 활성 탭으로 간다 (src/FlexDir.App/Views/MainWindow.xaml:55-56).
- 마우스 보조 버튼은 **포인터 아래의 페인**이 움직인다: 그 탭이 속한 보이는 페인을 활성으로 만들고, 그 페인의 **활성 탭**을 뒤로/앞으로 보낸다. 넘어온 것이 배경 탭이어도 그 페인의 활성 탭이 움직인다. 페인 밖(트리·툴바·상태표시줄)이나 접힌 페인이면 활성 탭이 움직인다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:841-871 · tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:332-376).
- 갈 곳이 없어도(히스토리 끝) 그 페인은 활성이 된다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:214-227).

### 2.6 페인끼리의 독립

- 같은 폴더를 두 페인에 열어도 정렬·뷰 모드·선택·히스토리·컬럼 폭은 따로다. 한 페인의 이동은 다른 페인을 움직이지 않는다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:229-289, :573-581).
- 컬럼 폭은 **페인마다** 따로이고, 한 페인 **안의 탭들은 공유**한다(§6.3).

---

## 3. 시작 시 복원

### 3.1 시작 순서 (전체)

호스트의 순서 (src/FlexDir.Host/Program.cs:55-179 · src/FlexDir.Host/Startup/ActivationRouter.cs:56-101):

1. 작업공간 조립. 조립 직후 페인 1개, 탭 1개가 서 있고 저장소에는 닿지 않는다(폴더를 열지 않는다) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:157-168 · tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:60-67).
2. 창을 만든다(보이지 않음). 테마 변경 감시를 건다.
3. 복원 시작 — 폴백 폴더는 사용자 프로필 폴더(`Environment.SpecialFolder.UserProfile`)이고, 파싱에 실패하면 폴백 없음 (src/FlexDir.Host/Program.cs:138-141 · src/FlexDir.Host/Startup/ActivationRouter.cs:63-66).
4. 업데이트 확인을 기다리지 않고 띄운다 (§11).
5. 트레이 아이콘을 띄우고 메시지 루프를 돈다.

### 3.2 복원 절차 (`RestoreAsync`)

순서가 동작을 바꾼다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:411-498):

1. 전역 상태를 읽는다. 읽다 실패하면(취소 제외) 기본값으로 조용히 넘어간다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1127-1137 · tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:365-375).
2. 설정을 읽는다(§9.2, 던지지 않는다). 설정 화면이 없는 조립이면 기본 설정. **시작 폴더 규칙과 숨김 정책이 폴더를 열기 전에 서 있어야 한다** — 나중에 적용하면 시작 때 한 번 옛 정책으로 그려지고 아무도 다시 읽지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:418-421, :1175-1187).
3. 페인을 `max(기억된 페인 수, 보일 분할 수)` 개까지 만든다(§1.3 의 복제 규칙). 이 시점에는 어느 탭도 폴더가 없으므로 복제로 실리는 폴더는 없다 (코드에서 추론, 재현 안 함) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:427).
4. 두 비율(§1.7 자르기 적용)과 창 배치를 넣는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:430-432).
5. 보일 분할 수만큼 화면에 세운다 — 이때는 폴더를 열지 않는다(아래 6이 연다) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:435-439).
6. 트리가 있으면: 보임 여부, 폭(120~480 자르기), 숨김 정책을 넣고 루트 읽기를 **시작**한다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:443-454).
7. 모든 페인(접힌 것 포함)에 대해 차례로:
   - 컬럼 폭: 기억된 페인이면 그 값, 아니면 기본 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:463).
   - 숨김 정책, 터미널 선택을 설정에서 직접 민다 (설정 변경 알림에 기대지 않는다) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:467-470 · tests/FlexDir.App.Tests/ViewModels/WorkspaceExternalToolsTests.cs:83-99).
   - 탭 목록 복원을 **시작**한다(§3.3). 활성 탭이 열 폴더 = `복원 폴더 규칙(기억된 활성 탭의 폴더, 폴백)`(§3.4). 접힌 채로 복원되는 페인(번호 ≥ 보일 분할 수)은 폴더를 열지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:477-484).
8. 여기까지가 '배치'다. 호출자에게 알린다 → 호스트가 창을 보이고, 실행 인자에 폴더가 있으면 **활성 탭**에서 그 폴더를 연다. 인자로 연 폴더는 복원이 먼저 시작한 열거를 이긴다(나중에 시작한 열거가 앞의 것을 낡게 만든다) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:487-494 · src/FlexDir.Host/Startup/ActivationRouter.cs:83-101).
9. 트리 읽기와 모든 페인의 폴더 열기를 **함께** 기다린다. 하나가 느려도 다른 것을 막지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:496-497).

- 창은 폴더 열기가 끝나기 **전에** 보여야 한다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:848-884).
- 함정: 연결이 끊긴 네트워크 매핑 드라이브가 있으면 드라이브 목록 하나에 수십 초가 걸린다. 창 표시를 저장소 응답에 묶으면 "실행했는데 안 켜진다"가 된다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:403-410).

### 3.3 페인 하나의 탭 복원

(src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:694-743)

- 기억이 없거나 비었으면 탭 1개로 시작한다.
- 기억된 탭 수만큼 탭을 세운다. 조립 때 있던 탭 1개를 활성 자리의 탭으로 그대로 쓰고, 그 자리가 0번이 아니면 그 자리로 옮긴다.
- 모든 탭에 고정 여부와 사용자 제목을 복원한다. **배경 탭은 폴더를 대기 폴더로만 들고 열지 않는다**. 활성 탭만 연다 — 탭 여섯을 복원해도 열거는 활성 탭 수(보이는 페인 수)만큼이다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:58-83 · tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:1039-1084).
- 활성 탭이 열 폴더가 없으면(폴백조차 없음) 아무 곳도 열지 않는다. 빈 페인은 오류가 아니다 (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:1113-1123).
- 접힌 채로 복원: 활성 탭에 그 폴더를 대기 폴더로 싣는다. 펼칠 때 열린다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:422-449).
- 배경 탭은 열지 않아도 제목이 보인다(대기 폴더의 이름) (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:1058-1069).
- 활성 탭 번호는 저장값을 0~(탭 수-1) 로 자른다 (src/FlexDir.Core/ViewState/FolderViewState.cs:175-200).

### 3.4 시작 폴더 규칙

두 규칙이 있다 (src/FlexDir.Core/Settings/ISettingsStore.cs:130-153):

| 규칙 | 식 | 쓰이는 곳 |
|---|---|---|
| 복원 폴더 | `기억된 폴더 ?? 시작 폴더(없음, 폴백)` | 시작 복원의 각 페인 활성 탭 |
| 시작 폴더 | `모드가 '정해 둔 폴더' 이고 폴더가 정해져 있으면 그 폴더, 아니면 마지막 폴더 ?? 폴백` | 기억이 없을 때(위 식 안), 새 탭(§6.4) |

- 기억된 폴더가 있으면 '정해 둔 폴더' 설정보다 **기억이 이긴다**. 배경 탭도 기억된 대기 폴더를 그대로 든다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSettingsTests.cs:83-101 · tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:105-125).
- 기억이 없는 첫 실행 + '정해 둔 폴더' 모드 + 폴더 지정 → 그 폴더 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSettingsTests.cs:103-116).
- 기억도 없고 '마지막에 보던 폴더' 모드 → 폴백(사용자 프로필) (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:824-835).
- 폴더 존재를 확인하지 않는다. 사라진 폴더는 페인이 상위로 올라가며 처리한다 (src/FlexDir.Core/Settings/ISettingsStore.cs:124-129).
- 기억된 페인이 분할 수보다 적으면 남는 페인은 기억 없음 → `시작 폴더(없음, 폴백)` 으로 연다 (코드에서 추론, 재현 안 함) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:459, :479 · tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:451-466).

---

## 4. 저장

### 4.1 저장하는 내용 (전역 상태)

필드와 기본값·검증 (src/FlexDir.Core/ViewState/FolderViewState.cs:129-381 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:542-557):

| 필드 | 타입 | 기본 | 규칙 |
|---|---|---|---|
| SplitterRatio | 실수 | 0.5 | 0 초과 1 미만이 아니면(NaN 포함) 예외 |
| Window | 창 배치(X, Y, Width, Height: 실수 논리 px, Maximized: 불) 또는 없음 | 없음 | |
| Panes | 페인 상태 목록 또는 없음 | 없음 | 없음 = 기억 없음 (0개와 다르다). 분할 수보다 길 수 있다(접힌 페인 포함) |
| PaneCount | 정수 | 1 | 1 미만→1, 4 초과→4 로 자른다(던지지 않음) |
| RowRatio | 실수 | 0.5 | SplitterRatio 와 같은 검증 |
| TreeVisible | 불 | true | |
| TreeWidth | 실수 | 220 | 검증하지 않음 (쓰는 쪽이 120~480 으로 자른다) |

- 페인 상태 = (탭 목록 상태, 컬럼 폭 4개: 이름·크기·유형·수정한 날짜 px). 컬럼 폭 기본 320·90·120·140 (src/FlexDir.Core/ViewState/FolderViewState.cs:129-132, :212-219).
- 탭 목록 상태 = (탭 상태 목록, 활성 번호). 탭 상태 = (폴더, 고정 여부 기본 false, 사용자 제목 기본 없음) (src/FlexDir.Core/ViewState/FolderViewState.cs:142-201).
- 같은지 비교는 목록 내용까지 구조적으로 한다 (src/FlexDir.Core/ViewState/FolderViewState.cs:329-337).
- 페인 하나를 저장할 모양으로 낼 때 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:757-781, :1014-1017):
  - 탭마다 폴더 = `현재 폴더 ?? 대기 폴더`. 폴더가 없는 탭(열지 못한 새 탭)은 빠진다.
  - 활성 번호는 남은 탭들 사이에서 활성 탭의 자리로 센다. 활성 탭이 빠졌으면 0.
  - 남은 탭이 없으면 그 페인은 '담을 것 없음'.
  - 예: [폴더 없는 탭, 활성 탭 A] → 탭 [A], 활성 0 (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:1194-1212).
- 전역으로 모을 때 '담을 것 없음' 페인은 빠지고 **뒤 페인이 앞으로 당겨진다** — 다음 복원에서 그 페인들의 탭이 한 칸 앞 슬롯에 선다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:538-547). 모든 페인이 비면 Panes = 없음.
- 트리가 없는 조립이면 TreeVisible=true, TreeWidth=220 으로 저장 (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:625-635).
- 저장 예: 아무 폴더도 열지 않은 2분할, 비율 0.4, 배치 (0,0,1280,800,최대화) → `(0.4, 배치, Panes=없음, PaneCount=2, 0.5, true, 220)` (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:377-393).
- 접힌 페인도 저장된다: 2분할로 Pics 를 연 뒤 1분할로 접고 저장 → PaneCount 1, Panes 2개, 두 번째 탭 폴더 Pics (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:375-398).

### 4.2 저장 동작

- `PersistAsync`: 지금 상태를 쓴다. 실패(취소 제외)는 삼킨다. **쓰기에 성공했을 때만** 그 상태를 '마지막 저장'으로 기억한다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:501-517 · tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:441-464).
- `PersistIfChangedAsync`: 마지막 저장이 있고 지금 상태가 그것과 같으면 파일에 닿지 않는다. 아니면(기준 없음 포함) 저장한다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:532-535 · tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:395-439).

| 상황 | 결과 |
|---|---|
| 저장 직후 바뀐 것 없이 호출 | 쓰지 않음 |
| 저장 후 비율 변경 뒤 호출 | 1회 씀 |
| 한 번도 저장 안 함 | 1회 씀 |
| 앞선 저장이 실패함 | 다시 시도 (시도 횟수 2) |

### 4.3 저장 시점

| 시점 | 호출 | 기다리나 | 출처 |
|---|---|---|---|
| 창 닫기(X) — 닫지 않고 숨긴다 | `PersistAsync` (배치를 먼저 기록) | 기다리지 않음 | src/FlexDir.App/Views/ResidentWindow.cs:96-112 |
| 창이 비활성이 됨(다른 앱으로 전환) | `PersistIfChangedAsync` (배치를 먼저 기록) | 기다리지 않음 | src/FlexDir.App/Views/ResidentWindow.cs:89-94 |
| OS 세션 종료(재부팅·로그오프) | `PersistAsync` | 기다림 | src/FlexDir.Host/Program.cs:106-107 |
| 완전 종료(트레이 메뉴) | `PersistAsync` | 기다림 | src/FlexDir.Host/Program.cs:186-187 |

- 창 이동·크기 변경 중에는 배치를 기록만 하고 저장하지 않는다 (src/FlexDir.App/Views/ResidentWindow.cs:72-83).
- 설정과 즐겨찾기는 이 전역 상태와 **다른 파일**이고 조작마다 즉시 저장한다(§9.6, §8.6).

### 4.4 종료 정리 순서

(src/FlexDir.Host/Program.cs:179-190 · src/FlexDir.Host/Composition/AppComposition.cs:223-244)

1. 메시지 루프 종료 → 수명 취소(진행 중인 업데이트 확인 등이 취소된다).
2. 진행 중인 계측 기록을 마저 쓴다.
3. 전역 상태 저장(기다림). **페인을 접기 전이다.**
4. **접힌 페인까지 포함한 모든 페인**을 차례로 정리한다. 페인 하나의 정리 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:791-822):
   - 두 번째 호출은 아무 일도 하지 않는다.
   - 진행 중인 탭 전환을 먼저 취소하고, 그 작업이 끝나기를 기다린다. 이때 나는 예외(취소 포함)는 전부 삼킨다.
   - 모든 탭(배경 탭 포함)을 정리한다 — 썸네일 요청·열거 세션까지 닫힌다 (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:1331-1386).
5. 셸 서비스(STA 워커 등)를 닫는다. **반드시 4 다음**이다 — 뒤집으면 진행 중인 썸네일·유형 이름 요청이 닫힌 큐에 들어간다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:783-790).
- 창 닫기(숨기기)에서는 이 정리를 하지 않는다. 프로세스는 상주한다 (src/FlexDir.Host/Composition/AppComposition.cs:218-221).

---

## 5. 창이 다시 보일 때

- 창이 보이게 될 때마다(첫 표시 포함, 다른 앱에서 돌아오는 활성화는 아님) 모든 페인(접힌 것 포함)의 모든 탭(배경 탭 포함)에 외부 도구를 다시 찾게 한다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:575-593 · src/FlexDir.App/Views/ResidentWindow.cs:58-70).
- 기다리지 않는다(창이 뜨는 길, 예산 100ms). 탭 하나가 던져도 삼키고 나머지를 마저 한다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceExternalToolsTests.cs:209-279).
- 두 번 보이면 두 번 묻는다. 결과를 캐시하지 않는다.

---

## 6. 탭

### 6.1 기본 불변식

- 페인마다 탭이 **항상 1개 이상**이다. 탭 줄은 탭이 1개여도 보인다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:90-93 · src/FlexDir.App/Views/MainWindow.xaml:1673-1677).
- 탭 하나는 살아 있는 폴더 보기 하나다(목록·히스토리·선택을 따로 든다). 전환은 즉시다.
- **폴더 감시는 페인의 활성 탭만 든다.** 배경 탭은 감시를 놓은 상태다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:29-34 · tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:858-878).
- 숨김 정책·터미널 선택·컬럼 폭의 소유자는 페인이고, 탭이 페인에 들어올 때(새로 만들거나 건너올 때) 폴더를 열기 **전에** 페인 값으로 맞춘다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:954-976).

### 6.2 탭 제목

- 제목 = `사용자 제목 ?? (현재 폴더 ?? 대기 폴더)의 이름 ?? ""` (src/FlexDir.App/ViewModels/PaneViewModel.cs:549).
- 폴더 이름: 마지막 경로 구성요소. 드라이브 루트는 `C:\`, 서버만 있는 UNC 는 `\\server` 그대로 (src/FlexDir.Core/Locations/LocationId.cs:144-164).
- 사용자 제목은 앞뒤 공백을 자른다. 공백뿐이거나 빈 값이면 '없음'으로 접혀 폴더 이름으로 돌아간다 (src/FlexDir.App/ViewModels/PaneViewModel.cs:529-539).
- 탭의 툴팁은 그 탭의 주소 문자열(전체 경로)이다. 주소가 빈 문자열이면(아직 열지 않은 배경 탭) 툴팁이 없다 (src/FlexDir.App/Views/MainWindow.xaml:1750-1762).
- 화면 낭독용 이름은 제목 (src/FlexDir.App/Views/MainWindow.xaml:1746).

### 6.3 컬럼 폭 공유

- 한 페인의 모든 탭이 같은 컬럼 폭을 쓴다. 어느 탭에서 경계를 끌면 그 값이 페인으로 올라가 나머지 탭에 퍼진다. 탭을 전환해도 폭이 튀지 않는다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:1057-1080 · tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:163-210).
- 페인에 폭을 넣으면 모든 탭에 밀고, 탭이 잘라 낸 뒤의 값(활성 탭 기준)을 페인 값으로 다시 든다. 페인이 미는 동안의 탭 변경 알림을 '사용자가 끌었다'로 읽지 않는다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:1030-1049).

### 6.4 새 탭

| 진입점 | 동작 | 출처 |
|---|---|---|
| `Ctrl+T` | 활성 페인에 새 탭 | src/FlexDir.App/Views/MainWindow.xaml:73 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:728-729 |
| 탭 줄 오른쪽 끝 `+` (글리프 U+E710, 24×24, 툴팁 `새 탭 (Ctrl+T)`, 이름 `새 탭`) | 그 페인을 활성으로 만든 뒤 새 탭 | src/FlexDir.App/Views/MainWindow.xaml:1682-1685 · src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:860-866 |
| 탭 줄 빈 곳 왼쪽 더블클릭 | `+` 와 같음. 탭 위의 더블클릭은 아무 일도 하지 않는다 | src/FlexDir.App/Views/TabStripInput.cs:119-127 |

규칙 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:269-281):
- 자리: 활성 탭의 **목록 순서 바로 오른쪽**(맨 뒤가 아님) (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:77-113).

  | 시작 | 조작 | 결과 목록 |
  |---|---|---|
  | [A] 활성 A | 새 탭 B, 새 탭 C | [A, B, C], 활성 C |
  | [A, B] 활성 A | 새 탭 X | [A, X, B] |

- 즉시 활성이 된다. 폴더: `c = 활성 탭의 현재 폴더 ?? 대기 폴더` 에 대해 `시작 폴더 규칙(c, c)` (설정이 없으면 c). 즉 '정해 둔 폴더' 모드이고 폴더가 정해져 있으면 그 폴더, 아니면 지금 보던 폴더를 복제한다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1168-1169 · tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:127-162).
- 폴더는 대기 폴더로 실리고, 활성 전환의 배경 작업이 연다(히스토리에 남는다).
- 새 탭은 고정 아님, 사용자 제목 없음. 숨김 정책·터미널·컬럼 폭은 페인 값 (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:131-159).

### 6.5 탭 전환

- 진입점: 탭 클릭(§2.1), `Ctrl+Tab`·`Ctrl+PageDown` (다음), `Ctrl+Shift+Tab`·`Ctrl+PageUp` (이전) — 활성 페인 안에서 **목록 순서로** 돌고 끝에서 처음으로 넘어간다. 탭이 1개면 아무 일도 없다(새로 고침도 없다) (src/FlexDir.App/Views/MainWindow.xaml:75-79 · src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:1019-1028 · tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:986-1035).
- 이미 활성인 탭이거나 이 페인의 탭이 아니면 아무 일도 하지 않는다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:617-620).
- 화면(활성 탭)은 즉시 바뀌고, 배경에서 다음을 한다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:613-634, :905-945):
  1. 떠나는 탭의 감시를 놓는다. **이것은 취소하지 않는다.**
  2. 그 사이 더 새 전환이 있었으면 여기서 멈춘다(여는 일은 새 전환이 한다).
  3. 오는 탭에 대기 폴더가 있으면 대기 폴더를 지우고 히스토리에 남기며 연다. 없으면 새로 고침 **한 번**(배경에 있는 동안 놓친 외부 변경을 메우고 감시를 다시 건다).
- 새 전환이 오면 앞선 전환의 '여는' 쪽만 취소한다. 빠르게 A→B→A 를 눌러도 배경 탭이 감시를 든 채 남지 않는다 (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:947-982).
- 다시 활성이 된 탭은 선택을 유지한다 (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:928-945).
- 전환 뒤 키보드 포커스는 **그 페인이 활성일 때만** 새 탭의 목록으로 간다 (src/FlexDir.App/Views/TabFocus.cs:53-82).

### 6.6 탭 닫기

| 진입점 | 대상 | 출처 |
|---|---|---|
| `Ctrl+W` | 활성 페인의 활성 탭 | src/FlexDir.App/Views/MainWindow.xaml:74 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:735-736 |
| 탭의 `×` 버튼 (16×16, 글리프 U+E8BB 8pt, 툴팁 `탭 닫기 (Ctrl+W)`, 이름 `탭 닫기`) | 그 탭 | src/FlexDir.App/Views/MainWindow.xaml:1824-1830, :1193-1223 |
| 탭 위 가운데 버튼 클릭 | 그 탭 (닫을 수 있을 때만, 그때만 입력을 소비) | src/FlexDir.App/Views/TabStripInput.cs:106-117 |
| 탭 우클릭 `닫기` | 우클릭한 탭 | src/FlexDir.App/Views/MainWindow.xaml:1766-1768 |

규칙 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:319-370, :900):
- **닫을 수 있는 조건: 탭이 2개 이상이고 그 탭이 고정이 아니다.** 아니면 아무 일도 없고 되살리기 기록도 남지 않는다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:410-437).
- 이 페인의 탭이 아니면 아무 일도 하지 않는다(던지지 않는다).
- 순서: (1) 닫을 탭의 감시를 먼저 놓는다 → (2) 활성 탭이었으면 **왼쪽 이웃**을 활성으로(맨 왼쪽이면 오른쪽 이웃) → (3) 목록에서 뺀다 → (4) 저장 모양(폴더·고정·제목)을 뜬다 → (5) 탭을 정리한다 → (6) 폴더가 있었으면 '닫힘(원래 자리, 탭 상태)'을 알린다.
- 배경 탭을 닫으면 활성 탭은 그대로다 (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:294-307).

  | 시작 | 닫기 | 결과 활성 |
  |---|---|---|
  | [A, B] 활성 B | B | A |
  | [A, B] 활성 A | A | B |
  | [A, B] 활성 B | A | B |
  (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:259-307)

- 닫기 버튼 보임: 고정 탭과 탭이 1개뿐인 페인의 탭에는 `×` 가 자리째 사라진다 (src/FlexDir.App/Views/MainWindow.xaml:1850-1865, :1216-1222).
- `canCloseActive`(활성 탭을 닫을 수 있는가)는 탭 수·고정이 바뀔 때마다 갱신된다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:145, :1059-1066).

### 6.7 여러 탭 닫기

| 메뉴 | 동작 | 출처 |
|---|---|---|
| `다른 탭 모두 닫기` | 우클릭한 탭을 먼저 활성으로 만든 뒤, 나머지를 **목록 오른쪽부터** 하나씩 닫는다. 고정 탭은 남는다 | src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:417-429, :982-989 |
| `오른쪽 탭 닫기` | **그리는 순서(고정 탭이 앞에 모인 순서)** 에서 그 탭보다 오른쪽에 그려진 것을 오른쪽부터 닫는다. 고정 탭은 남는다. 맨 오른쪽 탭이면 아무것도 닫지 않는다 | src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:439-457 |

- 오른쪽부터 닫으므로 되살리기를 차례로 누르면 원래 자리로 돌아온다. 예: [L0, First, Second] 에서 L0 기준 '다른 탭 모두 닫기' → 닫힘 기록 순서 (2, Second), (1, First) → 되살리기 두 번 → [L0, First, Second] (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:679-696 · tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:695-721).
- 그리는 순서 기준 예: 목록 [T0, T1, T2], T1 고정 → 그리는 순서 [T1, T0, T2]. T1 에서 '오른쪽 탭 닫기' → T0·T2 가 닫혀 [T1] (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:645-665).

### 6.8 고정

- 탭 우클릭 메뉴 항목 이름이 상태에 따라 바뀐다: 고정 아님 → `탭 고정`, 고정 → `탭 고정 해제`. 체크 표시는 쓰지 않는다 (src/FlexDir.App/Views/MainWindow.xaml:1782-1794).
- 고정은 **목록 순서를 바꾸지 않는다.** 그리는 순서만 바뀐다: 고정 탭들이 줄 맨 왼쪽에 모이고, 각 무리 안에서는 목록 순서를 지킨다. 고정을 풀면 원래 자리로 그려진다. 저장 순서는 목록 순서다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:377-386, :992-993).

  | 목록 | 고정 | 그리는 순서 |
  |---|---|---|
  | [A, B, C] | 없음 | [A, B, C] |
  | [A, B, C] | B | [B, A, C] |
  | [A, B, C] | C 다음 A (고정한 순서 무관) | [A, C, B] |
  (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:330-404)

- 고정 탭: 닫히지 않는다(`Ctrl+W`·가운데 버튼·메뉴 닫기·여러 탭 닫기 전부), 폭 28px, 아이콘만 가운데, 제목·`×` 없음 (src/FlexDir.App/Views/MainWindow.xaml:1850-1859).
- 고정 탭도 다른 페인으로 보낼 수 있고, 건너간 뒤에도 고정이다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:543-560).

### 6.9 이름 바꾸기 (탭 제목)

- 진입은 탭 우클릭 `이름 바꾸기` **하나뿐**이다. `F2` 는 파일 이름 바꾸기, 탭 더블클릭은 아무 동작도 아니다 (src/FlexDir.App/Views/MainWindow.xaml:1795-1797 · src/FlexDir.App/ViewModels/PaneViewModel.cs:551-560).
- 편집기가 제목 자리에 뜨고, 지금 보이는 제목(사용자 제목 또는 폴더 이름)을 싣고 **전체를 선택**해 포커스를 받는다 (src/FlexDir.App/Views/RenameEditor.cs:141-150, :189-217).
- `Enter` = 확정: 입력 글자를 사용자 제목으로(§6.2 정규화 — 다 지우고 확정하면 폴더 이름으로 돌아간다). `Esc` = 취소. **포커스를 잃으면 취소.** 편집기가 닫힌 뒤 포커스를 돌려주는 대상은 편집기를 감싼 목록·트리뿐인데 탭 줄은 그 안에 있지 않으므로, 탭 제목 편집이 닫혀도 포커스를 명시적으로 옮기지 않는다 (src/FlexDir.App/Views/RenameEditor.cs:78-83, :161-174, :219-250 · src/FlexDir.App/ViewModels/PaneViewModel.cs:2071-2091).
- 확정은 저장소에 닿지 않는다(제목은 전역 상태 저장 때 함께 저장된다).
- 편집 중 창·목록으로 새지 않게 삼키는 키: `Enter` `Esc` 방향키 `Home` `End` `PageUp` `PageDown` `Tab` `Delete` `Backspace` `F2` `F5`, 그리고 `Ctrl+Space`. 글자를 만드는 키는 삼키지 않는다 (src/FlexDir.App/Views/RenameEditor.cs:97-111). 함정: 글자 키의 KeyDown 을 처리 완료로 표시하면 텍스트 입력 이벤트가 생기지 않아 타이핑이 죽는다 (src/FlexDir.App/Views/RenameEditor.cs:86-91).

### 6.10 닫은 탭 되살리기 (`Ctrl+Shift+T`)

- 되살리기 기록은 **창 전체에 하나**이고, 깊이 10. 넘치면 가장 오래된 것을 버린다. 프로세스 수명이며 저장하지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:65, :822-830).
- 어느 경로로 닫혔든(Ctrl+W·×·가운데 버튼·메뉴 닫기·여러 탭 닫기) 모두 이 기록에 쌓인다. 폴더가 한 번도 없던 탭은 쌓이지 않는다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1085-1088 · src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:359-363).
- 기록 = (닫힌 페인, 원래 목록 번호, 폴더·고정·사용자 제목) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:20 · src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:20).
- 되살리기 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:800-816 · src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:291-304):
  - 기록이 비었으면 아무 일도 없다.
  - 가장 최근 것을 꺼낸다. 원래 페인이 지금 보이면 그 페인, 접혀 있으면 **활성 페인**에 넣는다(분할을 펴지 않는다).
  - 원래 번호 자리에 끼운다. 번호가 0 미만이면 0, 탭 수 초과면 맨 뒤.
  - 고정·사용자 제목을 되돌리고 폴더를 대기 폴더로 실은 뒤 그 탭을 활성으로 → 배경에서 열린다.
  - 그 페인이 활성 페인이 된다.
- 다른 페인으로 옮겨 간 뒤에 눌러도 원래 페인에 돌아온다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:586-626).
- 열한 개를 닫으면 되살릴 수 있는 것은 최근 열 개(T10…T1)이고, 그 뒤에는 아무 일도 없다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:667-693).

### 6.11 복제

- 탭 우클릭 `복제` (src/FlexDir.App/Views/MainWindow.xaml:1776-1778 · src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:396-408).
- 새 탭은 **우클릭한 탭의 목록 순서 바로 오른쪽**에 서고 활성이 된다 (그 탭이 목록에 없으면 맨 뒤).
- 따라오는 것은 폴더(`현재 폴더 ?? 대기 폴더`)뿐이다. 고정·사용자 제목은 따라오지 않는다. 시작 폴더 설정은 적용하지 않는다.
- 예: [T0, T1, T2] 활성 T2, T0 복제 → [T0, 복제, T1, T2], 활성 복제, 폴더 = T0 의 폴더 (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:549-598).

### 6.12 순서 바꾸기 (같은 페인 안 드래그)

- 자리는 **그리는 순서 기준**이고, 탭은 자기 무리(고정/비고정) 밖으로 나가지 못한다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:567-595).
- 알고리즘: 무리 = 목록에서 그 탭과 고정 여부가 같은 탭들(목록 순서). 무리 시작 = 고정이면 0, 아니면 `탭 수 - 무리 크기`. 대상 = `무리[clamp(그리는 자리 - 무리 시작, 0, 무리 크기-1)]` 의 목록 번호. 끌던 탭을 목록에서 그 번호로 옮긴다. 같은 번호면 아무 일도 없다. 이 페인의 탭이 아니면 아무 일도 없다.
- 활성 탭은 인스턴스로 따라가고 활성 번호만 바뀐다.

  | 목록 | 고정 | 호출 | 결과 목록 | 결과 그리는 순서 |
  |---|---|---|---|---|
  | [1,2,3] | 없음 | 1 을 자리 2 로 | [2,3,1] | [2,3,1] |
  | [1,2,3] | 없음 | 3 을 자리 0 으로 | [3,1,2] | [3,1,2] |
  | [1,2,3] | 2 | 3 을 자리 0 으로 | [3,1,2] | [2,3,1] (고정 뒤 첫 자리) |
  | [1,2,3] | 1,2 | 1 을 자리 2 로 | [2,1,3] | [2,1,3] |
  (tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:451-545)

### 6.13 탭 드래그 (입력)

(src/FlexDir.App/Views/TabDragInput.cs)
- 왼쪽 버튼을 누른 채 OS 끌기 임계값(`SystemParameters.MinimumHorizontalDragDistance`/`MinimumVerticalDragDistance`)을 **넘게** 움직이면 드래그가 시작된다 (src/FlexDir.App/Views/DragDropInput.cs:85-87 · src/FlexDir.App/Views/TabDragInput.cs:184-218).
- 끌리는 탭은 원래 자리에 불투명도 0.4 로 남고, 끝나면 1 로 돌아온다.
- 같은 페인 줄 위: 놓을 틈을 2px 강조색 세로선으로 보인다. 탭은 실시간으로 밀리지 않는다 (src/FlexDir.App/Views/TabDragInput.cs:237-245, :43-50 · src/FlexDir.App/Views/TabStripPanel.cs:223-241).
- 틈 = 포인터 x 보다 **가운데(왼쪽+폭/2)가 왼쪽에 있는** 탭의 수. 선 위치 = 틈 0 이면 첫 탭 왼쪽 끝, 마지막 틈이면 마지막 탭 오른쪽 끝, 아니면 두 탭 사이 간격의 가운데. 놓으면 `목표 = 틈 > 출발 자리 ? 틈-1 : 틈` 으로 §6.12 를 부른다 (src/FlexDir.App/Views/TabDragInput.cs:119-156, :277-282).

  탭 셋 [0–90], [92–182], [184–274] 기준 (tests/FlexDir.App.Tests/Views/TabDragInputTests.cs:21-116):

  | 포인터 x | 틈 |
  |---|---|
  | 10 | 0 |
  | 100 | 1 |
  | 160 | 2 |
  | 400 | 3 |
  | (탭 없음) | 0 |

  | 출발 | 틈 | 목표 |
  |---|---|---|
  | 0 | 2 | 1 |
  | 0 | 3 | 2 |
  | 2 | 0 | 0 |
  | 2 | 1 | 1 |
  | 1 | 1 | 1 |
  | 1 | 2 | 1 |

  | 틈 | 선 x |
  |---|---|
  | 0 | 0 |
  | 1 | 91 |
  | 3 | 274 |
  | (탭 없음) | 0 |

- 다른 페인 줄 위: 틈을 묻지 않는다. 그 줄 배경 전체가 선택색(`SelBrush`)이 된다. 놓으면 원래 페인에서 그 탭을 떼어 **놓은 줄의 페인**으로 보낸다(§6.14). 3·4분할에서는 '다른 페인'이 아니어도 놓은 줄의 페인이 받는다 (src/FlexDir.App/Views/TabDragInput.cs:247-251, :268-275).
- 탭이 아닌 것(파일 등)을 탭 줄 위로 끌면 '놓을 수 없음' 커서이고 놓아도 아무 일이 없다 (src/FlexDir.App/Views/TabDragInput.cs:226-233).
- 표시(선·줄 강조)는 포인터가 줄을 벗어나거나 놓거나 드래그가 끝나면 지운다.

### 6.14 다른 페인으로 보내기

| 진입점 | 보낼 탭 | 받는 페인 | 출처 |
|---|---|---|---|
| 탭 우클릭 `다른 페인으로 보내기` | 우클릭한 탭(우클릭은 탭을 활성으로 만들지 않는다) | 탭의 페인이 활성 페인이면 '다른 페인', 아니면 활성 페인 | src/FlexDir.App/Views/MainWindow.xaml:1799-1801 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:757-776 |
| 탭 드래그 후 다른 줄에 놓기 | 끈 탭 | 놓은 줄의 페인 | §6.13 |

- 받는 페인이 없으면(1분할에서 활성 페인의 탭) 아무 일도 없다. 메뉴 항목은 1분할에서도 보이고 눌려도 아무 일이 없다.
- 보내는 순서 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:475-553):
  1. 떼기: 그 페인의 마지막 탭이면 거절(아무 일도 없음). 탭의 감시를 놓고, 활성 탭이었으면 왼쪽 이웃(맨 왼쪽이면 오른쪽)을 활성으로, 목록에서 뺀다. **탭을 정리하지 않는다.**
  2. 받기: 받는 페인의 **활성 탭 목록 순서 바로 오른쪽**에 끼우고, 그 페인의 숨김 정책·터미널·컬럼 폭으로 갈아입힌 뒤, 그 페인의 활성 탭으로 만든다(§6.5 전환 → 새로 고침으로 감시가 다시 걸린다). 이미 그 페인에 있으면 아무 일도 없다.
- 같은 인스턴스가 건너간다 — 폴더·히스토리·선택이 그대로다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:441-468 · tests/FlexDir.App.Tests/ViewModels/PaneTabsViewModelTests.cs:810-856).
- **작업공간의 활성 페인은 바뀌지 않는다.** 보낸 쪽 페인이 활성으로 남는다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:465-467).
- 예: 받는 페인 [R0, R1] 활성 R0 → 보낸 탭 M → [R0, M, R1] (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:470-488).
- 저장하면 그 탭은 새 페인 쪽에 기록된다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:562-582).

### 6.15 탭 우클릭 메뉴 전체

순서대로 (src/FlexDir.App/Views/MainWindow.xaml:1764-1818):

| 항목 | 동작 | 보임 |
|---|---|---|
| `닫기` | §6.6 | 항상 (닫을 수 없으면 눌러도 아무 일 없음) |
| `다른 탭 모두 닫기` | §6.7 | 항상 |
| `오른쪽 탭 닫기` | §6.7 | 항상 |
| ─ 구분선 | | |
| `복제` | §6.11 | 항상 |
| `탭 고정` / `탭 고정 해제` | §6.8 | 항상 |
| `이름 바꾸기` | §6.9 | 항상 |
| ─ 구분선 | | |
| `다른 페인으로 보내기` | §6.14 | 항상 |
| ─ 구분선 | | |
| `여기서 분할` | §1.6 | 분할 < 4 |
| `이 페인 닫기` | §1.6 | 분할 > 1 |

- 우클릭 메뉴의 동작은 그 페인을 활성으로 만들지 않는다(탭 클릭과 다르다). 비활성 페인의 탭에서 `복제`를 고르면 새 탭은 그 페인의 활성 탭이 되지만 작업공간의 활성 페인은 바뀌지 않는다. `다른 탭 모두 닫기`가 남기는 탭을 활성으로 만드는 것도 그 페인 안의 일이다 (코드에서 추론, 재현 안 함) (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:868-897).

### 6.16 탭 줄 모양과 스크롤

- 줄 높이 28 = 탭 24 + 위 여백 4. 안쪽 여백 (왼 6, 위 4, 오른 4, 아래 0). 바깥 테두리 1px `StrokeBrush`, 위 모서리 6 (src/FlexDir.App/Views/MainWindow.xaml:1670-1677).
- 탭: 높이 24, 위 모서리 4. 활성 탭 = 배경 `PaneBgBrush`, 글자 `TextBrush`, 위쪽 2px 강조색 선. 비활성 = 투명 배경, 글자 `Text2Brush`, 선 자리는 투명으로 비워 둔다(전환 때 글자가 튀지 않게). 마우스 오버 = `HoverBrush`. 탭은 키보드 포커스를 받지 않는다 (src/FlexDir.App/Views/MainWindow.xaml:1134-1188).
- 탭 안쪽(왼→오): 여백 8 · 폴더 아이콘(U+E8B7, 16) · 간격 6 · 제목(12, 넘치면 말줄임) · 간격 4 · `×` 16 · 여백 4 (src/FlexDir.App/Views/MainWindow.xaml:1821-1847).
- 폭 (src/FlexDir.App/Views/TabStripPanel.cs:28-44, :108-129): 고정 탭 28 고정. 나머지 = `(줄 폭 - (탭 수-1)×2 - 고정 수×28) / 비고정 수` 를 90~180 으로 자른 값을 모두 같게. 간격 2. 폭 제약이 없으면 180.

  | 고정 여부 | 줄 폭 | 결과 |
  |---|---|---|
  | [아니오, 아니오] | 1000 | [180, 180] |
  | [아니오×3] | 300 | 각 296/3 |
  | [아니오×3] | 200 | 각 90 (넘침) |
  | [예, 아니오, 아니오] | 1000 | [28, 180, 180] |
  | [예×3] | 1000 또는 60 | [28, 28, 28] |
  | [예, 아니오, 아니오] | 300 | [28, 134, 134] |
  | [] | 300 | [] |
  | [아니오, 아니오] | 무한 | [180, 180] |
  (tests/FlexDir.App.Tests/Views/TabStripPanelTests.cs:22-81)

- 90 아래로 줄이지 않고 넘치게 둔다. 넘친 부분은 가로 오프셋으로 감추고 잘라 낸다. 스크롤바·스크롤 버튼은 없다 (src/FlexDir.App/Views/TabStripPanel.cs:10-24, :150-213).
- 탭 줄 위 마우스 휠 = **가로** 스크롤, 한 칸(휠 델타 120)에 120px. 넘칠 것이 없어도 휠을 소비한다(아래 목록이 굴러가지 않게) (src/FlexDir.App/Views/TabStripPanel.cs:247-257).
- 오프셋은 매 배치마다 `0 ~ max(0, 전체 폭 - 보이는 폭)` 으로 자른다.
- 활성 탭이 **바뀌었을 때만** 보이는 자리로 끌어온다 (`Reveal`): 이미 보이면 그대로, 왼쪽에 가려졌으면 그 탭 왼쪽 끝을 줄 왼쪽에, 오른쪽에 가려졌으면 오른쪽 끝을 줄 오른쪽에 맞춘다. 탭이 줄보다 넓으면 왼쪽 끝을 맞춘다 (src/FlexDir.App/Views/TabStripPanel.cs:136-148, :195-199):

  | 오프셋 | 탭 시작 | 탭 폭 | 보이는 폭 | 새 오프셋 |
  |---|---|---|---|---|
  | 50 | 60 | 100 | 300 | 50 |
  | 100 | 20 | 90 | 300 | 20 |
  | 0 | 400 | 90 | 300 | 190 |
  | 0 | 400 | 500 | 300 | 400 |
  (tests/FlexDir.App.Tests/Views/TabStripPanelTests.cs:85-111)

---

## 7. 알려진 폴더 메뉴와 외부 도구 버튼 (페인 툴바)

### 7.1 알려진 폴더 메뉴

- 툴바 오른쪽에 붙은 메뉴 버튼(글리프 U+E8B7, 툴팁·이름 `알려진 폴더`). 툴바가 좁아져도 접히지 않는다 (src/FlexDir.App/Views/MainWindow.xaml:1326-1374).
- 항목은 다섯 고정, 이 순서다: `홈`(사용자 프로필) · `바탕화면` · `문서` · `다운로드` · `사진` (src/FlexDir.Core/Locations/IKnownFolderList.cs:7-14 · src/FlexDir.Shell/Locations/KnownFolderList.cs:45-51).
- 이 기계에 없는(경로를 못 얻은) 폴더는 메뉴에서 빠진다. 순서는 위 순서 그대로 (src/FlexDir.App/ViewModels/PaneViewModel.cs:875-890).
- 항목 모양: 16×16 아이콘(원본 32px 을 축소) + 8 간격 + 라벨. 아이콘을 아직 못 얻었으면 빈칸이고 항목은 그대로 눌린다 (src/FlexDir.App/Views/MainWindow.xaml:1345-1366 · src/FlexDir.App/ViewModels/PaneViewModel.cs:205).
- 고르면 **지금 탭에서** 그 폴더로 이동한다(새 탭이 아님). 히스토리에 남는다 (src/FlexDir.App/ViewModels/PaneViewModel.cs:1501-1508).
- 채우는 시점: 탭이 폴더 열거를 끝낸 **뒤** 한 번 묻는다(탭마다 한 번). 목록을 먼저 내고, 아이콘은 그 뒤 항목마다 차례로 얻어 목록을 통째로 새로 낸다. 취소되면 다음 폴더 열기 때 다시 묻는다. 목록 조회가 실패하면 메뉴는 빈 채로 남고 폴더 열기는 영향을 받지 않는다. 아이콘 하나가 실패하면 그 항목만 아이콘 없이 남는다 (src/FlexDir.App/ViewModels/PaneViewModel.cs:2452-2455, :2502-2594).

### 7.2 외부 도구 버튼

| 버튼 | 툴팁·이름 | 여는 것 | 출처 |
|---|---|---|---|
| VS Code 아이콘 | `VS Code 로 열기` | 탐지된 VS Code, 인자 `"{path}"` | src/FlexDir.App/Views/MainWindow.xaml:1268-1272 · src/FlexDir.App/ViewModels/PaneViewModel.cs:212, :1514-1516 |
| `>_` 아이콘 | `터미널로 열기` | 설정의 터미널(§9.4), 인자 = 프리셋 틀 | src/FlexDir.App/Views/MainWindow.xaml:1273-1277 · src/FlexDir.App/ViewModels/PaneViewModel.cs:1525-1531 |

- 툴바가 좁아 접히면 `더 보기` 메뉴에 같은 이름의 항목으로 나온다 (src/FlexDir.App/Views/MainWindow.xaml:1396-1404).
- **활성 조건**: 실행 파일이 탐지됐고 **그리고** 현재 폴더가 있고 **그리고** 현재 폴더가 서버 루트(`\\server`)가 아니다. `\\server\share` 아래는 된다. 조건이 거짓이면 버튼이 회색이다 (src/FlexDir.App/ViewModels/PaneViewModel.cs:927-936 · src/FlexDir.Core/Tools/ExternalToolCommand.cs:46-47). 현재 폴더가 바뀌면 다시 판정해 알린다 (src/FlexDir.App/ViewModels/PaneViewModel.cs:472-480).
- 눌렸을 때 조건을 한 번 더 본다. 실행: 작업 폴더 = 현재 폴더, 인자 = 틀의 `{path}` 를 현재 폴더 표시 경로로 바꾼 것. 실행기에는 종료를 기다리지 않는다 (src/FlexDir.App/ViewModels/PaneViewModel.cs:1540-1581).
  - `C:\Temp` 에서 VS Code → 인자 `"C:\Temp"`; Windows Terminal → `-d "C:\Temp"`; 사용자 지정 `wezterm-gui.exe` / `start --cwd "{path}"` → `start --cwd "C:\Temp"` (tests/FlexDir.App.Tests/ViewModels/PaneExternalToolsTests.cs:128-180).
- **성공은 아무 말도 하지 않는다**(상태표시줄 문구를 건드리지 않는다). 실패만 그 탭의 상태 문구에 §9.5 의 실패 문구를 낸다. 실행기가 던지면 `알 수 없음`으로 친다 (src/FlexDir.App/ViewModels/PaneViewModel.cs:1573-1580 · tests/FlexDir.App.Tests/ViewModels/PaneExternalToolsTests.cs:197-234). 도구 라벨: VS Code 는 `VS Code`, 터미널은 프리셋 라벨.
- **탐지** (src/FlexDir.App/ViewModels/PaneViewModel.cs:892-1018):
  - 언제: 탭의 터미널 선택이 실제로 바뀔 때, 또는 그 탭이 아직 한 번도 탐지하지 않았을 때 터미널 값을 받으면(값이 기본값과 같아도); 그리고 창이 다시 보일 때(§5).
  - 무엇: VS Code 경로 + 지금 프리셋의 터미널 경로. 사용자 지정이면 탐지하지 않고 적힌 실행 파일을 그대로 쓴다(공백뿐이면 '없음').
  - 기다리지 않는다. 나중 탐지가 이긴다 — 앞선 탐지를 취소하고, 늦게 도착한 앞선 답은 버린다. 탐지가 던지면 둘 다 '없음'.
  - 결과를 캐시하지 않는다(창이 다시 보일 때마다 다시 묻는다).

---

## 8. 폴더 트리

### 8.1 위치·모양

- 창 왼쪽, 페인 영역 앞. 트리 열 · 6px 스플리터 · 페인 영역 순서 (src/FlexDir.App/Views/MainWindow.xaml:2407-2417).
- 트리 위 28px 띠: 왼쪽 `폴더`(11, SemiBold, `Text2Brush`), 오른쪽 `모두 접기` 버튼(툴팁 `펼친 폴더를 모두 접습니다.`, 이름 `폴더 노드 모두 접기`, 높이 24, 글자 11) (src/FlexDir.App/Views/MainWindow.xaml:2425-2445).
- 가로 스크롤 없음 — 긴 이름은 말줄임 (src/FlexDir.App/Views/MainWindow.xaml:2450-2460, :2091-2100).
- 행 높이 24, 모서리 4. 열: 펼침 화살표 16 · 아이콘(12, 좌 2·우 6 여백) · 라벨. 자식은 단계마다 16 들여쓴다. 마우스 오버 `HoverBrush`, 선택 `SelBrush` (src/FlexDir.App/Views/MainWindow.xaml:2004-2078).
- 화살표: 접힘 U+E76C, 펼침 U+E70D, 크기 8. 펼칠 수 없는 노드는 화살표를 감추되 자리는 남긴다 (src/FlexDir.App/Views/MainWindow.xaml:1898-1921, :2042-2047).
- 아이콘 (src/FlexDir.App/Views/MainWindow.xaml:2019-2070):

  | 노드 | 글리프 | 색 |
  |---|---|---|
  | 폴더·드라이브 | U+E8B7 | `Text2Brush` |
  | 네트워크(매핑 드라이브와 그 아래, UNC) | U+E704 | `Text2Brush` |
  | 서버(`\\server`) | U+E968 | `Text2Brush` |
  | 즐겨찾기 항목, 즐겨찾기 그룹 | U+E735 | `AccentBrush` |
  (뒤 줄이 앞 줄을 이긴다)

### 8.2 루트 구성

(src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:135-186, :607-618)
- 화면 맨 위는 `즐겨찾기` 그룹 노드 하나(굵게, 즐겨찾기가 없어도 선다). 그 아래에 즐겨찾기 항목들이 사용자가 정한 순서로 있다. 그룹은 처음에 접혀 있다. 그룹은 폴더가 아니므로 골라도 아무 곳으로도 가지 않고, 우클릭 메뉴도 없다. 즐겨찾기가 0개면 그룹은 펼칠 수 없고 강제로 접힌다 (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:630-685 · src/FlexDir.App/Views/MainWindow.xaml:2082-2086 · tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:306-331).
- 그다음 순서: 드라이브(드라이브 목록 순서, 라벨 예 `로컬 디스크 (C:)`) → 매핑 드라이브에서 뽑은 서버(중복 제거, 처음 나온 순서, 라벨 = `\\10.10.10.23` 같은 표시 경로) → '네트워크 위치 추가'로 등록된 곳(등록 이름 그대로, 깊은 경로여도 서버로 접지 않는다) (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:35-101).
- 네트워크 이웃을 훑지 않는다 — 서버는 매핑 드라이브에서만 나온다.
- 매핑 드라이브 노드(`Z:\` 등)는 네트워크로 표시된다. 경로가 UNC 인 노드는 따로 알려 주지 않아도 네트워크다 (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:103-117 · tests/FlexDir.App.Tests/ViewModels/TreeNodeViewModelTests.cs:36-49).
- 드라이브가 하나도 없으면 빈 트리(오류 아님). 루트 읽기를 다시 해도 더하지 않고 갈아 끼운다(펼친 모양은 사라진다) (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:135-156).
- 루트 읽기는 시작 복원에서 한 번만 일어난다. 트리에는 사용자 새로 고침 명령이 없다(§불확실).

### 8.3 지연 펼침

(src/FlexDir.App/ViewModels/TreeNodeViewModel.cs:131-186 · src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:196-210, :292-326)
- 읽기 전 노드는 펼칠 수 있다고 본다(화살표가 있다). 더미 자식을 넣지 않는다.
- 펼침(true)이 되는 순간, 아직 읽지 않았으면 자식 읽기를 **기다리지 않고** 부탁한다. 접기(false)는 아무것도 묻지 않는다.
- 자식은 **한 번만** 읽는다. 접었다 펴도 다시 열거하지 않는다 (tests/FlexDir.App.Tests/ViewModels/TreeNodeViewModelTests.cs:73-87 · tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:189-202).
- 자식 = 그 폴더의 항목 중 **폴더만**, 숨김·시스템 판정을 지난 것, 이름의 자연 정렬(`step1, step2, step10`) (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:158-187).
- 숨김·시스템 판정(목록과 트리가 같은 함수를 쓴다): `보임 = 숨김 보기 켬 || (속성에 숨김도 시스템도 없음)`. 즉 숨김만, 시스템만, 둘 다인 항목은 모두 숨김 보기를 켜야 보인다 (src/FlexDir.Core/Enumeration/ItemVisibility.cs:22-31).
- 네트워크 여부는 부모에게서 물려받는다(매핑 드라이브 아래도 네트워크) (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:119-133).
- 읽기 실패(취소 제외, 종류 불문) → 빈 자식, 펼칠 수 없음. 던지지 않는다 (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:204-215).
- 읽어 보니 자식이 0개(숨김만 있던 경우 포함) → 화살표가 사라진다 (tests/FlexDir.App.Tests/ViewModels/FolderTreeHiddenItemsTests.cs:90-103).
- 다시 채우면 자식을 통째로 갈아 끼운다(쌓지 않는다) (tests/FlexDir.App.Tests/ViewModels/TreeNodeViewModelTests.cs:138-148).

### 8.4 선택 → 활성 페인 이동

- 노드가 **선택될 때만** 그 폴더로 가라고 알린다. 선택이 풀릴 때는 아무 일도 없다. 함정: 트리 컨트롤은 선택을 옮길 때 이전 노드를 먼저 해제하므로, 해제까지 이동으로 읽으면 클릭 한 번에 페인이 두 번 움직인다 (src/FlexDir.App/ViewModels/TreeNodeViewModel.cs:39-42, :157-167 · tests/FlexDir.App.Tests/ViewModels/TreeNodeViewModelTests.cs:89-112).
- 작업공간은 그 폴더를 **활성 페인의 활성 탭**에서 연다(기다리지 않음; 실패 사유는 그 탭의 상태 문구로 간다) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:186-198 · tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:235-250).
- 이미 선택된 노드를 다시 눌러도 선택 값이 바뀌지 않으므로 다시 이동하지 않는다 (코드에서 추론, 재현 안 함).
- **트리는 페인의 현재 폴더를 따라가지 않는다.** 페인이 다른 곳으로 가도 트리 선택은 그대로 남는다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:785-801).

### 8.5 모두 접기 · 트리 숨기기 · 폭

- `모두 접기`: 즐겨찾기 그룹과 모든 노드를 깊이와 상관없이 접는다. 읽어 둔 자식은 유지 — 다시 펴도 열거하지 않는다 (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:212-232 · tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:246-286).
- 트리 숨기기: 타이틀바 첫 버튼(글리프 U+E700). 툴팁·이름이 상태에 따라 `폴더 트리 접기`(보일 때) / `폴더 트리 펴기`(숨었을 때). 누를 때마다 보임을 뒤집는다. 트리 없는 조립에서는 눌러도 아무 일이 없다 (src/FlexDir.App/Views/MainWindow.xaml:2343-2356 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:878-885).
- 숨기면 트리 열과 스플리터 열의 폭이 **0** 이 된다(빈 띠가 남지 않는다) (src/FlexDir.App/Views/TreeSync.cs:66-76).
- 폭: 120~480 px 로 자른다(NaN → 120), 기본 220, 처음에는 보임. 스플리터 끌기가 **끝났을 때** 트리 열의 실측 폭을 넣는다 → 잘린 값으로 스냅. 화면에 펼 때 폭이 유한수가 아니거나 0 이하면 220 (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:42-47, :111-125, :624-627 · src/FlexDir.App/Views/TreeSync.cs:86-96 · tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:686-702).
- 보임·폭은 전역 상태로 저장·복원된다(§4.1).

### 8.6 즐겨찾기

저장 모델: (경로, 라벨) 의 순서 있는 목록. 순서가 사용자 순서다. 경로 비교는 대소문자를 구분하지 않는다(`C:\work` = `C:\WORK`) (src/FlexDir.Core/Favorites/IFavoriteStore.cs:12, :38-47 · src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:544-546).

추가 경로:

| 진입점 | 대상 | 출처 |
|---|---|---|
| 타이틀바 별 버튼(U+E735, 툴팁 `현재 폴더를 즐겨찾기에 추가`) | 활성 페인 활성 탭의 **현재 폴더**. 폴더가 없거나 트리가 없으면 아무 일도 없음 | src/FlexDir.App/Views/MainWindow.xaml:2358-2361 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:909-915 |
| 트리 노드 우클릭 `즐겨찾기에 추가` (즐겨찾기가 아닌 노드에만 보임) | 그 노드 | src/FlexDir.App/Views/MainWindow.xaml:1961-1963 · src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:485-487 |
| 목록 우클릭 메뉴 맨 위 `즐겨찾기에 추가` | 선택된 항목들(선택이 없으면 지금 폴더) — 경로 목록으로 | src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1090-1095 · tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:706-752 |
| 파일 목록(탐색기 포함)에서 트리로 끌어 놓기 | 끌어 온 경로들 | src/FlexDir.App/Views/FavoriteDropInput.cs:68-94 |

- 경로 하나 추가 (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:334-347): 이미 있으면 아무 일도 없다(저장도 안 함). 없으면 **목록 맨 뒤**에 라벨 = 폴더 이름으로 넣는다. 존재 확인은 하지 않는다.
- 경로 여럿 추가 (끌어 놓기·목록 메뉴) (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:361-412):
  - 경로 문자열마다: 파싱 실패면 건너뜀, 이미 있으면 건너뜀(같은 묶음 안의 중복도), 루트(부모가 없는 드라이브·서버)는 확인 없이 폴더로 친다, 그 밖은 저장소에 물어 **실제로 있는 폴더일 때만** 넣는다(파일·없는 경로·조회 실패는 건너뜀).
  - 하나라도 넣었으면 마지막에 **한 번** 저장한다. 하나도 없으면 저장하지 않는다.

  | 입력 | 결과 |
  |---|---|
  | `C:\work`(폴더), `C:\note.txt`(파일) | work 만 추가 |
  | `C:\없는폴더` | 없음 |
  | `""`, `??` | 없음 |
  | `C:\a`, `C:\b` (둘 다 폴더) | a, b 추가, 저장 1회 |
  | 이미 있는 `C:\work` 다시 | 저장 없음 |
  (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:497-565)

- 끌어 놓기: 파일 목록 형식(`CF_HDROP`)이 실려 있으면 커서 효과 = 링크, 아니면 '놓을 수 없음'. 폴더 판정은 놓은 뒤 UI 밖에서 한다(드롭 처리는 기다리지 않는다) (src/FlexDir.App/Views/FavoriteDropInput.cs:47-52 · tests/FlexDir.App.Tests/Views/FavoriteDropInputTests.cs:18-51).
- 제거: 우클릭 `즐겨찾기에서 제거`. 즐겨찾기가 아닌 노드는 아무 일도 없다 (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:415-429).
- 이름 바꾸기 (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:439-453, :509-542 · src/FlexDir.App/ViewModels/TreeNodeViewModel.cs:96-123):
  - 우클릭 `이름 바꾸기` → 즐겨찾기 노드만 편집기가 열린다(지금 라벨을 싣고 전체 선택). 드라이브 등은 아무 일도 없다.
  - 타이핑하는 동안 트리의 라벨은 바뀌지 않는다.
  - `Enter`: 편집기를 먼저 닫고, 입력이 공백뿐이면 라벨을 그대로 두고, 아니면 앞뒤 공백을 자른 라벨로 바꾸고 저장. 경로는 그대로다.
  - `Esc`·포커스 상실: 취소. 두 번 와도 문제없다. 편집 중이 아닐 때의 확정은 아무 일도 없다 (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:567-645).
- 순서: 우클릭 `위로`(−1) / `아래로`(+1). 끝을 넘으면 아무 일도 없고 저장도 없다(감아 돌지 않는다) (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:460-477 · tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:444-469).
- 변경 반영 (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:559-587):
  - 루트를 다시 세우지 않고 **즐겨찾기 부분만** 새 노드로 갈아 끼운다 → 드라이브 노드의 펼친 모양은 유지된다 (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:375-392). 즐겨찾기 노드는 새 인스턴스라 그 아래 펼친 모양은 사라진다 (코드에서 추론, 재현 안 함).
  - 즐겨찾기 그룹의 펼침 상태는 유지된다(0개가 되면 접힌다) (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:362-373).
  - 그다음 목록 **전체**를 즉시 저장한다. 저장 실패는 삼키고 화면은 그대로 둔다(다음 조작이 다시 저장한다) (tests/FlexDir.App.Tests/ViewModels/FolderTreeViewModelTests.cs:471-482).
- 즐겨찾기 노드를 고르면 그 폴더로 간다. 즐겨찾기 노드도 펼쳐서 하위 폴더를 볼 수 있다.
- 트리 우클릭 메뉴 순서: `즐겨찾기에 추가`(즐겨찾기 아님) | `이름 바꾸기` · `위로` · `아래로` · ─ · `즐겨찾기에서 제거`(즐겨찾기) (src/FlexDir.App/Views/MainWindow.xaml:1960-1977).

### 8.7 숨김 정책 변경 시 트리

(src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:248-290)
- 정책 값이 바뀌어도 트리가 스스로 다시 읽지 않는다. 작업공간이 '다시 읽기'를 부른다(§9.3).
- 다시 읽기: **이미 읽은 루트만** 다시 읽는다. 읽지 않은 노드는 건드리지 않는다(다음 펼침 때 새 정책으로 읽힌다).
- 노드 하나 다시 읽기: 갈아 끼우기 전에 '읽어 둔 자식'의 경로를 적어 두고 → 자식을 새로 읽어 갈아 끼우고 → 적어 둔 경로에 해당하는 새 자식마다 **먼저 그 아래를 다시 읽고 나서** 펼침으로 만든다(순서를 뒤집으면 같은 폴더를 두 번 읽는다). 루트 자신의 펼침 상태는 그대로다.
- 결과: 펼쳐 둔 자리가 유지된다 (tests/FlexDir.App.Tests/ViewModels/FolderTreeHiddenItemsTests.cs:105-147 · tests/FlexDir.App.Tests/ViewModels/WorkspaceSettingsTests.cs:215-241):

  | `C:\` 의 실제 폴더 | 숨김 끔 | 숨김 켬 (펼친 채 유지) |
  |---|---|---|
  | `Users`, `$Recycle.Bin`(숨김+시스템), `System Volume Information`(숨김+시스템) | [`Users`] | [`$Recycle.Bin`, `System Volume Information`, `Users`] |
  | `Users`, `$Recycle.Bin`(숨김+시스템) | [`Users`] | [`$Recycle.Bin`, `Users`] |
  | `C:\Users` 아래 `tester`, `Default`(숨김) — `Users` 펼침 | [`tester`] | [`Default`, `tester`], `Users` 는 펼친 채 |
- 읽어 둔 자식은 사용자가 접어 두었더라도 다시 읽은 뒤 펼침이 된다 (코드에서 추론, 재현 안 함).
- 못 읽는 폴더는 빈 자식이 되고 나머지는 계속한다 (tests/FlexDir.App.Tests/ViewModels/FolderTreeHiddenItemsTests.cs:164-183).

---

## 9. 설정

### 9.1 패널 여닫기

- 별도 창이 아니라 창 안 오버레이다. 타이틀바 톱니 버튼(U+E713, 툴팁·이름 `설정`)으로 연다. 키보드 단축키는 없다 (src/FlexDir.App/Views/MainWindow.xaml:2384-2386 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:891-892).
- 처음에는 닫혀 있다. 열 때마다 '업데이트 확인' 결과 문구를 지운다 (src/FlexDir.App/ViewModels/SettingsViewModel.cs:637-644 · tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:747-777).
- 닫는 길: 패널 오른쪽 위 `×`(U+E8BB), 패널 아래 `닫기` 버튼, 패널 바깥의 어두운 바탕 클릭, `상태 폴더 열기` (src/FlexDir.App/Views/MainWindow.xaml:2666-2686, :2853-2855).
- 오버레이는 타이틀바를 덮지 않는다(창 이동·닫기는 살아 있다). 나머지 전부(페인·알림 바·상태표시줄)를 반투명 검정 `#40000000` 바탕으로 덮는다 (src/FlexDir.App/Views/MainWindow.xaml:2652-2674).
- 패널: 폭 460, 화면 가운데, 배경 `WinBgBrush`, 테두리 1px `StrokeStrongBrush`, 모서리 8, 안쪽 여백 (20,16). 제목 `설정` 14 SemiBold. 절 제목 12 SemiBold, 아래 8 간격. 절 사이 구분선 위아래 16. 설명 문구 11 `Text2Brush` 줄바꿈 (src/FlexDir.App/Views/MainWindow.xaml:2676-2690, :2143-2156).
- 패널 안 버튼은 키보드 포커스를 받지 않는다 (src/FlexDir.App/Views/MainWindow.xaml:2170-2175).

### 9.2 항목·기본값·저장

| 항목 | 기본값 | 화면 | 저장 | 즉시 반영 |
|---|---|---|---|---|
| 테마 | 시스템 | 라디오 3 | 고르는 즉시 | 즉시(§10) |
| 시작 폴더 모드 | 마지막에 보던 폴더 | 라디오 2 | 고르는 즉시 | 다음 새 탭·다음 시작 |
| 시작 폴더 경로 | 없음 | 글상자 | 글상자를 떠날 때(포커스 상실) | 다음 새 탭·다음 시작 |
| 터미널 프리셋 | Windows Terminal | 목록 상자 | 고르는 즉시 | 즉시(모든 탭 재탐지) |
| 사용자 지정 실행 파일 | 없음 | 글상자 | 포커스 상실 | 즉시 |
| 사용자 지정 인자 | 없음 | 글상자 | 포커스 상실 | 즉시 |
| 숨김·시스템 파일 보기 | 끔 | 체크 상자 | 바꾸는 즉시 | 즉시(보이는 목록·트리 다시 읽기) |
(src/FlexDir.Core/Settings/ISettingsStore.cs:37-89 · src/FlexDir.App/Views/MainWindow.xaml:2764-2768, :2807-2815)

- 저장은 조작마다 즉시, 설정 **전체**를 쓴다. 기다리지 않고, 실패는 삼키며 화면은 고른 값을 그대로 둔다 (src/FlexDir.App/ViewModels/SettingsViewModel.cs:794-824 · tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:282-293).
- 같은 값을 다시 넣으면 저장도 알림도 없다 (tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:313-327, :369-390).
- 읽기 (`LoadAsync`, 시작 복원이 부른다) (src/FlexDir.App/ViewModels/SettingsViewModel.cs:515-571):
  1. 저장된 설정을 읽는다. 실패(취소 제외) → 기본값. 던지지 않는다.
  2. OS 라이트/다크를 읽는다(실패 → 라이트).
  3. 화면 값에 넣는다 — 넣는 동안은 저장도, 숨김 변경 알림도, 터미널 변경 알림도 내지 않는다(읽은 것을 다시 쓰지 않는다) (tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:182-190).
  4. 시작 폴더 경로는 읽은 값을 그대로 정본으로 쓴다(글상자 글자는 그 표시 경로).
  5. 다크 여부를 알린다. 터미널 세 값(프리셋·실행 파일·인자)이 읽기 전과 달라졌으면 터미널 변경을 **한 번** 알린다 (tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:392-414).
- 현재 설정 값을 낼 때 사용자 지정 실행 파일·인자는 공백뿐이면 '없음'으로 접는다(글상자 글자는 그대로 둔다) (src/FlexDir.App/ViewModels/SettingsViewModel.cs:493-502 · tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:505-521).
- 설정 파일은 전역 상태·즐겨찾기와 **다른 파일**이다(상태 폴더 `%APPDATA%\flex-dir` 안) (src/FlexDir.Core/Settings/ISettingsStore.cs:156-175 · src/FlexDir.Host/Composition/AppComposition.cs:90-91, :190-191).

### 9.3 화면 구성과 문구 (위에서 아래)

(src/FlexDir.App/Views/MainWindow.xaml:2680-2856)

**정보**
- 절 제목 `정보`.
- `버전` + 버전 문자열(SemiBold). 버전은 호스트가 넘기는 제품 버전 그대로 (src/FlexDir.App/ViewModels/SettingsViewModel.cs:169).
- 오른쪽 버튼 `업데이트 확인` → §11.3.
- 그 아래 결과 문구(설명 문구 모양). 빈 문자열이면 자리까지 접는다.
- 버튼 `상태 폴더 열기`: 패널을 닫고 상태 폴더를 **활성 페인의 활성 탭**에서 연다. 상태 폴더 경로를 해석하지 못했으면 아무 일도 없다 (src/FlexDir.App/ViewModels/SettingsViewModel.cs:649-663 · tests/FlexDir.App.Tests/ViewModels/WorkspaceSettingsTests.cs:245-257).
- 그 아래 상태 폴더 경로 문자열(설명 문구).

**테마**
- 절 제목 `테마`. 라디오 `시스템 설정 사용` · `라이트` · `다크` (§10).

**시작 폴더**
- 절 제목 `시작 폴더`. 라디오 `마지막에 보던 폴더` · `정해 둔 폴더`.
- 경로 글상자(왼쪽 20 들여씀): `정해 둔 폴더`를 고른 동안만 입력 가능. 버튼 `현재 폴더로`는 항상 눌린다.
- 그 아래 오류 문구(`ErrorBrush`). 없으면 자리까지 접는다.
- 경로 글상자 판정 (src/FlexDir.App/ViewModels/SettingsViewModel.cs:247-282):
  - 글자는 정규화하지 않고 친 그대로 둔다.
  - 비었거나 공백뿐 → 폴더 '정하지 않음', 오류 없음 (tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:242-252).
  - 경로로 해석됨 → 그 폴더, 오류 없음.
  - 해석 실패 → 폴더 '정하지 않음'(그러면 시작 폴더 규칙이 마지막 폴더로 돌아간다), 오류 문구는 아래 표(경로를 붙이지 않는다) (src/FlexDir.App/ViewModels/PaneViewModel.cs:3314-3327).
  - 어느 경우든 저장한다.

  | 해석 실패 사유 | 문구 |
  |---|---|
  | 빈 값 | `경로를 입력하세요` |
  | 상대 경로 (예: `work`) | `전체 경로를 입력하세요` |
  | 대체 데이터 스트림 | `경로에 ':' 를 쓸 수 없습니다` |
  | 쓸 수 없는 문자 | `경로에 쓸 수 없는 문자가 있습니다` |
  | 서버 이름 없음 | `서버 이름이 없습니다 — \\서버\공유 형태로 입력하세요` |
  (tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:228-240)

- `현재 폴더로` (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:901-902 · src/FlexDir.App/ViewModels/SettingsViewModel.cs:626-635): 활성 페인 활성 탭의 **현재 폴더**를 글상자에 넣고(표시 경로) 모드를 `정해 둔 폴더`로 바꾼다. 현재 폴더가 없거나 설정이 없는 조립이면 아무 일도 없다(저장 없음) (tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:254-280 · tests/FlexDir.App.Tests/ViewModels/WorkspaceSettingsTests.cs:259-283).

**터미널**
- 절 제목 `터미널`. 목록 상자(최소 폭 220) — 항목은 §9.4 의 라벨 여섯, 선언 순서 (src/FlexDir.App/ViewModels/SettingsViewModel.cs:138-140, :380 · tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:440-461).
- 설명 `[>_] 버튼이 현재 폴더에서 여는 프로그램입니다.`
- 실행 파일 글상자, 인자 글상자(둘 다 왼쪽 20 들여씀). **`사용자 지정`을 고른 동안만** 입력 가능 (src/FlexDir.App/ViewModels/SettingsViewModel.cs:408).
- 설명 `인자의 {path} 가 현재 폴더 경로로 바뀝니다. 예: start --cwd "{path}"`
- 버튼 `실행해 보기`(잠그지 않는다 — 프리셋에서도 눌린다) → §9.5.
- 설명 `상태 폴더에서 열어 봅니다.`
- 결과 문구. 아직 누르지 않았으면 자리까지 접는다.

**숨김**
- 체크 상자 `숨김·시스템 파일 보기`.
- 설명 `켜면 $Recycle.Bin · System Volume Information · desktop.ini 처럼 평소 감춰진 것이 목록과 트리에 함께 나옵니다.`
- 바꾸면(값이 실제로 바뀌고, 읽는 중이 아닐 때) 저장 + 숨김 변경 알림 → 작업공간이 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1197-1228 · tests/FlexDir.App.Tests/ViewModels/WorkspaceTabsTests.cs:737-754):
  1. **모든 페인(접힌 것 포함)의 모든 탭**에 새 정책을 넣는다.
  2. **보이는 페인의 활성 탭만** 새로 고친다(다시 열거). 배경 탭과 접힌 페인은 다음에 활성이 되거나 펴질 때의 새로 고침이 새 정책으로 읽는다.
  3. 트리에 정책을 넣고 다시 읽는다(§8.7).
  4. 2와 3을 함께 기다린다.
- 판정: 하나의 토글이 '숨김'과 '시스템' 속성을 함께 다룬다(목록과 트리가 같은 판정을 쓴다) (src/FlexDir.Core/Settings/ISettingsStore.cs:51-59).

**닫기**
- 오른쪽 아래 버튼 `닫기`.

### 9.4 터미널 프리셋

(src/FlexDir.Core/Tools/ExternalToolCommand.cs:8-114)

| 프리셋 | 라벨 | 실행 파일(이름; 실제 경로는 탐지) | 인자 틀 |
|---|---|---|---|
| WindowsTerminal | `Windows Terminal` | `wt.exe` | `-d "{path}"` |
| PowerShell7 | `PowerShell 7` | `pwsh.exe` | `-NoLogo -WorkingDirectory "{path}"` |
| WindowsPowerShell | `Windows PowerShell` | `powershell.exe` | (빈) |
| CommandPrompt | `명령 프롬프트` | `cmd.exe` | (빈) |
| GitBash | `Git Bash` | `git-bash.exe` | (빈) |
| Custom | `사용자 지정` | 사용자가 적은 값(없으면 빈) | 사용자가 적은 값(없으면 빈) |

- 인자 틀 치환: 틀이 비었거나 공백뿐이면 빈 문자열. 아니면 `{path}` (대소문자 구분, 이것 하나만)를 폴더의 **표시 경로**로 바꾼다. 따옴표를 더 붙이지 않는다 (src/FlexDir.Core/Tools/ExternalToolCommand.cs:58-70).
- 인자가 빈 프리셋은 작업 폴더로만 그 폴더에서 뜬다. 함정: `wt.exe`·`pwsh.exe` 는 작업 폴더를 물려받지 않고 자기 기본 프로필 시작 폴더로 가므로 인자로 폴더를 줘야 한다 (src/FlexDir.Core/Tools/ExternalToolCommand.cs:77-81).
- 페인에 실리는 값 = 프리셋이면 (프리셋)만, `사용자 지정`이면 (사용자 지정, 실행 파일, 인자). 프리셋일 때는 사용자 지정 칸 값을 싣지 않는다 (src/FlexDir.Core/Settings/ISettingsStore.cs:100-103 · tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:416-438).
- 프리셋·실행 파일·인자 중 무엇이 바뀌어도(읽는 중이 아닐 때) 저장 + 터미널 변경 알림 → 작업공간이 **모든 페인(접힌 것 포함)의 모든 탭**에 새 값을 민다 → 각 탭이 값이 바뀌었으면 다시 탐지한다(§7.2) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:1243-1256 · tests/FlexDir.App.Tests/ViewModels/WorkspaceExternalToolsTests.cs:167-189).
- 새 탭·분할로 생긴 페인도 그 페인의 값을 받는다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceExternalToolsTests.cs:101-165).

### 9.5 실행해 보기

(src/FlexDir.App/ViewModels/SettingsViewModel.cs:698-788)
1. 탐지 포트나 실행 포트가 없는 조립이면 아무 일도 없다(결과 문구도 없음).
2. 지금 설정의 터미널과 그 라벨을 정한다.
3. 옛 결과 문구를 **먼저 지운다** (tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:658-683).
4. 실행 파일: `사용자 지정`이면 적힌 값(공백뿐이면 없음, 탐지하지 않음). 프리셋이면 탐지. 취소면 조용히 끝, 탐지가 던지면 '없음'.
5. 없으면 결과 = `{라벨} 을(를) 찾을 수 없습니다`, 실행하지 않는다.
6. 있으면 **상태 폴더**를 작업 폴더로, 틀의 `{path}` 를 상태 폴더 표시 경로로 바꾼 인자로 실행한다. 취소면 조용히 끝. 던지면 '알 수 없음'.
7. 성공이면 결과 = `{라벨} 을(를) 열었습니다` (성공도 말한다), 실패면 아래 표.

| 실패 종류 | 문구 |
|---|---|
| 찾을 수 없음 | `{라벨} 을(를) 찾을 수 없습니다` |
| 권한 없음 | `{라벨} 을(를) 실행할 권한이 없습니다` |
| 장치 준비 안 됨 · 공유 위반 · 자격 증명 충돌 · 알 수 없음 | `{라벨} 을(를) 열지 못했습니다` |
(src/FlexDir.Core/Tools/ExternalToolMessages.cs:23-36) — 같은 표를 페인 툴바 버튼의 실패 문구로도 쓴다(§7.2).

예 (tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:545-710):

| 설정 | 탐지/실행 결과 | 실행 파일 · 인자 | 결과 문구 |
|---|---|---|---|
| PowerShell7, 탐지 `C:\Program Files\PowerShell\7\pwsh.exe` | 성공 | 그 경로 · `-NoLogo -WorkingDirectory "{상태 폴더}"` | `PowerShell 7 을(를) 열었습니다` |
| Custom `C:\tools\alacritty.exe` / `--working-directory "{path}"` | 탐지 안 함 | 그대로 · `--working-directory "{상태 폴더}"` | |
| GitBash, 탐지 없음 | 실행 안 함 | | `Git Bash 을(를) 찾을 수 없습니다` |
| CommandPrompt, 실행이 권한 없음 | | | `명령 프롬프트 을(를) 실행할 권한이 없습니다` |
| WindowsTerminal, 실행기가 던짐 | | | `Windows Terminal 을(를) 열지 못했습니다` |

---

## 10. 테마

- 모드 셋: 시스템(기본) · 라이트 · 다크. 다크로 그릴지 = 다크 → 예, 라이트 → 아니오, 시스템 → OS 값 (src/FlexDir.Core/Settings/ISettingsStore.cs:21-31, :113-118).
- 라디오를 바꾸면 즉시 저장하고 즉시 화면 색이 바뀐다. 고정 모드(라이트/다크)는 OS 값과 무관하다 (tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:806-860).
- OS 값은 설정 읽기 때 한 번 읽고(실패 → 라이트) 기억해 둔다. 바인딩마다 다시 읽지 않는다 (src/FlexDir.App/ViewModels/SettingsViewModel.cs:74-79, :528-530).
- OS 테마 변경: 창 메시지 `WM_SETTINGCHANGE`(0x001A) 의 설정 이름이 `ImmersiveColorSet` 이면 OS 값을 다시 읽고, 달라졌으면 다크 여부를 다시 알린다(시스템 모드일 때만 화면이 바뀐다). 기다리지 않는다 (src/FlexDir.App/Views/SystemThemeWatcher.cs:25-26, :46-84 · src/FlexDir.App/ViewModels/SettingsViewModel.cs:578-592 · tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:862-897).
  - 함정: 이 훅은 **모든** 창 메시지를 받는다. 메시지 번호를 먼저 확인한 뒤에만, 그리고 lParam 이 0 이 아닐 때만 lParam 을 문자열로 읽어야 한다. 다른 메시지의 lParam 을 문자열로 읽으면 보호된 메모리를 읽어 프로세스가 죽는다 (src/FlexDir.App/Views/SystemThemeWatcher.cs:37-44, :69-71).
- 색 토큰 16개 (src/FlexDir.App/Views/ThemePalette.cs:34-72). 값은 `#AARRGGBB` 또는 `#RRGGBB`:

| 토큰 | 라이트 | 다크 |
|---|---|---|
| Accent | `#0067C0` | `#4CC2FF` |
| WinBg | `#F3F3F3` | `#202020` |
| ChromeBg | `#F9F9F9` | `#2C2C2C` |
| PaneBg | `#FFFFFF` | `#1F1F1F` |
| Text | `#1B1B1B` | `#FFFFFF` |
| Text2 | `#616161` | `#C5C5C5` |
| TextDisabled | `#9D9D9D` | `#6B6B6B` |
| Stroke | `#E5E5E5` | `#3B3B3B` |
| StrokeStrong | `#D0D0D0` | `#4D4D4D` |
| Hover | `#0C000000` | `#0CFFFFFF` |
| Pressed | `#14000000` | `#14FFFFFF` |
| Sel | `#240067C0` | `#244CC2FF` |
| SelHover | `#330067C0` | `#334CC2FF` |
| SelInactive | `#12000000` | `#12FFFFFF` |
| FocusRing | `#1B1B1B` | `#FFFFFF` |
| Error | `#C42B1C` | `#FF6859` |

- 시작 화면의 기본 색은 라이트 표와 같다. 다크 여부가 바뀔 때마다 16개를 한꺼번에 바꾼다 (src/FlexDir.App/Views/MainWindow.xaml:94-109 · src/FlexDir.App/Views/ThemeSync.cs:37-43).

---

## 11. 업데이트 알림

### 11.1 상태

| 상태 | 알림 바 | 버전 | '지금 설치' |
|---|---|---|---|
| 없음(처음) | 접힘 | 없음 | 아무 일도 없음 |
| 받아 둠 | 보임 | 새 버전 문자열(피드 원문 그대로) | 적용하고 재시작 |
(src/FlexDir.App/ViewModels/UpdateViewModel.cs:53-78, :140-167)

### 11.2 확인 한 번 (시작 때 자동 확인과 '업데이트 확인' 버튼이 같은 절차)

(src/FlexDir.App/ViewModels/UpdateViewModel.cs:87-134)
1. 피드에 새 버전이 있는지 묻는다. 없으면(설치되지 않은 개발 실행 포함) → 결과 '최신'. 상태는 그대로.
2. 있으면 패키지를 **받아 둔다**. 받는 동안 알림 바는 뜨지 않는다 (tests/FlexDir.App.Tests/ViewModels/UpdateViewModelTests.cs:71-87).
3. 받기가 끝나면 '받아 둠' 상태로(버전 기록, 바 보임) → 결과 '받음'.
4. 확인·받기 중 실패(네트워크 등) 또는 취소 → 결과 '실패', 상태 그대로, **던지지 않는다**.

- 시작 때 자동 확인: 시작 경로에서 기다리지 않고 띄운다. 결과를 말하지 않는다 — 실패는 조용하다. 종료 때 취소된다 (src/FlexDir.Host/Program.cs:144-150 · tests/FlexDir.App.Tests/ViewModels/UpdateViewModelTests.cs:28-52, :156-168).

### 11.3 설정의 '업데이트 확인'

(src/FlexDir.App/ViewModels/SettingsViewModel.cs:665-696)
- 업데이트가 배선되지 않은 조립이면 아무 일도 없다(문구도 없음).
- 시작: 결과 문구 `확인 중…` (말줄임표 U+2026 한 글자), '확인 중' 표시 켬.
- 끝: 결과에 따라 문구를 정하고 '확인 중' 표시를 끈다(실패해도 끈다).

| 결과 | 문구 |
|---|---|
| 최신 | `최신 버전입니다.` |
| 받음 | `새 버전 {버전} 을 받았습니다 — 알림에서 '지금 설치' 를 누르세요.` |
| 실패 | `확인하지 못했습니다. 잠시 뒤 다시 눌러 보세요.` |
(tests/FlexDir.App.Tests/ViewModels/SettingsViewModelTests.cs:104-162)

- 실행 중에는 버튼을 다시 누를 수 없다(§13).

### 11.4 알림 바

(src/FlexDir.App/Views/MainWindow.xaml:2578-2600)
- 자리: 페인 영역 아래, 충돌 알림 바 위, 상태표시줄 위. 접혀 있으면 자리를 차지하지 않는다. 목록을 밀어낸다(덮지 않는다).
- 배경 `SelBrush`, 위 테두리 1px `StrokeBrush`, 안쪽 여백 (12,6).
- 왼쪽 문구: `새 버전` ` ` **{버전}**(SemiBold) ` ` `이 준비됐습니다.` → 예: `새 버전 1.2.3 이 준비됐습니다.`
- 오른쪽 버튼: `지금 설치`, 맨 오른쪽 `나중에`.
- `지금 설치`: 받아 둔 것을 적용하고 프로세스를 재시작한다(돌아오지 않는다). 받아 둔 것이 없으면 아무 일도 없다 (tests/FlexDir.App.Tests/ViewModels/UpdateViewModelTests.cs:101-123).
- `나중에`: 적용하지 않고 바만 접는다(받아 둔 것 기억도 지운다). 이후 `지금 설치`가 불려도 적용하지 않는다 (src/FlexDir.App/ViewModels/UpdateViewModel.cs:161-167 · tests/FlexDir.App.Tests/ViewModels/UpdateViewModelTests.cs:125-152). 코드 주석에 따르면 받아 둔 패키지는 다음 실행이 시작 지점에서 적용하므로 다음 실행은 이미 새 버전이고 알림이 다시 뜨지 않는다 (src/FlexDir.App/ViewModels/UpdateViewModel.cs:151-160 · src/FlexDir.Host/Program.cs:35-38). 테스트 주석은 반대로 "다음 실행의 확인이 같은 버전을 다시 찾는다"고 적는다(§불확실).

---

## 12. 충돌 알림 (UI 스레드 예외)

(src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs)
- 작업공간에 항상 있다(선택이 아니다) (tests/FlexDir.App.Tests/ViewModels/WorkspaceViewModelTests.cs:52-62).
- UI 스레드에서 처리되지 않은 예외가 나면 호스트가 `Report` 를 부르고, 돌려받은 값을 '삼킴'으로 쓴다. 기록(`error.log`)은 판정 뒤에 동기로 남긴다. 삼키지 않으면 프로세스가 죽는다 (src/FlexDir.Host/Program.cs:84-100).
- 판정 (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:102-131):
  1. 지금 시각에서 **1분보다 오래된**(차이 > 1분, 정확히 1분은 아직 센다) 살린 기록을 버린다.
  2. 남은 기록이 5개 이상이면 포기: `false` 를 내고 **바를 건드리지 않는다**(마지막 문구가 남는다).
  3. 아니면 지금 시각을 기록하고, 문구 = `문제가 생겼지만 계속 쓸 수 있습니다 — {예외 타입 이름} (error.log)` (예: `문제가 생겼지만 계속 쓸 수 있습니다 — InvalidOperationException (error.log)`), 바 보임, `true`. 로그 파일 이름 `error.log` 는 호스트가 실제로 쓰는 파일 이름과 같아야 한다 (src/FlexDir.App/ViewModels/CrashNoticeViewModel.cs:33-38, :127).
- 상수: 한도 5회, 창 1분 (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:247-254).
- 문구는 하나다 — 다음 사고가 덮어쓴다(쌓지 않는다). 예외 메시지 본문은 넣지 않는다.
- `닫기`: 바와 문구를 접는다. **살린 횟수는 되돌리지 않는다.** 다음 사고는 다시 뜬다 (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:101-143).
- 판정 예 (tests/FlexDir.App.Tests/ViewModels/CrashNoticeViewModelTests.cs:145-239):

  | 상황 | 6번째 결과 |
  |---|---|
  | 같은 순간 5회 | 포기 |
  | 5회마다 닫기 | 포기 |
  | 5회 후 1분 1초 지남 | 살림 |
  | 매번 1분 1초 간격으로 15회 | 전부 살림 |
  | 6초 간격 5회(합 30초) | 포기 |

- 바 모양: 업데이트 알림 바 바로 아래, 상태표시줄 바로 위. 배경 `SelBrush`, 위 테두리 1px `StrokeBrush`, 여백 (12,6). 문구는 `ErrorBrush`, 한 줄, 넘치면 말줄임. 오른쪽 버튼 `닫기`. 두 바가 동시에 뜰 수 있다 (src/FlexDir.App/Views/MainWindow.xaml:2602-2624, :2329-2332).
- 예외 타입 이름은 .NET 런타임의 예외 클래스 이름이다(이식에서 무엇을 낼지는 §불확실).

---

## 13. 공통 규칙

- **비동기 명령은 겹쳐 실행되지 않는다.** 실행 중인 동안 그 명령은 비활성이고(버튼 회색, 키 무시), 끝나면 다시 눌린다. 해당: 다른 페인으로 복사·이동·폴더 열기, 탭 닫기(Ctrl+W 와 탭별 닫기·여러 탭 닫기), 다른 페인으로 보내기, 현재 폴더 즐겨찾기, 트리 메뉴의 추가·제거·위로·아래로·이름 확정, 업데이트 확인, 실행해 보기, VS Code·터미널로 열기 (코드에서 추론, 재현 안 함 — 명령 라이브러리의 기본 동작) (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:735, :757, :910, :922, :940, :952 · src/FlexDir.App/ViewModels/SettingsViewModel.cs:669, :710).
  - 화면 결과 하나: 탭별 닫기 명령은 페인 하나에 하나뿐이라, 그 페인에서 닫기가 실행 중인 동안 **그 페인의 모든 탭**의 `×` 가 비활성 → 자리째 사라지고, 가운데 버튼 닫기도 무시된다 (src/FlexDir.App/Views/MainWindow.xaml:1216-1222 · src/FlexDir.App/Views/TabStripInput.cs:109).
- 세 가지 '안 되는' 모양을 구분한다:
  - **회색(비활성)**: 외부 도구 버튼 둘(§7.2), 실행 중인 비동기 명령, 조건에 맞지 않는 설정 글상자(§9.3).
  - **숨김**: `여기서 분할`·`이 페인 닫기`(§1.6), 고정 탭·마지막 탭의 `×`(§6.6), 트리 메뉴 항목(즐겨찾기 여부로 갈림, §8.6), 즐겨찾기 그룹의 우클릭 메뉴(없음).
  - **눌리지만 아무 일 없음**: 1분할의 `다른 페인으로 보내기`, 마지막·고정 탭의 `Ctrl+W`·메뉴 `닫기`, 다른 페인에 폴더가 없을 때의 `Ctrl+Alt+C/M/O`, 트리·설정·업데이트가 없는 조립에서의 버튼, 폴더가 없는 탭에서의 `현재 폴더로`·별 버튼.
- 명령 매개변수가 아직 없을 때(빈 값) 탭·분할 명령은 아무 일도 하지 않는다(던지지 않는다) (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:824-897).
- 작업공간은 업데이트·트리·설정 없이도 선다. 그때 각 버튼은 눌려도 아무 일을 하지 않고, 저장·복원은 기본값으로 돈다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:120-145).

### 13.1 창 전역 키 (이 명세 범위)

(src/FlexDir.App/Views/MainWindow.xaml:54-90)

| 키 | 동작 |
|---|---|
| `Tab`, `F6` | 다음 페인(화면 순서) |
| `Ctrl+Alt+C` | 다른 페인으로 복사 |
| `Ctrl+Alt+M` | 다른 페인으로 이동 |
| `Ctrl+Alt+O` | 다른 페인 폴더 열기 |
| `Ctrl+T` | 새 탭 |
| `Ctrl+W` | 활성 탭 닫기 |
| `Ctrl+Tab`, `Ctrl+PageDown` | 다음 탭 |
| `Ctrl+Shift+Tab`, `Ctrl+PageUp` | 이전 탭 |
| `Ctrl+Shift+T` | 닫은 탭 되살리기 |

분할·설정·트리 숨기기·즐겨찾기 추가에는 키가 없다.

### 13.2 타이틀바 (이 명세 범위)

왼쪽부터: 트리 접기/펴기(U+E700) · 현재 폴더 즐겨찾기(U+E735) · 분할 메뉴(U+E8A9) · 설정(U+E713) · 앱 이름 `flex-dir`. 높이 32 (src/FlexDir.App/Views/MainWindow.xaml:2336-2389).

---

## 불확실한 것

1. **창 아래 상태표시줄이 비어 보일 가능성.** 상태표시줄의 문구·여유 용량·오류 색이 '활성 페인'(탭 목록 객체)의 `StatusText`·`FreeSpaceText`·`Status` 에 묶여 있는데, 탭 목록 객체에는 그런 속성이 없다(탭에 있다). 그렇다면 지금 앱의 상태표시줄은 늘 빈 채로 그려지고, 외부 도구 실행 실패 문구(§7.2)도 화면에 보이지 않는다. 코드에서 추론했고 실물로 확인하지 않았다 (src/FlexDir.App/Views/MainWindow.xaml:2633-2648 · src/FlexDir.App/ViewModels/PaneTabsViewModel.cs 전체). 이식 때 '활성 탭의 문구'로 그릴지 사람이 정해야 한다.
2. **트리 루트 새로 고침이 없다.** 루트 읽기를 부르는 곳은 시작 복원 하나뿐이다. 주석은 "드라이브가 붙거나 빠졌을 때도 이것을 부른다"고 하지만 그런 호출이 없어, 드라이브 연결·해제는 다음 실행까지 트리에 반영되지 않는 것으로 보인다 (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:127-135 · src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:453).
3. **복원 때 남는 페인의 폴더.** 기억된 페인이 분할 수보다 적을 때, 페인을 만드는 시점에 활성 탭 폴더가 아직 없으므로 '활성 페인 복제'가 비고, 남는 페인은 `시작 폴더(없음, 폴백)`(정해 둔 폴더 또는 사용자 프로필)로 열린다고 읽었다. 테스트는 0번 페인만 확인한다 (tests/FlexDir.App.Tests/ViewModels/WorkspaceSplitTests.cs:451-466).
4. **숨김 변경 후 트리 펼침.** 다시 읽은 뒤 '읽어 둔' 자식은 사용자가 접어 두었어도 펼침이 된다(`모두 접기` 뒤에도). 의도인지 확인되지 않았다 (src/FlexDir.App/ViewModels/FolderTreeViewModel.cs:266-290).
5. **즐겨찾기 변경 뒤 즐겨찾기 노드 아래 펼친 모양**이 사라진다(노드를 새로 만든다). 드라이브 쪽 유지만 테스트로 고정돼 있다.
6. **저장 때 빈 페인을 빼면 뒤 페인이 앞 슬롯으로 당겨진다.** 다음 실행에서 페인 배치가 한 칸씩 바뀌는 것이 의도인지 불분명하다 (src/FlexDir.App/ViewModels/WorkspaceViewModel.cs:538-547).
7. **비동기 명령의 비재진입**(§13)은 사용한 명령 라이브러리(CommunityToolkit.Mvvm `AsyncRelayCommand`)의 기본값에서 추론했다. 명시적 설정은 코드에 없다.
8. **탭 드래그로 다른 페인에 보낼 때와 우클릭 메뉴 동작 때 활성 페인이 바뀌지 않는다**는 것은 코드 경로에서 읽었다(받는 쪽이 활성 요청을 내지 않는다). 메뉴 보내기는 테스트로 고정, 드래그는 미확인.
9. **Ctrl+Tab 순서는 목록 순서**이고 그리는 순서(고정 탭 앞)가 아니다. 새 탭·받은 탭·되살린 탭의 '바로 오른쪽'도 목록 순서다. 고정 탭이 섞였을 때 화면에서 어떻게 보이는지는 테스트가 없다 (src/FlexDir.App/ViewModels/PaneTabsViewModel.cs:271, :527, :1019-1028).
10. **충돌 문구의 예외 이름**은 .NET 예외 클래스 이름(`InvalidOperationException` 등)이다. Rust 이식에서 같은 자리에 무엇을 낼지(패닉 종류 등)는 정해지지 않았다.
11. **저장 파일 형식(JSON 필드 이름, 옛 좌·우 2분할 파일 이전 규칙)** 은 `FlexDir.Shell` 의 `JsonViewStateStore`·`JsonSettingsStore`·즐겨찾기 저장소에 있고 이 명세에서 읽지 않았다. 여기에는 Core 기록의 필드·타입·기본값·검증만 적었다. 저장 위치는 `%APPDATA%\flex-dir` 이다 — 포트 주석의 `%LOCALAPPDATA%` 는 코드와 다르다 (src/FlexDir.Host/Composition/AppComposition.cs:90-91 · src/FlexDir.Core/ViewState/IViewStateStore.cs:8).
12. **전역 상태 비율 검증.** 저장 기록은 비율이 (0,1) 밖이면 예외를 던진다. 파일에서 읽다 그렇게 되면 저장소가 기본값으로 접는지(전역 상태 전체를 잃는지)는 Shell 쪽 코드라 확인하지 않았다 (src/FlexDir.Core/ViewState/FolderViewState.cs:304-306, :367-377).
13. **'나중에' 뒤의 다음 실행.** 코드 주석은 "받아 둔 패키지를 다음 실행이 시작 지점에서 적용해 알림이 다시 뜨지 않는다", 테스트 주석은 "다음 실행의 확인이 같은 버전을 다시 찾는다"로 서로 다르다. 실제 동작은 업데이트 구현체(Velopack)에 달려 있고 확인하지 않았다 (src/FlexDir.App/ViewModels/UpdateViewModel.cs:151-160 · tests/FlexDir.App.Tests/ViewModels/UpdateViewModelTests.cs:128-129).
14. **탭 제목 편집 뒤 포커스.** 편집이 닫혀도 포커스를 옮기지 않으므로(§6.9), 이름을 바꾼 직후 방향키가 목록을 움직이지 않을 수 있다. 실물 미확인.
15. **창 배치 복원·화면 밖 보정, 트레이, 단일 인스턴스, 실행 인자 해석**은 호스트 명세(06) 범위로 보고 저장 시점에 필요한 만큼만 읽었다 (src/FlexDir.App/Views/ResidentWindow.cs 1-130행만 읽음).
