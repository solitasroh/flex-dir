# flex-dir 동작 명세 01 — 순수 도메인 규칙

이 문서는 파일시스템·OS·UI 에 닿지 않는 규칙과, 저장소·shell 에 닿는 부품들이 호출자에게 지켜야 하는 약속(포트 계약)을 적는다. 출처 경로는 저장소 루트 기준이다. 출처 표기의 `src/…` 는 `src/FlexDir.Core/…`, `tests/…` 는 `tests/FlexDir.Core.Tests/…` 를 줄여 쓴 것이다. 표에서 테스트가 직접 단정하지 않는 칸의 값은 그 표 옆에 적은 규칙으로 계산한 것이다. `없음` 은 값이 비어 있음(null), `(빔)` 은 빈 목록·빈 문자열이다.

## 0. 공통 정의

### 0.1 문자열 비교 방식 두 가지

이 문서의 "대소문자 무시 비교"와 "순서(ordinal) 비교"는 아래 뜻으로만 쓴다.

| 이름 | 정의 | .NET 원래 이름 |
|---|---|---|
| 대소문자 무시 비교 | 두 문자열을 **코드 포인트 단위**로(서로게이트 쌍은 한 코드 포인트) **불변(invariant) 단순 1:1 대문자 매핑**으로 접은 뒤 **코드 포인트 순서**로 비교한다. 짝 없는 서로게이트는 제 값 그대로 접지 않고 비교한다. 공통 접두가 같으면 짧은 쪽이 앞이다. 언어·로케일 규칙은 쓰지 않는다. | `StringComparison.OrdinalIgnoreCase` |
| 순서(ordinal) 비교 | UTF-16 코드 단위 값을 그대로 비교한다. 대소문자를 구분한다. | `StringComparison.Ordinal` / `string.CompareOrdinal` |

- **대문자로 접는다.** 소문자로 접으면 순서가 바뀐다. 고정 사례: `atmp` < `_tmp` — `a` 가 `A`(0x41)로 접혀 `_`(0x5F)보다 앞선다. 소문자로 접으면 `a`(0x61) > `_` 가 되어 뒤집힌다. (tests/Sorting/NaturalStringComparerTests.cs:105-111)
- 1:1 대문자 매핑이 없는 문자는 그대로 둔다. 한 글자가 여러 글자로 바뀌는 전체 매핑(예: `ß` → `SS`)은 쓰지 않는다.
- 언어별 정렬(`CompareInfo`, 로케일 콜레이션)은 어디에서도 쓰지 않는다. 로케일이 바뀌어도 순서는 같아야 한다. (src/Sorting/NaturalStringComparer.cs:11-13)
- 서로게이트 쌍은 한 코드 포인트로 접힌다: Deseret `𐐨`(U+10428)은 `𐐀`(U+10400)과 같다. 접어도 글자 수와 평면(BMP 여부)은 바뀌지 않는다.
- 접은 뒤의 순서는 코드 포인트 순서다. 코드 단위 순서와 달리 `U+FFFF` < `U+10000`(보조 평면 문자는 U+E000–U+FFFF 보다 뒤)이다. 짝 없는 서로게이트(`U+D800`–`U+DFFF`)는 자기 값으로 놓인다.
- **표가 셋이다.** .NET 은 아래 세 변환에 같은 표를 쓰지 않는다. 현재 앱의 표는 .NET 10.0.15, Windows icu.dll 72.1 에서 실측한 것이다.

  | 표 | 쓰는 곳 | .NET 원래 이름 |
  |---|---|---|
  | 대문자화 | 뷰 상태 폴더 키(13.8절), 이름 그룹·유형 그룹 라벨 | `string.ToUpperInvariant` |
  | 소문자화 | 확장자 | `string.ToLowerInvariant` |
  | 대소문자 무시 접기 | 대소문자 무시 비교·위치 동등성·해시 | `StringComparison.OrdinalIgnoreCase` |

  대소문자 무시 접기와 대문자화는 같지 않다. BMP 에서는 `ſ`(U+017F) 하나가 다르다(대소문자 무시 비교는 접지 않고 `ToUpperInvariant` 는 `S` 로 바꾼다). 보조 평면에서는 Garay 문자 U+10D70–U+10D85 가 다르다(대소문자 무시 비교는 접지 않는다).

**대소문자 무시 비교를 쓰는 곳**: 위치 식별자 동등성·해시(1.8절), `IsNetwork` 접두 판정, 자연 정렬의 문자 런(5절), 변경 묶음의 이름 합치기와 이름 변경 중복 제거(11.2절), 목록 대조의 이름·선택(12절), 뷰 상태 저장소의 폴더 키(13.8절).

**순서 비교를 쓰는 곳**: 자연 정렬의 마지막 동률 깨기(5절), 접힌 그룹 라벨의 중복 제거·정렬(13.1절), 인자 틀의 `{path}` 치환(15.2절).

### 0.2 사용자에게 보이는 문장부호 (코드 포인트)

| 쓰이는 곳 | 문자 | 코드 포인트 |
|---|---|---|
| 크기 그룹 라벨의 범위 (`0–10 KB`) | `–` en dash | U+2013 |
| 이름 그룹 라벨 `0-9` | `-` ASCII 하이픈 | U+002D |
| 오류 문구의 사유와 경로 사이 (` — `) | `—` em dash, 앞뒤 공백 | U+2014 |
| 상태표시줄 구분자 (` · `) | `·` 가운뎃점, 앞뒤 공백 | U+00B7 |
| `읽는 중…` 의 말줄임 | `…` | U+2026 |
| 한글 초성 라벨 (`ㄱ` 등) | 한글 호환 자모 | U+3131–U+314E |

(src/Grouping/FileItemGroups.cs:32,126-132 · src/Errors/LocationError.cs:82,85 · src/Formatting/StatusSummary.cs:13,64)

### 0.3 공통 실행 제약

- 저장소에 닿는 호출(디렉터리 열거, shell 아이콘·유형 조회, 파일 조작, 드라이브·여유 공간·알려진 폴더 조회, 설정·뷰 상태·즐겨찾기 저장소, 외부 도구 탐지·실행, 업데이트)은 전부 UI 스레드 밖에서 끝나야 하고 취소할 수 있어야 한다. 기준은 "얼마나 걸릴지 모르는 것"이다. (각 포트 주석: src/Enumeration/IFolderSource.cs:11-14 등)
- 이 절의 순수 함수들(비교·그룹·형식·분류·대조·백오프)은 시계·현재 문화권·현재 시간대·파일시스템을 스스로 읽지 않는다. 시각·시간대·문화권은 전부 인자로 받는다. 문화권·시간대 인자가 없으면(null) 예외다. (src/Formatting/SizeFormatter.cs:10-13, src/Formatting/TimestampFormatter.cs:8-12, src/Grouping/FileItemGroups.cs:15-17)

---

## 1. 위치 식별자 (LocationId)

### 1.1 종류

| 종류 | 만드는가 |
|---|---|
| `FileSystem` | 만든다. 로컬 드라이브 경로와 UNC 경로가 모두 이것이다. |
| `ShellKnownFolder` | 예약만 있고 만들지 않는다. |
| `ShellNamespace` | 예약만 있고 만들지 않는다. |

- UNC 경로도 종류는 `FileSystem` 이다. 차이는 "얼마나 걸릴지 모른다"는 점뿐이고, 그것은 `IsNetwork` 로 구분한다. (src/Locations/LocationId.cs:8-18,95-100 · tests/Locations/LocationIdTests.cs:73-78)
- 위치 식별자는 순수 값이다. 존재 여부를 확인하지 않는다. (src/Locations/LocationId.cs:71-74)

### 1.2 내부 표현 (Value)

| 경우 | Value 형식 | 예 |
|---|---|---|
| 로컬 | `\\?\` + `X:\` + 구성요소를 `\` 로 이음 | `\\?\C:\Users\me` |
| 드라이브 루트 | `\\?\X:\` (후행 `\` 유지) | `\\?\C:\` |
| UNC | `\\?\UNC\` + `server` + `\share\…` | `\\?\UNC\server\share\a` |
| 서버만 | `\\?\UNC\server` | `\\?\UNC\server` |

- 드라이브 루트만 후행 구분자를 남긴다. 그 밖에는 후행 구분자가 없다.
- **대소문자를 정규화하지 않는다.** 입력한 표기가 그대로 남는다. `c:\temp` 는 Value `\\?\c:\temp`, 표시형 `c:\temp` 다. 비교만 대소문자를 무시한다. (src/Locations/LocationId.cs:258 · 코드에서 유도)
- 구성요소를 다듬지 않는다. 앞뒤 공백·끝의 점이 있는 구성요소도 그대로 남는다(전체 입력의 앞뒤 공백만 잘라낸다). (src/Locations/LocationId.cs:176,235-255 · 코드에서 유도)

### 1.3 파싱 순서 (TryParse)

입력 문자열 하나를 받아 위치 또는 거부 사유를 낸다. 순서가 결과를 바꾼다. (src/Locations/LocationId.cs:166-311)

1. null·빈 문자열·공백뿐이면 `Empty`.
2. 앞뒤 공백을 잘라낸다(유니코드 공백 기준).
3. **UNC 판정을 구분자 정규화보다 먼저 한다.** 아래에서 "구분자"는 `\` 와 `/` 둘 다다.
   - 확장 접두사: 길이 4 이상이고 [0]·[1]이 구분자, [2]가 `?`, [3]이 구분자면 앞 4글자를 뗀다. 뗀 나머지가
     - `UNC` 와 같거나(대소문자 무시), 길이가 3보다 길고 `UNC` 로 시작하며(대소문자 무시) [3]이 구분자면 → UNC. 본문은 나머지의 5번째 글자부터(`UNC\` 뒤). 나머지가 정확히 `UNC` 면 본문은 빈 문자열.
     - 그 밖이면 로컬. 본문은 나머지 전체.
   - 확장 접두사가 아니고 길이 2 이상이며 [0]·[1]이 구분자면 → UNC. 본문은 앞 2글자를 뗀 나머지.
   - 둘 다 아니면 본문은 입력 전체.
4. 본문의 `/` 를 전부 `\` 로 바꾼다.
5. UNC 면 1.3.2 로 간다.

함정: `/` 를 먼저 `\` 로 바꾸지 않고 UNC 를 먼저 판정해야 한다. `//server/share` 를 먼저 바꾸면 드라이브 문자가 없어 상대 경로로 오분류된다. (src/Locations/LocationId.cs:181-182 · tests/Locations/LocationIdTests.cs:15-19)

함정: `\\?\C:\` 는 UNC 가 아니라 확장 접두사가 붙은 로컬 경로다. UNC 는 `\\?\UNC\server\share` 쪽이다. (src/Locations/LocationId.cs:187-188 · tests/Locations/LocationIdTests.cs:37-54)

#### 1.3.1 로컬 본문

1. 본문 길이가 3 미만이거나, [0]이 ASCII 영문자가 아니거나, [1]이 `:` 가 아니거나, [2]가 `\` 가 아니면 `RelativePath`. `C:`(드라이브 상대)·`C:docs`·`\docs`(루트 상대)·`docs` 가 여기 걸린다. 현재 디렉터리로 조용히 절대 경로를 만들지 않는다. (src/Locations/LocationId.cs:217-224)
2. **문자 검사를 `.`·`..` 해소보다 먼저 한다.** 검사 범위는 본문의 [2]부터 끝까지다(드라이브 문자 뒤의 `:` 는 검사에서 빠진다). 1.4 의 문자 분류를 쓴다. (src/Locations/LocationId.cs:226-232)
3. 본문 [3]부터를 `\` 로 나눠 구성요소를 만든다.
   - 빈 구성요소(중복·후행 구분자)와 `.` 는 버린다.
   - `..` 는 직전 구성요소를 하나 지운다. 지울 것이 없으면(루트) 그냥 버린다 — 루트에서 멈춘다.
   - 그 밖은 그대로 넣는다.
4. Value = `\\?\` + 본문 앞 3글자(`X:\`, 표기 그대로) + 구성요소를 `\` 로 이은 것.

#### 1.3.2 UNC 본문

1. 본문을 `\` 로 나눈다. 빈 구성요소와 `.` 는 버린다. `..` 는 **구성요소가 2개 이상일 때만** 마지막을 지운다 — 첫 구성요소(서버)는 지우지 않는다. 서버에서 멈춘다.
2. 남은 구성요소가 0개면 `NetworkPathIncomplete`. (`\\` 만 쓴 것은 오타가 아니라 덜 쓴 것이라 `RelativePath` 와 구분한다.)
3. **문자 검사를 해소 뒤에 한다.** 남은 구성요소를 `\` 로 이은 문자열 전체(서버 이름 포함)를 1.4 로 검사한다.
4. Value = `\\?\UNC\` + 남은 구성요소를 `\` 로 이은 것.

(src/Locations/LocationId.cs:263-311)

주의: 로컬은 해소 **전**, UNC 는 해소 **후**에 문자를 검사하므로 결과가 갈린다. `C:\a|b\..\c` 는 거부되고 `\\srv\a|b\..\c` 는 `\\?\UNC\srv\c` 로 받아들여진다. (코드에서 유도, 재현 안 함)

### 1.4 문자 분류 (경로)

문자열을 앞에서부터 훑어 **처음 만난** 문제 문자로 사유를 정한다. (src/Locations/LocationId.cs:458-475)

| 문자 | 사유 |
|---|---|
| `:` | `AlternateDataStream` (NTFS 대체 데이터 스트림 구분자) |
| `<` `>` `"` `\|` `?` `*`, 그리고 U+0000–U+001F (공백 U+0020 미만) | `InvalidCharacter` |
| 그 밖 | 문제 없음 |

- 먼저 만난 것이 이긴다. `C:\a*b:c` 는 `InvalidCharacter`, `C:\a:b*c` 는 `AlternateDataStream`. (코드에서 유도)
- `$`·공백·한글 등은 허용된다(`\\wsl$\Ubuntu\home` 통과).

### 1.5 거부 사유 (LocationParseError)

| 값 | 뜻 |
|---|---|
| `None` | 성공 |
| `Empty` | null·빈 문자열·공백뿐 |
| `RelativePath` | 드라이브 루트로 시작하지 않아 현재 디렉터리 없이 해소할 수 없음 |
| `AlternateDataStream` | 경로 본문에 `:` |
| `InvalidCharacter` | 쓸 수 없는 문자 |
| `NetworkPathIncomplete` | `\\` 로 시작하는데 서버 이름이 없음 |

실패하면 위치는 비어 있고(null) 사유만 온다. 사유별 사용자 문구는 Core 에 없다(17절). (src/Locations/LocationId.cs:23-44)

### 1.6 파싱 결과 표 (테스트 고정)

받아들여지는 입력 (tests/Locations/LocationIdTests.cs:15-98,243-275):

| 입력 | Value | DisplayPath |
|---|---|---|
| `//server/share` | `\\?\UNC\server\share` | `\\server\share` |
| `C:\a` | `\\?\C:\a` | `C:\a` |
| `\\?\C:\Users` | `\\?\C:\Users` | `C:\Users` |
| `\\?\UNC\server\share` | `\\?\UNC\server\share` | `\\server\share` |
| `\\server` | `\\?\UNC\server` | `\\server` |
| `\\server\share\a\b` | `\\?\UNC\server\share\a\b` | `\\server\share\a\b` |
| `\\server\share\` | `\\?\UNC\server\share` | `\\server\share` |
| `\\server\share\a\..\b` | `\\?\UNC\server\share\b` | `\\server\share\b` |
| `\\server\share\.\a` | `\\?\UNC\server\share\a` | `\\server\share\a` |
| `\\server\\share` | `\\?\UNC\server\share` | `\\server\share` |
| `//server/share/a` | `\\?\UNC\server\share\a` | `\\server\share\a` |
| `\\wsl$\Ubuntu\home` | `\\?\UNC\wsl$\Ubuntu\home` | `\\wsl$\Ubuntu\home` |
| `\\server\share\..\..\..` | `\\?\UNC\server` | `\\server` |
| `\\10.10.10.23\공유` | `\\?\UNC\10.10.10.23\공유` (종류 `FileSystem`) | `\\10.10.10.23\공유` |
| `C:\a\.\b\..\c` | `\\?\C:\a\c` | `C:\a\c` |
| `C:\a\..\..\..` | `\\?\C:\` | `C:\` |
| `C:\Temp\` | `\\?\C:\Temp` | `C:\Temp` |
| `C:\` | `\\?\C:\` | `C:\` |
| `C:/a/b` | `\\?\C:\a\b` | `C:\a\b` |

거부되는 입력 (tests/Locations/LocationIdTests.cs:23-27,152-163,201-239):

| 입력 | 사유 |
|---|---|
| `C:\a\b:stream` | `AlternateDataStream` |
| `\\server\sh\|are` | `InvalidCharacter` |
| `docs` | `RelativePath` |
| `C:` · `C:docs` · `\docs` | `RelativePath` |
| `""` · null · `"   "` | `Empty` |
| `C:\a<b` · `C:\a\|b` · `C:\a*b` | `InvalidCharacter` |
| `\\` · `\\\` · `//` · `\\?\UNC` · `\\?\UNC\` | `NetworkPathIncomplete` |

### 1.7 파생 속성

(src/Locations/LocationId.cs:95-164)

| 속성 | 규칙 |
|---|---|
| `IsNetwork` | Value 가 `\\?\UNC\` 로 시작(대소문자 무시) |
| `IsNetworkServer` | `IsNetwork` 이고 `\\?\UNC\` 뒤에 `\` 가 없음 (서버만 있음) |
| `Server` | 로컬이면 없음(null). UNC 면 `\\` + 첫 구성요소. 빈 문자열을 내지 않는다. |
| `DisplayPath` | UNC 면 `\\` + `\\?\UNC\` 뒤 전부. 로컬이면 Value 에서 `\\?\` 를 뗀 것. 주소줄에 되붙여 넣을 수 있는 형태다. |
| `Name` | 표시형이 `\` 로 끝나면(드라이브 루트) 표시형 그대로(`C:\`). 서버만 있는 UNC 면 표시형 그대로(`\\server`). 그 밖에는 표시형의 마지막 `\` 뒤. |

| 입력 | `IsNetworkServer` | `Server` | `Name` |
|---|---|---|---|
| `\\server` | true | `\\server` | `\\server` |
| `\\10.10.10.23` | true | `\\10.10.10.23` | `\\10.10.10.23` |
| `\\10.10.10.23\home` | false | `\\10.10.10.23` | `home` |
| `\\server\share` | false | `\\server` | `share` |
| `\\server\share\a` | false | `\\server` | `a` |
| `\\server\share\a\b` | false | `\\server` | `b` |
| `C:\` | false | 없음 | `C:\` |
| `C:\Temp` | false | 없음 | `Temp` |
| `C:\Temp\a.txt` | false | 없음 | `a.txt` |
| `C:\a\b` | false | 없음 | `b` |

(tests/Locations/LocationIdTests.cs:100-107,165-199,261-281)

### 1.8 부모 (TryGetParent)

(src/Locations/LocationId.cs:313-346)

- UNC: `\\?\UNC\` 뒤 문자열의 마지막 `\` 앞까지가 부모다. `\` 가 없으면(서버) 부모가 없다 — 그 위 "네트워크" 노드는 shell 네임스페이스라 위치 식별자로 담지 않는다.
- 로컬: 표시형이 `\` 로 끝나면(드라이브 루트) 부모가 없다. 아니면 마지막 `\` 앞까지인데, 그 위치가 2(=`X:` 바로 뒤)면 `X:\` 로 구분자를 남긴다.

| 위치 | 부모 |
|---|---|
| `C:\` | 없음 |
| `C:\Temp` | `\\?\C:\` |
| `C:\Temp\a\b` | `\\?\C:\Temp\a` |
| `\\server\share\a\b` | `\\server\share\a` |
| `\\server\share\a` | `\\server\share` |
| `\\server\share` | `\\server` |
| `\\server` | 없음 |

(tests/Locations/LocationIdTests.cs:109-125,283-304)

### 1.9 하위 이름 붙이기 (TryCombine / Combine)

`TryCombine(이름)` 은 거부 사유를 값으로 낸다. **사용자가 친 이름(이름 변경·새 폴더 등)에는 이것을 쓴다.** `Combine(이름)` 은 같은 규칙으로 판정하고 거부면 예외를 던진다 — 이미 파일시스템에 있는 이름을 붙일 때만 쓴다. 사용자가 친 이름에 예외 판본을 쓰면 잡을 곳이 없어 프로세스가 죽는다. (src/Locations/LocationId.cs:348-424)

판정 순서 (먼저 걸린 것이 사유):

| 순서 | 조건 | 사유 (`ChildNameError`) |
|---|---|---|
| 1 | null·빈 문자열·공백뿐 | `Empty` |
| 2 | `\` 또는 `/` 포함 | `Separator` (이름이 아니라 경로를 친 것) |
| 3 | 정확히 `.` 또는 `..` | `RelativeElement` |
| 4 | 1.4 의 문제 문자 포함 (`:` 포함) | `InvalidCharacter` (`:` 도 이것으로 접는다) |
| — | 그 밖 | `None` |

- 받아들이면 자식 Value = 부모 Value + (`\` 로 끝나면 없음, 아니면 `\`) + 이름. 이름을 다듬지 않는다(앞뒤 공백 그대로). 다시 정규화하지 않는다.
- 서버 위치에 붙이면 공유가 된다: `\\server` + `share` → `\\?\UNC\server\share`.
- 드라이브 루트에 붙여도 구분자가 겹치지 않는다: `C:\` + `x` → `\\?\C:\x`.
- `Combine` 의 예외 문구(개발자용, 사용자에게 보이지 않음): `하위 이름이 비어 있다.` / `하위 이름에 경로 구분자가 있다: '{이름}'` / `하위 이름이 상대경로 요소다: '{이름}'` / `하위 이름에 쓸 수 없는 문자가 있다: '{이름}'`.

| 부모 | 이름 | 결과 |
|---|---|---|
| `C:\Temp` | `x` | `\\?\C:\Temp\x` |
| `C:\` | `x` | `\\?\C:\x` |
| `\\server\share` | `a` | `\\?\UNC\server\share\a` |
| `\\server` | `share` | `\\?\UNC\server\share` |
| `C:\Temp` | `b.txt` · `보고서 2026.xlsx` · `a b` | 성공, 표시형 `C:\Temp\{이름}` |
| `C:\Temp` | `""` · `"   "` · null | `Empty` |
| `C:\Temp` | `a\b.txt` · `a/b.txt` | `Separator` |
| `C:\Temp` | `.` · `..` | `RelativeElement` |
| `C:\Temp` | `회의록 10:30.txt` · `무엇?.txt` · `a\|b.txt` | `InvalidCharacter` |
| `C:\Temp` | `a:b` · `a*b` | `Combine` 은 예외 |

(tests/Locations/LocationIdTests.cs:127-137,330-411)

### 1.10 동등성

- 종류가 같고 Value 가 대소문자 무시 비교로 같으면 같은 위치다. 해시도 같은 규칙으로 만든다. `\\?\C:\Temp` = `\\?\c:\temp`, `\\Server\Share\A` = `\\server\share\a`. (src/Locations/LocationId.cs:426-436 · tests/Locations/LocationIdTests.cs:139-150,306-328)
- UNC 와 로컬은 절대 같지 않다(`\\server\share` ≠ `C:\server\share`).
- null 과는 같지 않다.

---

## 2. 경로 조각 (주소줄 breadcrumb)

위치 하나를 주소줄 칸 목록으로 나눈다. 칸마다 `Name`(보이는 글자), `Path`(누르면 갈 곳의 표시형 경로), `IsFirst`(목록의 첫 칸인가)를 가진다. (src/Locations/PathSegments.cs:16-57)

- 문자열을 자르지 않고 **부모를 따라 올라가며** 만든다: 지금 위치부터 부모가 없을 때까지 (Name 에서 끝의 역슬래시를 전부 뗀 것, DisplayPath) 쌍을 모은 뒤 뒤집는다.
- 첫 칸(가장 위, 루트)만 `IsFirst` 가 참이다. 화면은 칸 **사이**에만 구분자를 그리므로 이것으로 앞 구분자 여부를 정한다.
- 드라이브 루트 칸: 보이는 글자는 `C:`, 경로는 `C:\` 다(`C:` 는 드라이브 상대라 파싱이 거부한다).
- 모든 칸의 `Path` 는 다시 파싱해 같은 위치가 된다.

| 위치 | Name | Path | IsFirst |
|---|---|---|---|
| `C:\Projects\flex-dir` | `C:` · `Projects` · `flex-dir` | `C:\` · `C:\Projects` · `C:\Projects\flex-dir` | 참 · 거짓 · 거짓 |
| `C:\` | `C:` | `C:\` | 참 |
| `\\server\share\a` (코드에서 유도) | `\\server` · `share` · `a` | `\\server` · `\\server\share` · `\\server\share\a` | 참 · 거짓 · 거짓 |

(tests/Locations/PathSegmentsTests.cs:24-77)

---

## 3. 파일 항목 모델과 속성 매핑

### 3.1 항목 (FileItem)

목록의 한 줄. 열거·정렬·표시·썸네일이 모두 이것을 본다. 표시용 문자열(`1.2 MB` 같은 것)은 담지 않는다. (src/Model/FileItem.cs:21-51)

| 필드 | 타입 | 뜻 |
|---|---|---|
| `Name` | 문자열 | 폴더 안의 이름 |
| `Location` | 위치 식별자 | 항목의 전체 위치 |
| `Size` | 64비트 정수 | 바이트. 폴더는 값이 무엇이든 표시·정렬에서 무시한다 |
| `ModifiedUtc` | 시각(오프셋 포함) | 수정 시각. 모르면 기본값(0001-01-01T00:00:00Z) |
| `Flags` | 비트 플래그 | 3.3 |

파생 값:

| 파생 | 규칙 |
|---|---|
| `IsDirectory` | `Directory` 플래그가 있음 |
| `Extension` | 디렉터리면 빈 문자열. 아니면 마지막 `.` 의 위치를 찾고, 없거나 위치가 0(선행 `.` 뿐)이면 빈 문자열, 있으면 그 뒤를 **소문자(불변 단순 매핑)**로. 점을 포함하지 않는다. |
| `NameWithoutExtension` | 같은 `.` 위치 앞까지. 확장자 구분 `.` 가 없으면 이름 전체. 대소문자는 원본 그대로. |
| `IsContentAccessRisky` | `Offline` 또는 `CloudPlaceholder` 플래그가 있음. 내용을 건드리면 클라우드 다운로드가 일어나는 항목이다. 썸네일·미리보기가 이 항목을 건너뛴다. |

| 이름 (파일) | Extension | NameWithoutExtension |
|---|---|---|
| `.bashrc` | `""` | `.bashrc` |
| `report.tar.gz` | `gz` | `report.tar` |
| `README` | `""` | `README` |
| `PHOTO.JPG` | `jpg` | `PHOTO` |
| `My.Folder` (디렉터리) | `""` | `My.Folder` |

(tests/Model/FileItemTests.cs:18-95)

함정: `Path.GetExtension` 류 표준 함수는 `.bashrc` 를 확장자 `bashrc` 로 본다. 쓰지 않는다. (src/Model/FileItem.cs:65-70)

- 이름이 바뀐 항목은 확장자를 **새 이름에서 다시 계산**해야 한다(12절). 유형 컬럼과 아이콘 캐시가 확장자를 키로 쓴다. (src/Enumeration/ListReconciler.cs:117-131)
- `IsContentAccessRisky` 판정: `Offline`·`CloudPlaceholder`·둘 다 → 참. `None`, `Hidden|System|ReparsePoint|Directory` → 거짓. (tests/Model/FileItemTests.cs:80-95)

### 3.2 플래그 (FileItemFlags)

| 플래그 | 비트 |
|---|---|
| `None` | 0 |
| `Directory` | 1<<0 |
| `Hidden` | 1<<1 |
| `System` | 1<<2 |
| `ReparsePoint` | 1<<3 |
| `Offline` | 1<<4 |
| `CloudPlaceholder` | 1<<5 |

(src/Model/FileItem.cs:9-19) 비트 값 자체는 내부 표현이며 직렬화되지 않는다(Core 범위 안에서는).

### 3.3 Win32 파일 속성 → 플래그

(src/Model/FileAttributeMapping.cs:9-55)

| Win32 속성 | 값 | 플래그 |
|---|---|---|
| `FILE_ATTRIBUTE_HIDDEN` | 0x00000002 | `Hidden` |
| `FILE_ATTRIBUTE_SYSTEM` | 0x00000004 | `System` |
| `FILE_ATTRIBUTE_DIRECTORY` | 0x00000010 | `Directory` |
| `FILE_ATTRIBUTE_REPARSE_POINT` | 0x00000400 | `ReparsePoint` |
| `FILE_ATTRIBUTE_OFFLINE` | 0x00001000 | `Offline` |
| `FILE_ATTRIBUTE_RECALL_ON_OPEN` | 0x00040000 | `CloudPlaceholder` |
| `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` | 0x00400000 | `CloudPlaceholder` |

- 두 recall 비트는 같은 뜻이라 하나의 플래그로 합친다(둘 다 있어도 `CloudPlaceholder` 하나).
- 그 밖의 비트(`ARCHIVE` 0x20, `NORMAL` 0x80, `NOT_CONTENT_INDEXED` 0x2000 등)는 버린다.
- 함정: 클라우드 자리표시자 비트는 `OFFLINE` 하나가 아니다. 셋을 다 봐야 한다.

(tests/Model/FileAttributeMappingTests.cs:13-57)

---

## 4. 숨김·시스템 항목 표시 규칙

- 보이는가 = `showHidden` 이 참이거나, 항목에 `Hidden` 도 `System` 도 없음. (src/Enumeration/ItemVisibility.cs:20-31)
- `Hidden` 과 `System` 을 **한 토글로 함께** 본다. 설정의 "숨김·시스템 파일 보기"(14절 `ShowHiddenItems`) 하나가 둘 다 연다. 탐색기처럼 "숨긴 항목"과 "보호된 운영 체제 파일"을 나누지 않는다.
- `ReparsePoint`·`Offline`·`CloudPlaceholder` 는 숨김이 아니다.
- 열거는 거르지 않고 전부 내준다. 무엇을 그릴지는 이 규칙이 정하고, **목록과 폴더 트리가 이 규칙 하나를 함께 쓴다.** 설정을 바꿔도 폴더를 다시 읽을 필요가 없다.

| 플래그 | showHidden=거짓 | showHidden=참 |
|---|---|---|
| `None` · `Directory` | 보임 | 보임 |
| `Hidden` · `System` · `Hidden\|System` · `Directory\|Hidden\|System` | 숨김 | 보임 |
| `ReparsePoint` · `Offline` · `CloudPlaceholder` | 보임 | 보임 |

(tests/Enumeration/ItemVisibilityTests.cs:31-61)

---

## 5. 자연 정렬 비교기 (NaturalStringComparer)

이름·확장자 비교에 쓰는 문자열 비교기. shell 의 `StrCmpLogicalW` 를 부르지 않으므로 탐색기와 미세한 순서 차이가 남는다 — 아래 표가 이 앱의 순서다. (src/Sorting/NaturalStringComparer.cs:3-145)

알고리즘:

1. 같은 참조(같은 문자열)면 0. null 은 null 이 아닌 것보다 앞이고 null 끼리는 같다.
2. 두 문자열을 앞에서부터 **런(run)** 단위로 번갈아 소비한다. 런은 "ASCII 숫자 `0`–`9` 의 최대 연속" 또는 "ASCII 숫자가 아닌 문자의 최대 연속"이다. 다른 문자 체계의 숫자(전각 숫자 등)는 문자 런에 속한다.
3. 양쪽 현재 위치가 둘 다 ASCII 숫자면 **숫자 런 비교**:
   - 각 런의 선행 `0` 을 뗀다. 남은 길이가 짧은 쪽이 작다. 길이가 같으면 자릿값(문자) 순서로 비교한다. 정수로 변환하지 않는다 — 20자리 이상도 넘치지 않는다.
   - 수치가 같으면 이 런은 동률(0)이다. 단, **처음으로** 수치는 같은데 원래 런 길이(선행 0 개수)가 다른 지점을 기억해 둔다: 원래 길이가 짧은 쪽이 작다(`img1` < `img001`). 두 번째 이후 지점은 기억하지 않는다.
4. 아니면 **문자 런 비교**: 양쪽 현재 위치에서 각자의 문자 런(한쪽이 숫자로 시작하면 그쪽 문자 런은 길이 0)을 떼어 대소문자 무시 비교(0.1절)로 비교한다. 런 전체를 하나의 문자열로 비교한다. 길이 0 인 런은 무엇보다 작으므로 **숫자가 문자보다 앞선다**(`file1` < `filea`).
5. 런 비교가 0 이 아니면 그 결과로 끝낸다.
6. 한쪽이 먼저 끝나면 짧은 쪽이 앞이다(`file` < `file2`).
7. 양쪽이 동시에 끝났고 3단계에서 기억한 선행 0 차이가 있으면 그것을 낸다. 표기 차이는 **마지막 수단**이다 — 뒤에 실제로 다른 내용이 있으면 그쪽이 먼저 결정한다(`img001b` < `img1c`).
8. 그래도 같으면 순서(ordinal) 비교로 끝낸다(대소문자만 다른 이름을 동률로 두지 않는다 — 대문자가 먼저). 이 마지막 동률 깨기만 UTF-16 코드 단위 순서(`CompareOrdinal`)다. 문자 런 비교는 코드 포인트 순서다.

반환값의 크기는 의미가 없고 부호만 쓴다.

| 작은 쪽 | 큰 쪽 | 고정하는 규칙 |
|---|---|---|
| `file2` | `file10` | 숫자 런은 수치로 |
| `a1b` | `a10b` | 가운데 숫자 런도 수치로 |
| `f99999999999999999999` | `f100000000000000000000` | 20자리 이상, 넘침 없음 |
| `f12345678901234567890` | `f12345678901234567891` | 같은 길이는 자릿값 |
| `f99999999999999999999` | `f0099999999999999999999` | 수치 같음 → 선행 0 적은 쪽 |
| `img1` | `img001` | 선행 0 적은 쪽 |
| `v0` | `v00` | 전부 0 인 런도 짧은 쪽 |
| `img001b` | `img1c` | 뒤 내용이 선행 0 차이를 이긴다 |
| `apple` | `Banana` | 문자 런은 대소문자 무시 |
| `file1` | `filea` | 숫자가 문자보다 앞 |
| `file` | `file2` | 짧은 접두가 앞 |
| `atmp` | `_tmp` | 대문자로 접는다, 언어별 정렬 아님 |
| `README` | `readme` | 대소문자만 다르면 순서 비교, 대문자 먼저 |

| 정렬 입력 | 결과 |
|---|---|
| `file10, file1, file20, file3, file2` | `file1, file2, file3, file10, file20` |
| `readme, README, ReadMe` | `README, ReadMe, readme` |

- 같은 문자열은 0(`file10.txt` = `file10.txt`). `readme` 와 `README` 는 0 이 아니다.
- 비교는 대칭이다(a<b 이면 b>a). 테스트가 양방향을 함께 본다.

(tests/Sorting/NaturalStringComparerTests.cs:14-165)

---

## 6. 항목 비교기 (FileItemComparer)

정렬 기준 하나 = (키, 내림차순 여부). 키는 `Name`·`Size`·`Type`·`Modified` 넷이고 Details 컬럼과 1:1 이다. 비교기는 기준 목록(앞에서부터 적용)과 "폴더 먼저" 여부(기본 참)를 받는다. 항목이 이미 들고 있는 값만 보고 파일시스템을 읽지 않는다. (src/Sorting/FileItemComparer.cs:8-106)

비교 순서:

1. 같은 항목이면 0. null 은 앞이고 null 끼리 같다.
2. **폴더 먼저**가 켜져 있고 한쪽만 폴더면 폴더가 앞이다. **내림차순과 무관하다** — 내림차순에서도 폴더는 위에 있다.
3. 기준을 앞에서부터 하나씩 비교한다. 결과의 부호만 쓰고, 그 기준이 내림차순이면 부호를 뒤집는다. 0 이 아니면 끝.
4. 모든 기준이 동률이면 **이름 오름차순**(자연 정렬)으로 끝낸다. 이 마지막 단계는 **방향을 뒤집지 않는다**(내림차순 기준이어도 동률은 이름 오름차순).

키별 비교:

| 키 | 비교 |
|---|---|
| `Name` | 이름을 자연 정렬 비교기로 |
| `Size` | 바이트 크기. **디렉터리는 0 으로 본다**(크기 필드 값 무시) |
| `Type` | 확장자(이미 소문자)를 자연 정렬 비교기로. 같으면 0 → 다음 기준, 없으면 이름 |
| `Modified` | 수정 시각을 **절대 시점(UTC)**으로 비교. 오프셋 표기는 무시 |

- 기준 목록이 비어 있으면 생성 시 예외(`정렬 기준이 비어 있다.`). 조용히 기본값으로 바꾸지 않는다.
- 기본 비교기 = 이름 오름차순 + 폴더 먼저.
- 알 수 없는 키는 예외.

| 입력 | 기준 | 결과 |
|---|---|---|
| `a.txt`, 폴더 `zz` | 이름↑ | `zz, a.txt` |
| `zz.txt`, 폴더 `aa` | 이름↓ | `aa, zz.txt` |
| 폴더 `a`, 폴더 `b`, `x.txt`, `y.txt` | 이름↓ | `b, a, y.txt, x.txt` |
| `big.bin`(9000), 폴더 `folder`, `small.bin`(1) | 크기↓ | `folder, big.bin, small.bin` |
| 폴더 `m`, `a.txt`, `z.txt` | 이름↑, 폴더 먼저 끔 | `a.txt, m, z.txt` |
| `file10.txt, file2.txt, file1.txt` | 이름↑ | `file1.txt, file2.txt, file10.txt` |
| `b.txt`(100), `a.txt`(100), `c.txt`(500) | 크기↓, 이름↑ | `c.txt, a.txt, b.txt` |
| `a.txt`(100), `b.txt`(100) | 크기↑, 이름↓ | `b.txt, a.txt` |
| `z.txt`(10), `a.txt`(10) | 크기↑ | `a.txt, z.txt` |
| `z.txt`(10), `a.txt`(10) | 크기↓ | `a.txt, z.txt` (동률 깨기는 오름차순) |
| `tiny.bin`(1), 폴더 `folder`(크기 999999) | 크기↑, 폴더 먼저 끔 | `folder, tiny.bin` |
| 폴더 `z`(1), 폴더 `a`(900) | 크기↑ | `a, z` |
| `b.bin`(2), `a.bin`(30) | 크기↑ | `b.bin, a.bin` |
| `a.txt`, `z.doc` | 유형↑ | `z.doc, a.txt` |
| `z.txt, a.txt, m.txt` | 유형↑ | `a.txt, m.txt, z.txt` |
| `a.part10`, `b.part2` | 유형↑ | `b.part2, a.part10` |
| `z.TXT`, `a.txt` | 유형↑ | `a.txt, z.TXT` |
| `new.txt`(+1h), `old.txt`(-1h) | 수정↑ / 수정↓ | `old, new` / `new, old` |
| `file10.txt, file2.txt`, 폴더 `sub` | 기본 | `sub, file2.txt, file10.txt` |

(tests/Sorting/FileItemComparerTests.cs:17-243)

---

## 7. 그룹화 (Details 그룹 헤더)

### 7.1 원리

- 그룹 기준은 정렬 키와 같은 열거(`Name`·`Size`·`Type`·`Modified`)를 쓰거나 없음(그룹화 꺼짐)이다.
- 그룹 경계는 **정렬된 목록에서 이웃한 항목의 라벨이 다를 때**로만 잡는다. 그룹마다 별도 순서 번호를 두지 않는다.
- 같은 그룹이 반드시 붙어 있도록, 그룹 기준을 정렬의 **1차 기준으로 앞세운다**(7.3).
- 불변식: 정렬된 목록에서 같은 라벨은 한 덩이로 붙어 있어야 한다(같은 헤더가 두 자리에 나오지 않는다). 아래 라벨 규칙은 이 불변식을 지키도록 정해졌다. (tests/Grouping/FileItemGroupsTests.cs:142-184)

### 7.2 라벨 (LabelOf)

입력: 항목, 그룹 기준, "지금" 시각, 시간대. (src/Grouping/FileItemGroups.cs:41-166)

- **폴더는 기준과 무관하게 `폴더`** 한 그룹이다(폴더 먼저 정렬 때문에, 폴더를 나누면 같은 라벨이 폴더 구간과 파일 구간에 두 번 나온다).
- 파일은 기준별로:

**이름** — 이름의 첫 UTF-16 코드 단위로:

| 첫 글자 | 라벨 |
|---|---|
| ASCII 숫자 `0`–`9` | `0-9` (ASCII 하이픈) |
| 한글 음절 U+AC00 `가` – U+D7A3 `힣` | 초성을 기본 자음으로 접은 호환 자모 (아래 표) |
| 그 밖 | 그 글자를 대문자(불변 단순 매핑)로 한 글자. 기호도 그 글자 자체(`_`, `(`, `#`) — "기타"로 묶지 않는다 |

초성 표: 인덱스 = (코드 − 0xAC00) / 588 (정수 나눗셈), 인덱스 0–18 → `ㄱㄱㄴㄷㄷㄹㅁㅂㅂㅅㅅㅇㅈㅈㅊㅋㅌㅍㅎ`. 즉 ㄲ→ㄱ, ㄸ→ㄷ, ㅃ→ㅂ, ㅆ→ㅅ, ㅉ→ㅈ 으로 접는다. 자연 정렬에서 `가`…`깋` 다음에 바로 `까` 가 오므로 ㄱ 과 ㄲ 은 한 덩이가 된다(7.1 불변식).

**크기** — 1024 기반:

| 크기 (바이트) | 라벨 |
|---|---|
| ≤ 0 | `0 KB` |
| < 10×1024 | `매우 작음 (0–10 KB)` |
| < 100×1024 | `작음 (10–100 KB)` |
| < 1024×1024 | `보통 (100 KB–1 MB)` |
| < 16×1024×1024 | `큼 (1–16 MB)` |
| < 128×1024×1024 | `매우 큼 (16–128 MB)` |
| 그 이상 | `거대 (128 MB 이상)` |

범위의 `–` 는 en dash(U+2013)다.

**유형** — 확장자가 비었으면 `확장자 없음`, 아니면 확장자를 대문자로(`png` → `PNG`, `report.tar.gz` → `GZ`). shell 의 유형 이름을 쓰지 않는다 — 정렬이 확장자로 비교하고, 유형 이름은 비동기로 늦게 도착해 그룹이 흔들린다.

**수정한 날짜** — 수정 시각과 "지금"을 둘 다 인자 시간대로 바꾼 뒤 **날짜 부분만** 비교한다.
- `today` = 지금의 날짜. `thisWeek` = 오늘이 속한 주의 **월요일**(today − ((요일번호 + 6) mod 7)일, 요일번호는 일=0 … 토=6).
- 위에서부터 처음 맞는 것:

| 조건 (수정 날짜 ≥ …) | 라벨 |
|---|---|
| today (미래 포함) | `오늘` |
| today − 1일 | `어제` |
| thisWeek | `이번 주` |
| thisWeek − 7일 | `지난주` |
| 이번 달 1일 | `이번 달` |
| 지난달 1일 | `지난달` |
| 올해 1월 1일 | `올해` |
| 그 밖 | `오래 전` |

- 경계가 앞 경계보다 뒤인 구간은 그냥 빈다(월초 첫 주의 `이번 달` 이 그렇다). 순서는 단조라 헤더가 겹치지 않는다.
- 미래 시각(시계 어긋남·네트워크)은 `오늘` 이다.

테스트 고정 (지금 = 2026-08-06 12:00 UTC, 목요일, 시간대 UTC):

| 수정 날짜 (09:00 UTC) | 라벨 |
|---|---|
| 2026-08-06 | `오늘` |
| 2026-08-07 | `오늘` |
| 2026-08-05 | `어제` |
| 2026-08-03 | `이번 주` |
| 2026-08-02 · 2026-07-27 | `지난주` |
| 2026-07-26 · 2026-07-01 | `지난달` (이번 달 구간은 비어 있음) |
| 2026-06-30 · 2026-01-01 | `올해` |
| 2025-12-31 | `오래 전` |

그 밖의 테스트 고정: `apple.txt`·`Apple.txt` → `A`, `zebra.txt` → `Z`; `3장.txt`·`10.txt`·`007.bin` → `0-9`; `가나다.txt`·`까치.txt` → `ㄱ`, `나비.txt` → `ㄴ`, `하늘.txt` → `ㅎ`; `_temp.txt` → `_`, `(1).txt` → `(`, `#tag.txt` → `#`; 크기 0 → `0 KB`, 1 → `매우 작음 (0–10 KB)`, 10239 → `매우 작음 (0–10 KB)`, 10240 → `작음 (10–100 KB)`, 102400 → `보통 (100 KB–1 MB)`, 1048576 → `큼 (1–16 MB)`, 16777216 → `매우 큼 (16–128 MB)`, 134217728 → `거대 (128 MB 이상)`; `a.PNG`·`b.png` → `PNG`; `Makefile`·`.bashrc` → `확장자 없음`. (tests/Grouping/FileItemGroupsTests.cs:27-140)

### 7.3 그룹 기준을 정렬 앞에 붙이기 (WithGroupKey)

(src/Grouping/FileItemGroups.cs:69-98)

- 그룹 기준이 없으면 정렬 목록을 **그대로** 돌려준다(그룹화가 꺼져 있으면 목록 경로가 그룹화 이전과 똑같다).
- 있으면 `[(그룹 키, 방향), …원래 정렬]`. 방향은 원래 정렬 목록에서 **처음 만나는 같은 키의 방향**을 따르고, 없으면 오름차순. 따라서 헤더의 방향 표시와 그룹 순서가 일치한다. 원래 목록의 같은 키는 지우지 않는다.

| 정렬 | 그룹 | 결과 |
|---|---|---|
| `[크기↓]` | 없음 | 같은 목록 |
| `[이름↑]` | 유형 | `[유형↑, 이름↑]` |
| `[크기↓]` | 크기 | `[크기↓, 크기↓]` |

(tests/Grouping/FileItemGroupsTests.cs:186-217)

---

## 8. 표시 형식 — 크기, 날짜, 상태표시줄

### 8.1 크기 (SizeFormatter)

크기 컬럼 문자열. **1024 기반**이다(SI 1000 이면 탐색기와 같은 파일이 다른 크기로 보인다). (src/Formatting/SizeFormatter.cs:15-53)

- 음수는 예외(계산 실패의 신호). 문화권이 없으면 예외.
- 1 MiB(1048576) 미만: KB = ⌈바이트 / 1024⌉ (**올림**, 1바이트도 `1 KB`, 0 은 `0 KB`), 문화권의 천 단위 구분 정수 형식(`N0`) + ` KB`.
- 1 GiB(1073741824) 미만: MB, 이상: GB. 값 = 바이트 / 단위를 **소수 1자리 반올림**(0.5 는 0 에서 먼 쪽으로), 십진 고정소수(정밀도 손실 없음)로 계산, 문화권 형식 `N1`(천 단위 구분 + 소수 1자리) + ` MB`/` GB`. 올림이 아니다 — 1바이트 초과가 `1.1 MB` 로 튀면 안 된다.
- 단위는 **반올림 전에** 고른다. 그래서 `1,024.0 MB` 가 나올 수 있다. TB 단위는 없다.
- 폴더: 빈 문자열(크기 필드 무시). 빈 파일은 `0 KB`(빈 문자열 아님 — 폴더와 구별).

| 바이트 | 결과 (불변 문화권) |
|---|---|
| 0 | `0 KB` |
| 1 · 1023 · 1024 | `1 KB` |
| 1025 | `2 KB` |
| 1048575 | `1,024 KB` |
| 1048576 | `1.0 MB` |
| 1048577 | `1.0 MB` |
| 1572864 | `1.5 MB` |
| 1073741823 | `1,024.0 MB` |
| 1073741824 | `1.0 GB` |
| 1610612736 | `1.5 GB` |
| `long` 최댓값 | ` GB` 로 끝남 (계산상 `8,589,934,592.0 GB`, 코드에서 유도) |
| −1 · `long` 최솟값 | 예외 |

- ko-KR 도 `1048575` → `1,024 KB`, `1073741823` → `1,024.0 MB`.
- 폴더 `Photos`(크기 0 이든 4096 이든) → `""`. 파일 1572864 → `1.5 MB`. 빈 파일 → `0 KB`.

(tests/Formatting/SizeFormatterTests.cs:18-122)

### 8.2 수정한 날짜 (TimestampFormatter)

(src/Formatting/TimestampFormatter.cs:14-42)

- 입력: UTC 시각, 시간대, 문화권. 시간대·문화권이 없으면 예외.
- 시각이 기본값(절대 시점이 0001-01-01T00:00:00Z)이면 **빈 문자열**. 모르는 시각(네트워크 공유)을 `0001-01-01` 로 그리지 않는다. 함정: 기본값에 시간대를 적용하면 표현 범위를 넘어 예외가 나는 자리이기도 하다.
- 그 밖: 시간대로 바꾼 뒤 `문화권의 짧은 날짜 패턴` + 공백 하나 + `문화권의 짧은 시간 패턴`. 범용 `"g"` 형식에 맡기지 않는다. 초는 나오지 않는다(140px 컬럼·24px 행에서 잘리지 않게).

테스트 고정 (UTC 2026-08-03 15:30:47, 불변 문화권 = 날짜 `MM/dd/yyyy`, 시간 `HH:mm`):

| 시간대 | 결과 |
|---|---|
| +09:00 | `08/04/2026 00:30` (날짜가 넘어감) |
| −05:00 | `08/03/2026 10:30` |
| UTC | `08/03/2026 15:30` |
| 기본값 시각, 아무 시간대 | `""` |

- 불변·ko-KR 어느 쪽이든 결과에 초(`47`)가 없다. 불변과 ko-KR 결과는 서로 다르다. ko-KR 결과는 그 문화권의 짧은 날짜 패턴 + 공백 + 짧은 시간 패턴과 같다(구체 문자열은 테스트가 고정하지 않는다).

(tests/Formatting/TimestampFormatterTests.cs:20-125)

### 8.3 상태표시줄 (StatusSummary)

(src/Formatting/StatusSummary.cs:11-72) 개수는 문화권의 천 단위 구분 정수 형식(`N0`). 크기는 8.1 을 그대로 쓴다(같은 창 안에서 1024 기반과 SI 가 섞이지 않게). 구분자는 ` · `(U+00B7, 앞뒤 공백) 하나로 통일한다. 문화권이 없으면 예외.

| 함수 | 형식 | 예 |
|---|---|---|
| 항목 수 | `항목 {개수}개` | `항목 232개`, `항목 1,204개`, `항목 0개` |
| 선택 | 선택 0개면 "항목 수"와 같은 문자열. 아니면 `{전체}개 중 {선택}개 선택 · {선택 크기}` | `232개 중 3개 선택 · 1.2 MB` |
| 열거 중 | `항목 {지금까지}개 읽는 중…` (U+2026) | `항목 1,204개 읽는 중…` |
| 빈 폴더 | `빈 폴더` | |
| 여유 공간 | `여유 공간 {크기}` | `여유 공간 213.0 GB` |

- 0 개도 `항목 0개` 를 낸다. "빈 폴더" 문구를 고르는 것은 호출자다.
- 선택 크기 0 → `0 KB` (칸을 비우지 않는다): `10개 중 2개 선택 · 0 KB`.
- `12,345개 중 1,204개 선택 · 1 KB` (두 개수 모두 천 단위 구분).
- 선택 문자열의 구분자는 정확히 하나. 항목 수 문자열에는 구분자가 없다.
- 열거 중 문자열은 완료 문자열과 다르다(지금 개수가 최종이 아님을 알린다).
- 여유 공간은 상태표시줄 오른쪽 끝에 붙는다. `213×1024³` → `여유 공간 213.0 GB`.
- 오류 문구는 여기서 만들지 않는다(9절).

(tests/Formatting/StatusSummaryTests.cs:18-161)

---

## 9. 오류 분류 · Win32 오류 코드 · 사용자 문구

### 9.1 분류 (LocationErrorKind)

경로 문제와 권한 문제를 구분하는 것이 목적이다. (src/Errors/LocationError.cs:9-36)

| 분류 | 뜻 |
|---|---|
| `None` | 오류 아님 |
| `AccessDenied` | 권한 문제 — 경로는 맞다 |
| `NotFound` | 경로·파일이 없다 |
| `DeviceNotReady` | 드라이브가 준비되지 않았다(빈 카드 리더 등) |
| `Sharing` | 다른 프로세스가 잠갔다 |
| `CredentialConflict` | 같은 서버에 다른 자격 증명으로 이미 연결돼 있다. 비밀번호를 고쳐도 안 되고 기존 세션을 끊어야 한다. `AccessDenied` 로 접지 않는다. |
| `Unknown` | 그 밖 |

### 9.2 Win32 코드 → 분류

디렉터리 열거(`FindFirstFileExW`) 경로에서 오는 코드에 쓴다. 실물에서 본 코드만 넣었고 나머지는 `Unknown` 이다. (src/Errors/Win32ErrorMapping.cs:23-65)

| 코드 | 이름 | 분류 |
|---|---|---|
| 0 | `ERROR_SUCCESS` | `None` |
| 2 | `ERROR_FILE_NOT_FOUND` | `NotFound` |
| 3 | `ERROR_PATH_NOT_FOUND` | `NotFound` |
| 5 | `ERROR_ACCESS_DENIED` | `AccessDenied` |
| 15 | `ERROR_INVALID_DRIVE` | `NotFound` |
| 19 | `ERROR_WRITE_PROTECT` | `AccessDenied` |
| 21 | `ERROR_NOT_READY` | `DeviceNotReady` |
| 32 | `ERROR_SHARING_VIOLATION` | `Sharing` |
| 53 | `ERROR_BAD_NETPATH` (없는 서버) | `NotFound` |
| 67 | `ERROR_BAD_NET_NAME` (없는 공유) | `NotFound` |
| 1219 | `ERROR_SESSION_CREDENTIAL_CONFLICT` | `CredentialConflict` |
| 1314 | `ERROR_PRIVILEGE_NOT_HELD` | `AccessDenied` |
| 그 밖 전부 (예: 1223 `ERROR_CANCELLED`, 87, −1, `int` 최대·최소, 1326 `ERROR_LOGON_FAILURE`, 1311 `ERROR_NO_LOGON_SERVERS`, 1231 `ERROR_NETWORK_UNREACHABLE`, 1232 `ERROR_HOST_UNREACHABLE`) | | `Unknown` |

- 성공(0)만 `None` 이다. 취소(1223)는 오류 분류가 아니라 취소 토큰의 일이라 `Unknown` 으로 둔다.
- 순수 함수다(주변 상태를 읽지 않는다).
- 함정: 없는 공유(67)는 즉시, 없는 서버(53)는 약 42초 걸려 돌아온다(실측).
- 공유 목록 열거(`WNetOpenEnum`, mpr.dll)는 다른 호출 경로라 자기 코드 표를 따로 가진다(이 영역 밖, 17절).

(tests/Errors/Win32ErrorMappingTests.cs:14-81)

### 9.3 위치 오류 문구 (상태표시줄 한 줄)

형식: `{사유 문구} — {표시형 경로}` (` — ` 는 U+2014 앞뒤 공백). 경로는 내부 표현(`\\?\…`)이 아니라 표시형을 그대로(자르거나 다듬지 않고) 쓴다. (src/Errors/LocationError.cs:46-86)

| 분류 | 사유 문구 |
|---|---|
| `AccessDenied` | `액세스가 거부되었습니다` |
| `NotFound` | `경로를 찾을 수 없습니다` |
| `DeviceNotReady` | `드라이브가 준비되지 않았습니다` |
| `Sharing` | `다른 프로그램이 사용 중입니다` |
| `CredentialConflict` | `다른 자격 증명으로 이미 연결돼 있습니다` |
| `Unknown` | `열 수 없습니다` |
| `None` | 예외 (오류가 아닌 것을 설명하라는 호출은 버그) |
| 정의되지 않은 값 | 예외 |

- **자격 증명 충돌 + 네트워크 위치**만 경로 대신 명령을 붙인다: `다른 자격 증명으로 이미 연결돼 있습니다 — net use {서버} /delete 후 다시 여세요`. `{서버}` 는 공유가 아니라 **서버**(`\\10.10.10.23`)다 — SMB 세션은 서버 단위로 하나라서 `net use \\server\share\sub /delete` 는 실패한다. 명령은 사용자가 그대로 치는 원문이라 번역하지 않는다.
- 자격 증명 충돌인데 로컬 위치면(호출자 버그) 일반 형식으로 떨어진다: `다른 자격 증명으로 이미 연결돼 있습니다 — C:\Temp`.
- 위치가 없으면 예외.
- 문구는 한국어만 쓴다. 사유 부분에 ASCII 영문자가 없다. 유일한 예외가 `net use … /delete` 명령이다.
- 여섯 분류의 문구는 서로 다르다.

| 분류 | 위치 | 결과 |
|---|---|---|
| `AccessDenied` | `C:\Windows\System32\config` | `액세스가 거부되었습니다 — C:\Windows\System32\config` |
| `NotFound` | `C:\Temp\gone` | `경로를 찾을 수 없습니다 — C:\Temp\gone` |
| `DeviceNotReady` | `E:\` | `드라이브가 준비되지 않았습니다 — E:\` |
| `Sharing` | `C:\Temp\report.xlsx` | `다른 프로그램이 사용 중입니다 — C:\Temp\report.xlsx` |
| `Unknown` | `C:\Temp` | `열 수 없습니다 — C:\Temp` |
| `CredentialConflict` | `\\10.10.10.23` | `다른 자격 증명으로 이미 연결돼 있습니다 — net use \\10.10.10.23 /delete 후 다시 여세요` |
| `CredentialConflict` | `\\10.10.10.23\home\sub` | (위와 같음) |
| `CredentialConflict` | `C:\Temp` | `다른 자격 증명으로 이미 연결돼 있습니다 — C:\Temp` |
| `NotFound` | `C:\사진\2026 여름\a.jpg` | `… — C:\사진\2026 여름\a.jpg` 로 끝남 |

(tests/Errors/LocationErrorTests.cs:20-232)

### 9.4 위치 접근 실패 (LocationAccessException)

열거·탐색·조작 계층이 실패를 알리는 수단. 담는 것: 분류, 위치, 원본 Win32 코드(없으면 0 — 상위 계층이 분류만 알고 낼 때). 메시지는 9.3 문구와 같다(내부 표현이 새지 않는다). 분류가 `None` 이거나 위치가 없으면 만들 수 없다(예외). 오류 뒤 이전 경로로 되돌릴지는 여기서 정하지 않는다 — 경로는 그대로 두는 것이 탐색 정책의 일이다. (src/Errors/LocationAccessException.cs:13-36 · tests/Errors/LocationAccessExceptionTests.cs:20-80)

### 9.5 외부 도구 실행 실패 문구

폴더 오류 문구(9.3)를 재사용하지 않는다 — "경로를 찾을 수 없습니다"는 사용자가 자기 폴더가 사라진 줄 알게 만든다. `{도구}` 는 `VS Code`·`Windows Terminal` 처럼 무엇을 열려다 실패했는지다. 마침표로 끝나지 않는다. (src/Tools/ExternalToolMessages.cs:13-36)

| 분류 | 문구 |
|---|---|
| `NotFound` | `{도구} 을(를) 찾을 수 없습니다` |
| `AccessDenied` | `{도구} 을(를) 실행할 권한이 없습니다` |
| `DeviceNotReady` · `Sharing` · `CredentialConflict` · `Unknown` | `{도구} 을(를) 열지 못했습니다` |
| `None` 또는 정의되지 않은 값 | 예외 |

(tests/Tools/ExternalToolMessagesTests.cs:15-58)

---

## 10. 열거 세션 (점진 표시 · 배치 · 취소)

한 페인의 폴더 열거를 관리한다. 새 열거를 시작하면 이전 것을 취소하고, 이전 폴더의 항목이 새 폴더 목록에 섞이지 않게 **세대 번호**로 격리한다. 열거를 잠금으로 감싸지 않는다 — 네트워크 경로에서 초 단위로 걸리는 동안 새 시작이 막히면 폴더 전환 자체가 멈춘다. (src/Enumeration/EnumerationSession.cs:9-231)

### 10.1 시작 (Start)

1. 세대 번호를 원자적으로 1 올린다(처음 시작이 세대 1). **세대를 먼저 올린다** — 취소가 먼저 보이면 이전 실행이 아직 낡지 않은 상태에서 실패를 만나 그 오류를 소비자에게 올릴 수 있다.
2. 새 실행(폴더, 그 세대)을 만들어 "현재 실행"으로 바꿔 끼운다.
3. 이전 실행을 취소한다. **반환하기 전에** 취소한다 — 호출자가 새 목록을 채우기 시작할 때 이전 열거는 이미 접혀 있다.
4. 새 실행을 돌려준다.

- 실행이 **낡았다** = 실행의 세대 ≠ 세션의 현재 세대.

### 10.2 배치 소비 (BatchesAsync)

1. 실행은 **한 번만** 소비할 수 있다. 이미 소비 중이거나 끝났거나 세션이 접었으면 아무것도 내지 않고 끝난다.
2. 시작 시점에 이미 낡았으면 **열거를 시작조차 하지 않는다**(떠난 폴더에 I/O 를 걸지 않는다).
3. 세션 취소와 소비자 취소를 묶은 토큰으로 폴더 소스(16절 `IFolderSource`)의 스트림을 연다.
4. 배치 크기: **첫 배치 1개**(첫 항목을 최대한 빨리 보인다), **이후 256개씩**. 시간으로 끊지 않고 항목 수로만 끊는다(시간 기반 플러시는 배치 경계를 실행 속도에 묶는다).
5. 항목을 받을 때마다 배치에 넣고, 배치가 목표 크기에 닿으면:
   - 그 순간 낡았으면 **받아둔 항목을 버리고** 조용히 끝낸다(섞인 목록은 되돌릴 수 없다).
   - 아니면 배치를 낸다.
6. 스트림이 끝나면 남은 항목을 마지막 배치로 낸다. 단, 0개면 내지 않고, 조용히 접힌 경우나 낡은 경우에도 내지 않는다. 빈 폴더는 배치가 하나도 없다.
7. 다음 항목을 기다리는 중 생긴 일:

| 일어난 일 | 결과 |
|---|---|
| 취소 예외인데 **소비자 토큰은 취소되지 않음** (세션이 접음 — 새 시작 또는 세션 정리) | 조용히 끝남. 남은 항목 버림. 예외 없음(취소 예외도 아님) |
| 위치 접근 실패인데 실행이 **낡음** | 조용히 끝남(떠난 폴더의 실패를 새 폴더 오류로 표시하지 않는다) |
| 위치 접근 실패인데 실행이 현재 | 소비자에게 그대로 전달 |
| 소비자 토큰이 취소됨 | 취소 예외가 소비자에게 나감 |
| 그 밖의 예외(계약 위반) | 낡았든 아니든 그대로 전달 |

8. 어떻게 끝나든 실행을 "끝남"으로 표시하고 완료를 알린다. 완료 알림을 기다리는 쪽의 후속 처리는 알리는 스레드(열거를 미는 소비자 스레드)에서 이어 돌리지 않는다.

### 10.3 세션 정리 (DisposeAsync)

- 현재 실행이 없으면 바로 끝.
- 있으면 취소하고 그 실행이 끝날 때까지 기다린다. 소비가 시작되지 않은 실행은 즉시 "끝남"으로 표시해 기다리지 않는다 — 뒤늦게 소비를 시작해도 아무것도 내지 않는다.
- 정리 중 소비자 쪽에서는 예외가 나지 않는다.

함정: 취소 신호원을 정리(dispose)하지 않는다. 실행 완료와 새 시작의 취소가 경합하면 이미 정리된 신호원에 취소가 들어가 폴더 전환 경로에서 예외가 터진다. (src/Enumeration/EnumerationSession.cs:92-95)

### 10.4 테스트 고정

| 상황 | 결과 |
|---|---|
| 항목 3개 | 배치 크기 `[1, 2]`, 순서 `file0, file1, file2` 그대로 |
| 항목 300개 | `[1, 256, 43]` |
| 빈 폴더 | 배치 없음 |
| 시작 두 번 | 두 번째 세대 = 첫 세대 + 1, 첫 실행은 낡음, 두 번째는 아님. 첫 실행의 세대 = 그때의 세션 세대 |
| 첫 배치(1개)를 받은 뒤 다른 폴더 시작 | 첫 실행의 다음 배치 요청이 "끝"으로 답함 |
| 소비 전에 다른 폴더 시작 | 첫 실행은 배치 없이 끝남 |
| 위와 같이 넘긴 뒤 | 폴더 소스가 취소를 1번 이상 관측함(소비만 멈춘 것이 아니라 열거가 취소됨) |
| 현재 실행에서 항목 1개 뒤 `AccessDenied` 실패 | 소비자에게 `AccessDenied` 위치 접근 실패 |
| 같은 실패가 낡은 실행에서 | 조용히 끝남 |
| 항목 300개를 항목당 20ms 로 내는 중 세션 정리 | 소비가 예외 없이 끝나고 받은 항목 < 300 |

(tests/Enumeration/EnumerationSessionTests.cs:23-237)

---

## 11. 외부 변경 — 변경 알림 · 변경 묶음 · 감시 백오프

### 11.1 변경 알림 (FolderChange)

| 종류 | `Name` | `OldName` |
|---|---|---|
| `Added` | 폴더 안의 이름 | 없음 |
| `Removed` | 〃 | 없음 |
| `Changed` | 〃 | 없음 |
| `Renamed` | 새 이름 | 옛 이름 |
| `Overflow` | 빈 문자열 | 빈 문자열 |

- 이름은 전체 경로가 아니라 감시 폴더 안의 이름이다.
- `Overflow` = 감시 버퍼가 넘쳐 개별 이벤트가 유실됨. 소비자는 **전체 새로고침**으로 간다. `Changed` 로 흉내 내지 않는다.
- 값 동등성: 종류·이름·옛 이름이 같으면 같다(소비자가 같은 변경을 접을 때 쓴다).

(src/Watching/FolderChange.cs:6-46 · tests/Watching/FolderChangeTests.cs:19-68)

### 11.2 변경 묶음 (ChangeBatch.From)

감시 알림 묶음을 "무엇을 다시 읽고 무엇을 빼야 하는가"로 번역하는 순수 함수. 얼마나 모아서 처리할지(디바운스)는 소비자 정책이고, 그것은 이 함수에 넘길 묶음을 어떻게 끊느냐로 나타난다. (src/Enumeration/ChangeBatch.cs:22-107)

출력: `NeedsRefresh`(다시 읽을 이름), `Removals`(뺄 이름), `Renames`(옛→새, 순서 있음), `RequiresFullRefresh`.

규칙:

1. 묶음 안에 `Overflow` 가 **하나라도** 있으면 나머지를 전부 지우고 `RequiresFullRefresh = 참`, 세 목록은 빈다(유실 때문에 어차피 불완전하다).
2. 이름별 최종 상태는 **마지막 알림**이 정한다. 이름 비교는 대소문자 무시.
   - `Added`·`Changed` → 갱신 대상.
   - `Removed` → 제거 대상.
   - `Renamed` → **새 이름**을 갱신 대상으로(확장자·유형·아이콘이 바뀐다). 옛 이름이 있으면(비어 있지 않으면) `(옛, 새)` 를 이름 변경 목록에 넣는다 — 같은 `(옛, 새)` 쌍(대소문자 무시)은 한 번만. **옛 이름은 제거 대상에 넣지 않는다**(제거로 처리하면 선택이 풀린다). 옛 이름이 없거나 빈 `Renamed` 는 새 이름 갱신만 한다.
3. 같은 이름은 한 번으로 합친다. 순서는 **처음 등장한 순서**, 표기도 처음 본 표기.
4. `NeedsRefresh` = 처음 등장 순서 중 최종 상태가 제거가 아닌 이름, `Removals` = 최종 상태가 제거인 이름.
5. 이름 변경 목록은 들어온 순서를 지킨다(`a→b`, `b→c` 사슬은 순서대로 적용해야 맞는다).
6. 알 수 없는 종류는 예외.

| 입력 | NeedsRefresh | Removals | Renames | 전체 |
|---|---|---|---|---|
| Added `new.txt`, Changed `old.txt` | `new.txt, old.txt` | (빔) | (빔) | 아니오 |
| Removed `gone.txt` | (빔) | `gone.txt` | (빔) | 아니오 |
| (빈 묶음) | (빔) | (빔) | (빔) | 아니오 |
| Renamed `old.txt`→`new.txt` | `new.txt` | (빔) | `(old.txt, new.txt)` | 아니오 |
| Renamed `report.txt`→`report.md` | `report.md` | (빔) | `(report.txt, report.md)` | 아니오 |
| Renamed `a.txt`→`b.txt`, `b.txt`→`c.txt` | `b.txt, c.txt` | (빔) | `(a.txt, b.txt), (b.txt, c.txt)` | 아니오 |
| Renamed `old.txt`→`new.txt`, `OLD.txt`→`NEW.txt` | `new.txt` | (빔) | `(old.txt, new.txt)` | 아니오 |
| Changed, Changed, Added `busy.txt` | `busy.txt` | (빔) | (빔) | 아니오 |
| Added `Report.txt`, Changed `REPORT.TXT` | `Report.txt` (1개, 처음 표기) | (빔) | (빔) | 아니오 |
| Added → Removed `temp.tmp` | (빔) | `temp.tmp` | (빔) | 아니오 |
| Removed → Added `doc.txt` | `doc.txt` | (빔) | (빔) | 아니오 |
| Added `c.txt`, Added `a.txt`, Changed `c.txt` | `c.txt, a.txt` | (빔) | (빔) | 아니오 |
| Added, Removed, Renamed, **Overflow**, Changed | (빔) | (빔) | (빔) | **예** |

(tests/Enumeration/ChangeBatchTests.cs:19-196)

### 11.3 감시 백오프 (WatchBackoff)

함정: 오버플로의 처방(전체 새로고침)이 감시를 다시 걸고, 다시 건 감시가 즉시 같은 오류를 낸다. 처방과 증상이 한 고리라 대기가 없으면 반드시 폭주한다. 실측: `\\wsl.localhost\…\etc` 에서 12초에 재열거 123회·오버플로 109회, UI 스레드가 그 갱신에 묶여 선택 조작이 먹히지 않았다. WSL 만이 아니라 감시가 즉시 실패하는 모든 경로에서 같다. (src/Watching/WatchBackoff.cs:3-31)

**포기하지 않는다** — 간격을 상한까지만 벌리고 계속 시도한다. 그동안 사용자에게 알린다(목록이 파일시스템과 어긋날 수 있다는 것은 사용자가 손쓸 수 있는 사실이다). 시각을 읽지 않고 간격만 받는다.

| 상수 | 값 |
|---|---|
| 연속 판정 창 `Window` | 3 초 |
| 상한 `Ceiling` | 30 초 |
| 첫 대기 | 500 ms, 이후 걸음마다 2배 |
| 알림 시작 `ThrottleAfter` | 2 |

- `Delay(n)` — n 은 "몇 번째 연속 오버플로인가"이고 **첫 번째가 0**이다. n ≤ 0 이면 0(한 번의 오버플로는 정상 — 파일 100개 복사만으로 넘친다 — 이고 늦추면 목록이 그만큼 오래 어긋난다). 아니면 min(500ms × 2^(min(n−1, 16)), 30초).

| n | 대기 |
|---|---|
| ≤ 0 (음수 포함) | 0 |
| 1 | 500 ms |
| 2 | 1 s |
| 3 | 2 s |
| 4 | 4 s |
| 5 | 8 s |
| 6 | 16 s |
| ≥ 7 (`int` 최대 포함) | 30 s |

- `IsConsecutive(직전과의 간격)` = 간격 ≤ 3초(**경계 포함**). **음수 간격도 연속**으로 본다 — 시계가 뒤로 가는 것을 "멀다"로 읽으면 대기가 0 으로 풀려 폭주가 되살아난다. 3초 + 1ms 와 5분은 연속이 아니다.
- `IsThrottled(n)` = n ≥ 2. 상태표시줄이 이 값으로 "자동 갱신이 느려졌다"는 알림을 띄운다(문구는 17절). 0 에서는 꺼져 있다.
- 대기 목록은 n 이 커질수록 단조 증가한다.

(tests/Watching/WatchBackoffTests.cs:18-92)

---

## 12. 목록 대조 (ListReconciler)

외부 변경을 현재 목록에 병합하는 순수 함수. **존재 이유는 선택 유지**다 — 갱신 때마다 선택이 풀리면 감시가 없느니만 못하다. 다시 읽어 온 항목은 호출자가 넘긴다(이 함수는 파일시스템을 읽지 않는다). 스크롤 위치는 다루지 않는다(화면의 일). (src/Enumeration/ListReconciler.cs:13-131)

입력: 현재 목록, 현재 선택(이름 집합), 갱신 항목(다시 읽은 것), 제거 이름, 이름 변경 `(옛, 새)` 목록, 정렬 비교기. 출력: 새 목록, 이어질 선택(이름 목록).

적용 순서는 **이름 변경 → 제거 → 갱신**이다. 이름 변경을 먼저 하지 않으면 옛 이름이 남아 같은 파일이 두 줄이 된다. 모든 이름 비교는 대소문자 무시.

1. 현재 목록을 이름 → 항목 사전으로 만든다. 선택도 대소문자 무시 집합으로 만든다.
2. 이름 변경을 **들어온 순서대로**:
   - 옛 이름 항목이 있으면 빼고 새 이름으로 넣는다. 새 항목 = 이름만 새 이름, 위치는 (원래 위치의 부모 + 새 이름), **확장자는 새 이름에서 다시 계산**, 크기·수정 시각·플래그는 그대로. 부모가 없으면(드라이브 루트 — 폴더 안의 항목으로 오지 않는다) 위치를 그대로 둔다. 같은 이름 항목이 이미 있으면 덮어쓴다. 뒤따르는 갱신을 기다리지 않는다 — 갱신이 없어도 옛 이름이 남으면 안 된다.
   - 옛 이름이 선택돼 있으면 선택을 새 이름으로 옮긴다(옛 이름 항목이 목록에 있든 없든).
3. 제거: 목록과 선택에서 뺀다.
4. 갱신: 이미 있는 이름은 교체하고(중복으로 넣지 않는다) 없으면 넣는다.
5. 전체를 비교기로 다시 정렬한다(삽입 위치를 찾지 않는다 — 정확성 먼저).
6. 선택은 **결과 목록의 순서와 표기**로 낸다. 결과에 없는 이름은 담지 않는다(상태표시줄 개수가 어긋난다).

| 현재 | 선택 | 갱신 | 제거 | 이름 변경 | 결과 목록 | 결과 선택 |
|---|---|---|---|---|---|---|
| a, c | (빔) | b | (빔) | (빔) | a, b, c | (빔) |
| a, c | (빔) | 폴더 zz | (빔) | (빔) | zz, a, c | (빔) |
| a(1), b | (빔) | a(4096) | (빔) | (빔) | a(4096), b | (빔) |
| a, b | (빔) | (빔) | a | (빔) | b | (빔) |
| a, c | (빔) | (빔) | (빔) | a→b | b, c | (빔) |
| report.txt | (빔) | (빔) | (빔) | report.txt→report.md | report.md (확장자 `md`, 위치 `…\Docs\report.md`) | (빔) |
| a | (빔) | b(7) | (빔) | a→b | b(7) | (빔) |
| a, c | (빔) | (빔) | b | a→b | c | (빔) |
| Report.txt | report.TXT | REPORT.TXT(12) | (빔) | (빔) | REPORT.TXT(12) 하나 | REPORT.TXT |
| Report.txt | Report.txt | (빔) | REPORT.TXT | (빔) | (빔) | (빔) |
| a, c | a | (빔) | (빔) | a→b | b, c | b |
| a | a | b | (빔) | a→b | b | b |
| a, c | c | (빔) | (빔) | a→b | b, c | c |
| a, b | a, b | (빔) | a | (빔) | b | b |
| a, b | b | a(99), c | d | (빔) | a(99), b, c | b |
| a | a, ghost | (빔) | (빔) | (빔) | a | a |
| 폴더 sub, a, b | b, sub | (빔) | (빔) | (빔) | sub, a, b | sub, b |

(파일 확장자 `.txt` 생략. `report.txt`·`Report.txt` 행만 실제 이름. 괄호 안 숫자는 크기. 비교기는 이름 오름차순·폴더 먼저.) (tests/Enumeration/ListReconcilerTests.cs:29-252)

---

## 13. 뷰 상태 모델

### 13.1 폴더별 뷰 상태 (FolderViewState)

폴더 하나가 기억하는 것. 영구 저장되고 소유자는 뷰 상태 저장소다. (src/ViewState/FolderViewState.cs:9-114)

| 필드 | 타입 | 기본값 | 규칙 |
|---|---|---|---|
| `Mode` | `Details` · `List` · `Tiles` · `LargeIcons` | `Details` | 화면의 네 뷰(Details · 목록 · 타일 · 큰 아이콘)와 1:1 |
| `Sort` | 정렬 기준 목록 | `[이름↑]` | **비면 예외**, 없으면(null) 예외. 받은 목록을 복사해 둔다 |
| `GroupBy` | 정렬 키 또는 없음 | 없음 | 없음 = 그룹화 꺼짐 |
| `Collapsed` | 문자열 목록 | `[]` | 접혀 있는 그룹 라벨. 없으면(null) 빈 목록. **순서 비교 기준으로 중복 제거 후 정렬**해 집합처럼 다룬다. 비어 있는 것이 정상이라 검사하지 않는다 |

- 정렬 기준이 비면 바로 거부한다 — 통과시키면 비교기(6절)가 훨씬 나중에 터져 원인과 증상이 멀어진다. 사본을 만들 때도 같은 검사를 받는다.
- 동등성은 **내용** 비교다: 모드, 그룹 기준, 정렬 목록(순서 포함, 요소는 키·방향 값 비교), 접힌 목록(정규화 후). 저장·복원 왕복은 다른 인스턴스를 내므로 참조 비교로는 "바뀌었는가"를 알 수 없다. 해시도 같은 내용으로.

| 경우 | 결과 |
|---|---|
| 기본값 | `Details`, `[이름↑]`, 그룹 없음, 접힘 없음. 비교기에 그대로 넣을 수 있다 |
| 정렬 `[]` / null | 예외 |
| 기본값에서 모드만 `LargeIcons` 로 | 정렬 유지 |
| 넘긴 목록을 나중에 비움 | 상태는 그대로 |
| 같은 내용, 다른 목록 인스턴스 | 같음, 해시 같음 |
| 이름↑ vs 이름↓ / [유형, 이름] vs [이름, 유형] / 모드 다름 / 그룹 다름 | 다름 |
| 접힘 `["ㄴ","ㄱ"]` vs `["ㄱ","ㄴ"]` | 같음, 해시 같음 |
| 접힘 `["ㄱ","ㄱ"]` | `["ㄱ"]` |

(tests/ViewState/FolderViewStateTests.cs:15-185)

### 13.2 Details 컬럼 폭 (PaneColumns)

네 값 모두 **픽셀**(이름, 크기, 유형, 수정한 날짜). 기본값 **320, 90, 120, 140**. 경계를 끌면 그 컬럼만 변하고 나머지는 폭을 지킨 채 밀리며, 남는 자리는 맨 뒤 빈 열이 먹는다(비례 폭을 쓰지 않는다 — 한 열을 늘리면 다른 열이 줄어드는 시소가 된다). **페인마다 따로**다(한쪽에서 끌 때 반대편이 함께 움직이지 않는다). 검증하지 않는다 — 손상된 값은 쓰는 쪽이 자른다. (src/ViewState/FolderViewState.cs:116-132)

### 13.3 탭 (TabState)

| 필드 | 기본값 | 뜻 |
|---|---|---|
| `Folder` | (필수) | 탭이 보는 폴더 |
| `IsPinned` | 거짓 | 고정 여부 |
| `Title` | 없음 | 사용자가 바꾼 제목. 없으면 폴더 이름을 쓴다(그 판정은 화면 쪽) |

- 탭은 뷰 모드·정렬·그룹을 갖지 않는다. 그것은 폴더별(13.1)이라 **같은 폴더를 연 두 탭은 같은 뷰**다. (src/ViewState/FolderViewState.cs:134-142)

### 13.4 페인의 탭 목록 (PaneTabsState)

- 탭 목록(받은 것을 복사, 없으면 예외)과 활성 탭 번호(기본 0).
- 활성 번호는 **던지지 않고 범위 안으로 자른다**: 탭이 0개면 0, 0 미만이면 0, 개수 이상이면 마지막. 탭 목록을 바꾸면 그 목록 기준으로 다시 자른다. 손상된 파일 하나가 전역 상태 전체를 기본값으로 접어 창 배치까지 잃는 것을 막는다.
- 탭 0개 상태는 저장 파일에서만 나온다. 화면 쪽이 탭 하나를 만들어 채운다.
- `Single(폴더)` = 고정 안 된 탭 하나, 활성 0. 구버전 저장 파일의 단수 필드가 이 모양으로 들어온다.
- 동등성: 활성 번호와 탭 목록 내용.

| 경우 | 결과 |
|---|---|
| 탭 2개, 활성 −1 또는 2 | 활성이 0–1 범위 |
| 탭 0개, 활성 3 | 탭 없음, 활성 0 |
| 같은 내용 두 인스턴스 | 같음 |
| 넘긴 목록을 나중에 비움 | 탭 1개 그대로 |

(src/ViewState/FolderViewState.cs:144-201 · tests/ViewState/FolderViewStateTests.cs:269-344)

### 13.5 페인 (PaneState)

탭 목록 + 컬럼 폭. 컬럼 폭을 주지 않으면 기본 폭(13.2). 페인이 생기고 사라지는 단위가 이 묶음이다(컬럼 폭이 탭이 아니라 페인에 붙어 탭 전환마다 튀지 않는다). (src/ViewState/FolderViewState.cs:203-219 · tests/ViewState/FolderViewStateTests.cs:372-378)

### 13.6 전역 상태 (GlobalViewState)

폴더와 무관한 상태: 창 배치, 분할 모양, 트리 모양, 페인들. (src/ViewState/FolderViewState.cs:221-378)

| 필드 | 기본값 | 규칙 |
|---|---|---|
| `SplitterRatio` | 0.5 | 왼쪽 열 비율. **열린 구간 (0, 1)** 밖이면 예외(0, 1, 음수, 1.5, NaN, 무한대 거부). 0.01·0.5·0.99 허용 |
| `Window` | 없음 | 창 배치(13.7). 없음 = 기억 없음 |
| `Panes` | 없음 | 페인 목록(받은 것을 복사). **없음(null)은 "기억 없음"이고 빈 목록과 다르다**(빈 목록은 손상 파일). 없음일 때 시작 폴더 규칙(14.2)이 자리를 채운다 |
| `PaneCount` | 1 | **보이는** 페인 수. 1–4 밖이면 **던지지 않고 잘라** 넣는다(0·−3 → 1, 5·`int` 최대 → 4) |
| `RowRatio` | 0.5 | 가로 스플리터 자리(위 칸 비율). 격자 전체에 하나다 — 4분할에서 좌·우가 나눠 써 가로줄이 일직선이다. 3분할에서는 오른쪽 열에만 쓰인다. `SplitterRatio` 와 같은 (0, 1) 검사 |
| `TreeVisible` | 참 | 폴더 트리 보임. 처음 켠 사람에게 보인다 |
| `TreeWidth` | 220 | 트리 폭. **검증하지 않는다**(−3 도 그대로) — 쓰는 쪽이 자른다 |

- 최대 페인 수 상수 `MaxPanes = 4`. 분할 배치는 페인 수 하나로 정해지는 프리셋이다. 어느 슬롯이 어느 칸에 앉는지는 화면 쪽 표가 들고 있다(17절).
- `Panes` 는 `PaneCount` 보다 **길 수 있다**. 분할을 줄이는 것은 페인을 접는 것이지 닫는 것이 아니라서, 접힌 페인도 남아 다시 펴면 그대로 돌아온다(재시작을 건너서도). 반대로 `PaneCount` 가 기억된 페인 수보다 클 수도 있다 — 모자란 자리는 화면 쪽이 채운다(활성 페인 복제, 17절). 여기서 잘라내지 않는다.
- 정리: 비율이 범위 밖이면 거부(전역 상태를 만들 수 없음), 페인 수·활성 탭 번호는 잘라서 받음, 트리 폭·컬럼 폭은 검증 없이 받음.
- 동등성: 두 비율, 페인 수, 창 배치(값), 트리 보임·폭, 페인 목록(둘 다 없거나, 둘 다 있고 내용이 같음).
- 기본값 = (0.5, 창 없음) → 1분할, 행 비율 0.5, 트리 보임, 폭 220, 페인 없음.

(tests/ViewState/FolderViewStateTests.cs:187-475)

### 13.7 창 배치 (WindowPlacement)

X, Y, 폭, 높이(**논리 픽셀**), 최대화 여부. 값 비교. (src/ViewState/FolderViewState.cs:380-381)

### 13.8 뷰 상태 저장소의 약속

16절 표의 `IViewStateStore` 행 참조. 요약: 폴더 키는 위치 식별자 동등성(대소문자 무시)을 따르고, 왕복은 위 모든 필드를 보존한다.

---

## 14. 설정 모델 (AppSettings)

사용자의 의도. 뷰 상태와 **다른 파일**에 산다 — 뷰 상태 파일이 깨져 기본값으로 접히는 사건이 "숨김 파일을 보겠다"·"여기서 시작하겠다"를 조용히 뒤집으면 안 된다. 즐겨찾기도 따로다. (src/Settings/ISettingsStore.cs:33-154)

### 14.1 필드와 기본값

| 필드 | 타입 | 기본값 | 뜻 |
|---|---|---|---|
| `StartMode` | `LastFolder` · `Fixed` | `LastFolder` | 창을 열 때 지난번 폴더 / 정해 둔 폴더 |
| `StartFolder` | 위치 또는 없음 | 없음 | `Fixed` 일 때 열 폴더. 모드와 **따로** 산다(모드만 고르고 폴더를 아직 안 정한 중간 상태가 있다) |
| `ShowHiddenItems` | 참/거짓 | 거짓 | 숨김·시스템 항목 보기(4절). 탐색기 기본값과 같다 |
| `Theme` | `System` · `Light` · `Dark` | `System` | 색 모드 |
| `TerminalPreset` | 15.1 프리셋 | `WindowsTerminal` | 터미널 버튼이 여는 것 |
| `TerminalExecutable` | 문자열 또는 없음 | 없음 | `Custom` 일 때 실행 파일. 프리셋과 따로 산다 |
| `TerminalArguments` | 문자열 또는 없음 | 없음 | `Custom` 일 때 인자 한 줄. `{path}` 가 현재 폴더로 바뀐다 |

- 기본 터미널(`WindowsTerminal`)이 없는 기계에서는 탐지가 "없음"을 내 버튼이 비활성일 뿐이고 앱은 막히지 않는다.
- 동등성: 모든 필드 값 비교(위치는 대소문자 무시, 문자열은 순서 비교).

(tests/Settings/ISettingsStoreTests.cs:26-77)

### 14.2 판정 함수

**지금 다크로 그리는가** (`ResolveIsDarkMode(OS가 다크인가)`):

| Theme | OS 다크 | OS 라이트 |
|---|---|---|
| `System` | 다크 | 라이트 |
| `Light` | 라이트 | 라이트 |
| `Dark` | 다크 | 다크 |

**페인·새 탭의 시작 폴더** (`ResolveStartFolder(마지막 폴더, 폴백)`): `Fixed` 이고 `StartFolder` 가 있으면 `StartFolder`, 아니면 마지막 폴더, 그것도 없으면 폴백, 그것도 없으면 없음. **존재를 확인하지 않는다**(사라진 폴더는 페인이 상위로 올라가며 처리한다; 여기서 확인하면 시작 경로에 저장소 호출이 하나 더 생긴다). 새 탭(`Ctrl+T`)도 이 규칙을 쓴다.

**세션 복원으로 탭 하나가 열 폴더** (`ResolveRestoreFolder(마지막 폴더, 폴백)`): 마지막 폴더가 있으면 **그것**(Fixed 여도), 없으면 `ResolveStartFolder(없음, 폴백)`. 기억이 고정 폴더를 이긴다 — 고정 폴더가 복원을 이기면 활성 탭의 폴더가 사라지고 창을 닫을 때 그 상태가 저장되어 기억이 영영 없어진다.

| 설정 | 마지막 | 폴백 | Start | Restore |
|---|---|---|---|---|
| 기본 | `C:\last` | `C:\home` | `C:\last` | `C:\last` |
| 기본 | 없음 | `C:\home` | `C:\home` | `C:\home` |
| 기본 | 없음 | 없음 | 없음 | 없음 |
| Fixed + `C:\work` | `C:\last` | `C:\home` | `C:\work` | `C:\last` |
| Fixed + `C:\work` | 없음 | `C:\home` | `C:\work` | `C:\work` |
| Fixed, 폴더 없음 | `C:\last` | `C:\home` | `C:\last` | `C:\last` |
| Fixed + `C:\gone-yesterday` | 없음 | `C:\home` | `C:\gone-yesterday` | `C:\gone-yesterday` |

**지금 설정이 가리키는 터미널** (`ResolveTerminal`): 프리셋이 `Custom` 이면 `(Custom, 실행 파일, 인자)`(덜 적었으면 없음 그대로, 던지지 않는다). 그 밖이면 `(프리셋)` 만 — **사용자 지정 칸을 싣지 않는다**(사용자 지정을 써 보고 프리셋으로 되돌린 사람의 옛 인자가 새어 나가지 않게). 실행하는 쪽과 탐지하는 쪽이 같은 답을 쓴다.

(tests/Settings/ISettingsStoreTests.cs:79-273)

---

## 15. 외부 도구 명령 (VS Code · 터미널 버튼)

### 15.1 터미널 프리셋

순서: `WindowsTerminal`, `PowerShell7`, `WindowsPowerShell`, `CommandPrompt`, `GitBash`, `Custom`. (src/Tools/ExternalToolCommand.cs:8-16)

| 프리셋 | 실행 파일 이름 | 기본 인자 틀 | 표시 이름 |
|---|---|---|---|
| `WindowsTerminal` | `wt.exe` | `-d "{path}"` | `Windows Terminal` |
| `PowerShell7` | `pwsh.exe` | `-NoLogo -WorkingDirectory "{path}"` | `PowerShell 7` |
| `WindowsPowerShell` | `powershell.exe` | (빈 문자열) | `Windows PowerShell` |
| `CommandPrompt` | `cmd.exe` | (빈 문자열) | `명령 프롬프트` |
| `GitBash` | `git-bash.exe` | (빈 문자열) | `Git Bash` |
| `Custom` | 설정의 실행 파일 (없으면 빈 문자열) | 설정의 인자 (없으면 빈 문자열) | `사용자 지정` |

- 실행 파일은 경로가 아니라 **파일 이름**이다. 실제 위치는 탐지 포트(16절)가 찾는다.
- 인자가 빈 셋은 일부러 그렇다. 실행기가 작업 디렉터리를 언제나 그 폴더로 세우므로 자기 작업 디렉터리에서 뜨는 프로그램은 인자가 필요 없다.
- 함정: `wt.exe`·`pwsh.exe` 는 작업 디렉터리를 물려받지 않고 자기 기본 프로필의 시작 폴더로 간다(실측). 그래서 둘만 명시 인자를 받는다.
- 알 수 없는 프리셋 값은 예외.

(tests/Tools/ExternalToolCommandTests.cs:109-165)

### 15.2 인자 치환 (FormatArguments)

- 틀이 없거나 빈 문자열·공백뿐이면 **빈 문자열**(공백을 남기지 않는다).
- 아니면 `{path}` 를 **전부** 폴더의 **표시형** 경로로 바꾼다. 대소문자를 구분한다(`{PATH}` 는 그대로). 계약은 `{path}` 하나뿐이다.
- **따옴표를 붙이지 않는다.** 필요하면 틀에 이미 있다(`-d "{path}"`). 여기서 또 붙이면 `-d ""C:\Temp""` 가 된다.
- 내부 표현(`\\?\UNC\…`)이 명령줄로 새면 열리지 않으므로 표시형을 쓴다.
- 폴더가 없으면 예외.

| 틀 | 폴더 | 결과 |
|---|---|---|
| `-d "{path}"` | `C:\Temp` | `-d "C:\Temp"` |
| null · `""` · `"  "` | `C:\Temp` | `""` |
| `--a {path} --b {path}` | `C:\Temp` | `--a C:\Temp --b C:\Temp` |
| `{PATH}` | `C:\Temp` | `{PATH}` |
| `-NoLogo` | `C:\Temp` | `-NoLogo` |
| `{path}` | `\\10.10.10.23\home` | `\\10.10.10.23\home` |

(src/Tools/ExternalToolCommand.cs:49-70 · tests/Tools/ExternalToolCommandTests.cs:56-107)

### 15.3 이 폴더에서 실행할 수 있는가 (CanRunAt)

폴더가 있고 **서버 루트(`\\server`)가 아니면** 참. 서버 루트에 있는 것은 폴더가 아니라 공유라 작업 디렉터리로 세울 수 없다. UNC 전체를 막으면 NAS 에서 두 버튼이 영영 죽으므로 막는 것은 서버 루트뿐이다.

| 폴더 | 결과 |
|---|---|
| 없음 | 거짓 |
| `C:\` · `C:\Users\X` | 참 |
| `\\10.10.10.23` | 거짓 |
| `\\10.10.10.23\home` · `\\10.10.10.23\home\sub` | 참 |

(src/Tools/ExternalToolCommand.cs:37-47 · tests/Tools/ExternalToolCommandTests.cs:20-54)

---

## 16. 포트가 호출자에게 하는 약속

포트 = 저장소·shell·OS 에 닿는 부품. 구현은 다른 영역이지만, 아래 약속을 지켜야 호출자 규칙이 성립한다. 공통: 모든 비동기 호출은 UI 스레드 밖에서 끝나고, 이미 취소된 토큰이면 취소 예외로 끝난다(감시 스트림만 예외 — 정상 종료).

### 16.1 요약표

| 포트 | 성공 시 돌려주는 것 | 없음 · 실패 | 취소 |
|---|---|---|---|
| 폴더 열거 `IFolderSource.EnumerateAsync` | 항목 스트림(순서 보장 없음, 거르지 않음) | 열 수 없음·도중 실패 → 위치 접근 실패(9.4) 예외. 없는 폴더 → `NotFound`, 위치 = 요청한 폴더 | **항목마다** 관측, 취소 예외 |
| 단건 조회 `IFolderSource.TryGetItemAsync` | 항목 | 없으면 **없음(예외 아님)**. 권한 문제는 위치 접근 실패 | 취소 예외 |
| 폴더 감시 `IFolderWatcher.WatchAsync` | 변경 스트림(디바운스·병합 없음) | 감시 대상이 사라지면 스트림이 정상 종료될 수 있음 | **정상 종료**(예외 아님). 이미 취소된 토큰 → 아무것도 내지 않고 끝 |
| 알려진 폴더 `IKnownFolderList` | 다섯 개, 고정 순서 | 없는 폴더는 빠지지 않고 위치 없음으로. 실패를 던지지 않는다 | 취소 예외 |
| 드라이브 `IDriveList` | 드라이브 목록(없으면 빈 목록) | 던지지 않는다 | 취소 예외 |
| 여유 공간 `IDriveSpace` | (여유, 전체) 바이트 | 모르면 **없음**(0,0 아님). 던지지 않는다 | 취소 예외 |
| 네트워크 위치 `INetworkPlaceList` | 등록된 곳 목록(없으면 빈 목록) | 던지지 않는다. 살아 있는지 확인하지 않는다 | 취소 예외 |
| 즐겨찾기 `IFavoriteStore` | 저장된 목록(없으면 빈 목록), 순서 보존 | 읽기 실패를 빈 목록으로 조용히 접지 않는다. 저장 실패는 예외로 올 수 있고 호출자가 견딘다 | 취소 예외 |
| 설정 `ISettingsStore` | 저장된 설정(없으면 기본값 14.1) | 읽기 실패를 기본값으로 조용히 접지 않는다. 읽기·저장 실패는 예외로 올 수 있고 호출자가 견딘다(첫 읽기 실패가 창을 막지 않게) | 취소 예외 |
| OS 테마 `ISystemThemeSource` | OS 가 다크인가 | — | 취소 예외 |
| 뷰 상태 `IViewStateStore` | 폴더 상태(없으면 **없음**), 전역 상태(없으면 **기본값**, 없음을 내지 않음) | 어긋나면 버리고 기본값으로 가도 된다(캐시) | 네 호출 모두 취소 예외 |
| 클립보드 `IClipboardBridge` | 붙여넣을 항목과 이동 여부 | 비었으면 거짓 + 빈 목록 + 이동 거짓 | (동기, 토큰 없음) |
| 컨텍스트 메뉴 `IContextMenuProvider` | 고른 앱 항목의 인덱스, 또는 없음 | 메뉴를 세우지 못하면 위치 접근 실패 | 취소 예외 |
| 파일 조작 `IFileOperations` | 완료(새 폴더는 실제 위치) | 위치 접근 실패 | 취소 예외 |
| 항목 실행 `IItemActivator` | 완료(띄우고 기다리지 않음) | 위치 접근 실패 | 취소 예외 |
| 썸네일·아이콘 `IThumbnailSource` | BGRA32 비트맵 | 없거나 실패하면 **없음** | 취소 예외 |
| 유형 이름 `ITypeNameProvider` | 표시용 유형 이름 | 실패하면 **빈 문자열** | 취소 예외 |
| 외부 도구 탐지 `IExternalToolCatalog` | 실행 파일 전체 경로 | 못 찾으면 **없음**. 던지지 않는다 | 취소 예외(이것만 나온다) |
| 외부 도구 실행 `IExternalToolLauncher` | 오류 분류 `None` | 실패는 **던지지 않고** 오류 분류로 | 취소 예외(이것만 나온다) |
| 업데이트 `IUpdateSource` | 새 버전 또는 없음 / 받기 완료 / 적용(돌아오지 않음) | 새 버전 없음·설치되지 않은 실행 → 없음. 피드에 못 닿는 실패는 예외로 올 수 있다 | 취소 예외 |
| 사용 기록 `IUsageLog` | 완료 | **던지지 않는다** — 호출자는 감싸지 않는다 | 취소 예외 |

### 16.2 폴더 열거 (IFolderSource)

(src/Enumeration/IFolderSource.cs:16-39 · tests/Enumeration/FolderSourceContract.cs:35-142 · tests/Fakes/FakeFolderSource.cs)

- 있는 것을 **전부** 낸다(숨김·시스템 포함, 거르지 않는다 — 걸러 보이는 것은 4절). 순서는 파일시스템이 준 순서이며 계약이 아니다(정렬은 6절).
- 오류를 결과 스트림에 항목으로 섞지 않는다. 열 수 없으면 첫 항목 요청에서, 도중에 폴더가 사라지면 그 지점에서 위치 접근 실패가 난다(마지막 항목 뒤에도 날 수 있다).
- 첫 항목이 나오기까지 오래 걸릴 수 있다(끊긴 네트워크 경로).
- 취소를 항목마다 관측한다: 이미 취소된 토큰 → 취소 예외. 첫 항목을 받은 직후 취소 → 그 뒤 항목을 더 내지 않고 취소 예외. 취소를 관측하지 않는 구현은 폴더를 떠난 뒤에도 흘러 UI 를 붙잡는다.
- 없는 폴더(`…\__flex-dir-missing__`) → 위치 접근 실패, 분류 `NotFound`, 위치 = 그 폴더.
- 단건 조회: 있으면 같은 이름·위치의 항목, 없으면 없음. 감시 알림과 실제 상태가 어긋나는 것은 정상이다(진실원천은 파일시스템). 권한 문제는 없음과 구분해 위치 접근 실패로 낸다.
- 구현이 P/Invoke 위에 서므로 계약 밖 예외(`IOException` 등)가 나올 수 있고, 호출자는 그때 페인을 '읽는 중'에 남기지 않아야 한다(호출자 방어, 17절).

### 16.3 폴더 감시 (IFolderWatcher)

(src/Watching/IFolderWatcher.cs:15-30 · tests/Watching/FolderWatcherContract.cs:54-140 · tests/Fakes/FakeFolderWatcher.cs)

- 변경을 스트림으로 낸다. 디바운스·병합은 하지 않는다(소비자 정책 — 11.2).
- 취소되면 **정상 종료**한다(예외 아님). 폴더를 떠날 때마다 감시가 하나씩 끝나므로 예외로 만들면 모든 폴더 전환이 예외 경로가 된다. 변경이 없어 기다리는 중에도 취소하면 즉시 풀려야 한다(풀리지 않으면 폴더마다 감시가 쌓인다).
- 오버플로는 반드시 소비자에게 닿는다(삼키면 목록이 낡은 채 남는다).
- 이름 변경은 새 이름과 **옛 이름**을 함께 낸다(`Removed`+`Added` 로 쪼개면 선택이 풀린다).
- 감시를 건 **뒤에** 일어난 변경을 낸다. 걸기 전의 변경은 놓칠 수 있다.
- 감시 세대끼리 섞이지 않는다: 이전 감시에 속한 변경이 새 감시 스트림으로 새지 않아야 한다.

### 16.4 알려진 폴더 (IKnownFolderList)

- 종류 다섯, **이 순서가 메뉴 순서**: `Home`, `Desktop`, `Documents`, `Downloads`, `Pictures`. 설정은 없다.
- 각 항목 = (종류, 라벨, 위치 또는 없음). **라벨은 구현체가 채운다** — 표시 문자열을 Core 에 두지 않는다. 구현체는 OS 에서 이름을 읽지 않고 한국어 고정 라벨 `홈`·`바탕화면`·`문서`·`다운로드`·`사진` 을 쓴다. (src/FlexDir.Core/Locations/IKnownFolderList.cs:16-24 · src/FlexDir.Shell/Locations/KnownFolderList.cs:41-52)
- 없는 폴더는 목록에서 빠지지 않고 위치 없음으로 온다(다섯 중 몇 번째인지 셀 수 있게). 거르는 것은 화면 쪽이다.
- 목록은 한 번에 온다(스트림 아님). 실패는 던지지 않고 취소만 예외다.
- 함정: 리디렉션된 폴더(OneDrive·도메인 로밍 프로필)는 네트워크로 내려가 초 단위로 블로킹한다.

(src/Locations/IKnownFolderList.cs:7-55 · tests/Locations/IKnownFolderListTests.cs:23-98)

### 16.5 드라이브 · 여유 공간 · 네트워크 위치

- 드라이브 항목 = (루트 위치, 라벨, 서버 또는 없음). 서버는 **매핑된 네트워크 드라이브일 때만**(`Z:` → `\\10.10.10.23`, `IsNetworkServer` 참). 트리의 네트워크 서버 항목은 이것을 모아 만든다 — 서버 목록을 따로 찾아다니지 않는다. 함정: 네트워크 이웃 열거는 없는 서버 하나에 42초를 쓴다. 함정: `DriveInfo.GetDrives` 류는 연결이 끊긴 매핑 드라이브에서 초 단위로 블로킹한다. (src/Storage/IDriveList.cs:5-37 · tests/Storage/IDriveListTests.cs:24-76)
- 여유 공간 = (여유 바이트, 전체 바이트), 한 번 묻는 김에 함께 온다. **모르면 없음**(사라진 드라이브·권한 없는 볼륨·응답 없는 네트워크). 없음과 (0, 0)은 다르다 — 0 을 내면 디스크가 꽉 찼다는 뜻이 된다. 표시 형식은 8.3. (src/Storage/IDriveSpace.cs:5-38 · tests/Storage/IDriveSpaceTests.cs:25-57)
- 네트워크 위치 = (경로, 라벨). 라벨은 사용자가 붙인 이름이고 경로에서 유도하지 않는다(깊은 폴더 `\\서버\공유\a\b\c` 를 `dev-server` 로 부르는 것이 요점). 공유 루트가 아니라 깊은 폴더일 수 있다. 드라이브 문자를 만들지 않아 드라이브 목록에 잡히지 않는다. 살아 있는지 확인하지 않는다(죽은 서버 하나가 트리 전체를 수십 초 붙잡는다). (src/Storage/INetworkPlaceList.cs:5-38 · tests/Storage/INetworkPlaceListTests.cs:24-63)

### 16.6 즐겨찾기 · 설정 · 테마 · 뷰 상태 저장소

- 즐겨찾기 = (경로, 라벨). 라벨은 바꿀 수 있다(같은 이름 폴더가 여럿일 때 가르는 수단). **사용자가 만든 데이터**라 뷰 상태와 다른 파일에 둔다. 목록 **전체**를 주고받는다(추가·제거·순서 규칙은 화면 쪽 하나가 갖고 저장소는 받은 것을 그대로 남긴다). 순서가 곧 사용자가 정한 순서다. 저장은 목록을 통째로 바꾸고, 호출자가 나중에 자기 목록을 바꿔도 저장된 것이 흔들리지 않는다(복사). (src/Favorites/IFavoriteStore.cs:5-48 · tests/Favorites/IFavoriteStoreTests.cs:25-84)
- 설정: 전체를 주고받는다. 없으면 기본값. (src/Settings/ISettingsStore.cs:156-186 · tests/Settings/ISettingsStoreTests.cs:26-77)
- OS 테마: 다크인가 하나. **캐시하지 않는다** — OS 설정이 바뀌면(설정 앱에서 라이트/다크 전환) 화면 쪽이 `WM_SETTINGCHANGE` 를 받을 때마다 다시 부르고, 매번 새로 읽는다. (src/Settings/ISystemThemeSource.cs:3-21 · tests/Settings/ISystemThemeSourceTests.cs:14-49)
- 뷰 상태 저장소 (src/ViewState/IViewStateStore.cs:16-30 · tests/ViewState/ViewStateStoreContract.cs:22-329):
  - 저장 위치·형식은 구현의 자유다(현재 구현은 `%APPDATA%\flex-dir\` 아래 — 형식은 다른 명세). (src/FlexDir.Host/Composition/AppComposition.cs:90-91)
  - 처음 방문한 폴더는 없음(오류 아님). 다른 폴더에 저장한 것이 새지 않는다. 대소문자만 다른 경로는 같은 폴더다(`C:\Temp\Photos` 로 저장 → `c:\temp\photos` 로 읽힘). 두 번 저장하면 마지막 값.
  - 전역 상태를 저장한 적 없으면 기본값(13.6). 두 번 저장하면 마지막 값.
  - 왕복이 보존해야 하는 것: 폴더 상태의 모드·정렬(방향 포함)·그룹 기준·접힌 그룹(`["PNG","확장자 없음"]` 등); 전역 상태의 두 비율·창 배치(최대화 포함)·페인 수·트리 보임/폭; 페인마다 컬럼 폭(서로 다른 값 그대로); 페인마다 탭 전부(순서·활성 번호·고정·사용자 제목); 보이는 수보다 많은 페인(접힌 페인 포함, 예: 페인 수 1 + 페인 2개); 페인 없음은 없음 그대로; 컬럼을 주지 않은 페인은 기본 폭으로 읽힌다.
  - 네 호출 모두 이미 취소된 토큰에 취소 예외.

### 16.7 클립보드 (IClipboardBridge)

(src/Operations/IClipboardBridge.cs:19-34 · tests/Operations/IClipboardBridgeTests.cs:21-103)

- 탐색기와 호환되는 형식(`CF_HDROP` + `Preferred DropEffect`)을 쓴다. 자체 형식을 만들지 않는다 — 탐색기에서 복사해 이 앱에서 붙여넣는 것이 성립해야 한다. (src/FlexDir.Shell/Operations/ShellClipboardBridge.cs:11-15, 367)
- 동기 호출이다. 클립보드 접근은 OLE 아파트먼트에 묶여 호출 스레드를 고를 수 없고, 옮기는 것은 항목의 식별자뿐이다(내용을 읽는 것은 붙여넣기 = 파일 조작의 일).
- `SetCopy`·`SetCut` 은 내용과 효과(복사/이동)를 모두 바꾼다(잘라내기 뒤 복사하면 복사).
- `TryGetPaste`: 있으면 참 + 항목 + 이동 여부. 비었으면 거짓 + **빈 목록**(없음 아님) + 이동 거짓. 다른 앱이 클립보드를 바꿀 수 있어 언제든 결과가 달라질 수 있다.
- 조회해도 내용이 비워지지 않는다(두 번 조회해도 같다). 붙여넣은 뒤 비우는지는 shell 정책이고 포트가 규정하지 않는다.

### 16.8 컨텍스트 메뉴 (IContextMenuProvider)

(src/Operations/IContextMenuProvider.cs:6-57 · tests/Operations/IContextMenuProviderTests.cs:22-95)

- 입력: 항목들, 폴더, 화면 좌표(**물리 픽셀**), 앱 자체 항목 이름 목록.
- 항목이 비어 있으면 그 폴더의 **배경 메뉴**다. shell 에서 둘은 다른 API(`GetUIObjectOf` 대 `CreateViewObject`)다.
- 앱 자체 항목은 메뉴 **맨 위**에 붙는다. 사용자가 그중 하나를 고르면 그 **인덱스**가 돌아오고, 처리는 부른 쪽이 한다. shell verb 를 골랐거나 아무것도 고르지 않고 닫았으면 없음이 돌아온다(닫는 것도 정상 종료).
- 사용자가 고른 verb 가 **끝날 때까지** 기다린다. verb 의 결과는 돌려주지 않는다 — verb 는 파일시스템을 직접 고치고 결과는 감시(16.3)로 본다.
- 창 핸들을 인자로 받지 않는다. 소유 창은 조립하는 쪽이 구현에 물려 준다(창이 하나라는 전제). 같은 배선이 파일 조작의 shell 대화상자에도 소유 창을 준다.
- 호출자가 넘긴 항목 목록을 바로 고쳐도 영향이 없어야 한다(복사해 둔다).
- 함정: 앱 항목과 shell verb 의 명령 ID 범위를 갈라야 하고, 앱 항목은 메뉴가 완전히 풀린 뒤 처리해야 한다(구현 영역 상세).
- 목록 위 컨텍스트 메뉴는 합성 입력(UIA·SendInput)으로 자동 검증할 수 없다(사람이 확인).

### 16.9 파일 조작 (IFileOperations)

(src/Operations/IFileOperations.cs:25-55 · tests/Operations/IFileOperationsTests.cs:26-166)

| 조작 | 입력 | 결과 |
|---|---|---|
| 복사 | 원본들, 대상 폴더 | 완료 |
| 이동 | 원본들, 대상 폴더 | 완료 |
| 삭제 | 항목들 | **휴지통으로** 보냄. 영구 삭제가 아니다 |
| 이름 변경 | 항목, 새 이름 | 완료 |
| 새 폴더 | 부모 폴더, 이름 | **실제로 만들어진 위치**. 이름이 겹치면 구현이 유일한 이름을 만든다(이름 짓는 방식은 구현 영역) — 호출자는 요청한 이름이 아니라 돌아온 위치를 봐야 한다 |

- 진행률·이름 충돌 대화상자는 shell 표준 UI 가 처리한다. 앱이 모달로 다시 만들지 않는다(작업 중에 반대편 페인을 쓸 수 있어야 한다). 충돌을 구현이 직접 해결하지 않는다. 모든 대화상자를 끄고(`FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT`) 조용히 실패하지 않는다.
- 조작 결과로 목록을 고치지 않는다 — 외부 변경과 같은 경로(감시)로 갱신한다.
- 영구 삭제 경로(Shift+Delete 등)는 포트에 없다.
- 함정: `FOF_ALLOWUNDO` 만으로는 부족하다. 드라이브의 휴지통 할당량을 넘으면 Windows 가 말없이 영구 삭제로 바꾼다. `FOFX_RECYCLEONDELETE` 를 함께 줘야 휴지통이 강제된다.
- 실패는 위치 접근 실패(열 수 없거나 쓸 수 없음). 계약 밖 예외가 커맨드 밖으로 새면 프로세스가 죽은 실물 사례가 있어 호출자가 방어한다(17절).
- 취소는 조작마다 한 번 관측한다(shell 에 한 번 넘기므로).

### 16.10 항목 실행 (IItemActivator)

(src/Operations/IItemActivator.cs:10-29 · tests/Operations/IItemActivatorTests.cs:22-82)

- 더블클릭·Enter 로 **폴더가 아닌** 항목의 연결 프로그램을 띄운다(`ShellExecuteEx`).
- 함정: shell 은 폴더를 받으면 새 탐색기 창을 띄운다. 폴더 진입은 이 포트를 타지 않고 호출자가 자기 페인에서 연다.
- 클라우드 자리표시자도 그대로 실행한다(다운로드는 사용자가 의도한 것; 피해야 하는 것은 썸네일뿐).
- 실행할 수 없으면 위치 접근 실패. 연결 프로그램이 뜬 뒤를 기다리지 않는다.

### 16.11 썸네일 · 아이콘 (IThumbnailSource)

(src/Presentation/IThumbnailSource.cs:5-119 · tests/Presentation/IThumbnailSourceTests.cs:27-280)

비트맵 형식: 위에서 아래로 채운 **BGRA32**, 한 줄 = 폭×4 바이트. 길이는 정확히 폭×높이×4 여야 하고, 폭·높이는 양수여야 한다 — 어긋나면 만드는 자리에서 거부한다(그려 넣는 순간 터지면 어느 항목 것인지 모른다). 거부 문구(개발자용): `BGRA32 픽셀 길이가 맞지 않는다. {폭}×{높이} 는 {기대} 바이트여야 하는데 {실제} 바이트다.` 96×96 한 장은 약 36KB 이므로 **보이는 범위 밖의 썸네일은 반드시 해제**한다. 인코딩된 이미지(PNG 등)로 주고받지 않는다.

| 비트맵 | 결과 |
|---|---|
| 2×3, 24바이트 | 성공 |
| 2×2, 15 · 17 · 0 바이트 / 96×96, 9216 바이트 | 거부(길이) |
| 픽셀 없음 | 거부 |
| 폭 또는 높이 0 · 음수 | 거부(범위) |

세 호출:

| 호출 | 키 | 없음·실패 | 비고 |
|---|---|---|---|
| 썸네일(위치, 요청 크기) | 항목 위치 | 없음 | 내용의 **미리보기**. 실제 썸네일이 없으면 일부러 없음(그래야 호출자가 형식 아이콘으로 대체할지 정한다). 폴더는 항상 없음. 대체하고 **재시도하지 않는다**. 호출자는 `IsContentAccessRisky` 항목에 이것을 부르지 않는다(클라우드 다운로드 유발) |
| 형식 아이콘(확장자, 폴더인가, 요청 크기) | 확장자(점 없는 소문자, 빈 문자열 = 확장자 없음) + 폴더인가 | 없음 | 디렉터리도 확장자 빈 문자열로 오므로 "폴더인가"로 폴더 아이콘과 확장자 없는 파일 아이콘을 가른다. **파일마다 부르지 않고 확장자마다 한 번** — 대용량 폴더에서 가장 큰 승리였다. 캐시는 호출자가 든다 |
| 항목 아이콘(위치, 요청 크기) | 위치 | 없음 | 썸네일이 아니라 shell 이 그 항목에 붙인 **아이콘**(알려진 폴더·사용자 지정 아이콘·`desktop.ini`). 거의 언제나 있다. 캐시 키가 경로라 **목록의 항목마다 부르면 안 된다** — 개수가 정해진 곳에서만 부른다. 요청 크기가 0 이하이면 범위 예외 |

- 크기는 요청일 뿐 보장이 아니다(shell 이 가진 가장 가까운 크기).
- 실패는 던지지 않고 없음이다. 취소만 예외다(관문 대기 중 취소도 즉시 관측).
- 썸네일 캐시를 따로 만들지 않는다 — shell 캐시를 재사용한다(중복 캐시는 어긋난다).
- 함정: shell 조회는 동기 블로킹이고 네트워크·클라우드 항목에서 초 단위로 멈춘다.
- 형식 아이콘과 유형 이름(16.12)은 실제 구현에서 같은 `SHGetFileInfoW` 호출로 함께 얻을 수 있다.
- 구현이 COM 위에 서므로 계약 밖 예외가 나올 수 있다 — 호출자는 형식 아이콘 실패를 삼킨다(17절).

### 16.12 유형 이름 (ITypeNameProvider)

(src/Presentation/ITypeNameProvider.cs:3-42 · tests/Presentation/ITypeNameProviderTests.cs:19-120)

- 입력: 확장자(점 없는 소문자; 빈 문자열 = 확장자 없음; 디렉터리도 빈 문자열), 폴더인가. 출력: "유형" 컬럼 문자열(예: `텍스트 문서`, 폴더는 `파일 폴더` 류). 문구는 Windows Shell 에서 오고 로케일과 설치된 프로그램에 따라 다르다.
- 실패는 **빈 문자열**이다(예외 아님). 빈 문자열을 "확장자 없음"과 구분할 필요는 없다 — 어느 쪽이든 유형 칸이 빈다.
- 취소만 예외다. 조용히 빈 문자열로 돌아오면 이미 떠난 폴더의 줄을 계속 만든다.
- 구현은 확장자마다 한 번만 조회해 캐시하고, 호출자도 같은 확장자를 두 번 묻지 않는다(10만 항목·확장자 열 종류면 조회도 열 번).
- 그럼에도 호출자는 예외를 방어한다(COM 위라 계약을 어길 수 있다; 유형 이름 하나 때문에 폴더가 통째로 안 열리면 안 된다). 호출자는 두 경로(열거·감시 갱신)에서 동시에 물을 수 있다.

### 16.13 외부 도구 탐지 · 실행

- 탐지 (src/Tools/IExternalToolCatalog.cs:27-46 · tests/Tools/IExternalToolCatalogTests.cs:18-128):
  - 에디터(VS Code) 실행 파일 **전체 경로**, 없으면 없음(버튼 비활성일 뿐, 오류 아님).
  - 프리셋별 터미널 실행 파일 전체 경로, 없으면 없음. 여섯 프리셋 모두 던지지 않고 답한다. **`Custom` 은 언제나 없음** — 사용자가 적은 경로는 탐지 대상이 아니라 입력이다(찾으려 들면 오타를 조용히 고쳐 버린다).
  - **캐시하지 않는다.** 상주 앱이라 창이 다시 보일 때마다 다시 묻고(그 사이 설치·삭제됐을 수 있다), 두 번 물으면 두 번 조회한다.
  - 레지스트리·파일시스템 조회라 UI 스레드에서 부르지 않는다(`%ProgramFiles%` 리디렉션 기계에서는 얼마나 걸릴지 모른다).
- 실행 (src/Tools/IExternalToolLauncher.cs:30-43 · tests/Tools/IExternalToolLauncherTests.cs:27-95):
  - 실행 파일을 작업 폴더를 **작업 디렉터리로** 삼아 띄운다. 성공은 `None`, 실패는 그 분류(9.1). **던지지 않는다**(프로그램을 지웠을 수 있다 — 정상 상황). 대화상자를 띄우는 길은 없다. 호출자는 9.5 문구로 상태표시줄 한 줄을 만든다.
  - 띄우기만 하고 종료를 기다리지 않는다.
  - 인자는 이미 치환이 끝난 문자열이고 실행기가 손대지 않는다. **작업 폴더를 인자에 덧붙이지 않는다** — 인자를 비워 둔 프리셋(`cmd.exe` 등)에 경로가 하나 더 붙어 엉뚱한 것이 열린다.
  - 이미 취소된 토큰이면 아무것도 띄우지 않고 취소 예외.
  - 함정: 실행 파일이 네트워크 경로에 있으면 프로세스 생성이 초 단위로 블로킹된다.

### 16.14 업데이트 (IUpdateSource)

(src/Updates/IUpdateSource.cs:8-60 · tests/Updates/IUpdateSourceTests.cs:19-63)

- 새 버전 = 버전 문자열 **원문 그대로**(화면에 나가고 사용자가 릴리스 목록과 대조한다). 비었거나 공백뿐이거나 없으면 만들 수 없다(빈 값이면 알림 바가 "새 버전  — 지금 설치" 로 뜬다).
- 세 단계로 나뉜다: **확인**(새 버전 또는 없음), **받기**(적용 전에 미리 받아 둔다 — 누른 뒤 받으면 "지금 설치"가 몇 분짜리가 된다), **적용 후 재시작**(돌아오지 않는다 — 이 호출 뒤 코드는 실행되지 않는다고 본다). 확인·받기는 사용자가 모르는 사이에 끝나 있어야 하고 적용만 클릭을 기다린다.
- 설치되지 않은 실행(개발 중 직접 실행)에는 업데이트 기제가 없다 — 확인은 예외가 아니라 없음이다(오류로 만들면 매 실행마다 알림이 뜬다). "없음"을 빈 버전으로 말하지 않는다.
- 피드에 못 닿는 것(사내망 밖·서버 꺼짐)은 정상 상황이며 확인·받기의 예외로 올 수 있다 — 그때 화면이 견뎌야 한다.
- 확인은 취소를 관측한다(창을 닫거나 종료하면 곧바로 놓는다).

### 16.15 사용 기록 (IUsageLog)

(src/Usage/IUsageLog.cs:3-43 · tests/Usage/IUsageLogTests.cs:17-54)

- "사용" = 사용자가 **창을 요구한 순간**의 시각 하나. 프로세스 수명도 창 표시 시간도 아니다(상주 프로세스라 둘 다 무의미하다). 지속 시간은 기록하지 않는다.
- 지금 부르는 곳: 프로그램 실행 시점과 활성화 요청(상주 중인 프로세스에 두 번째 실행이 인자를 넘긴 순간).
- 하루에 여러 번 불릴 수 있다. 세는 쪽은 그 시각들의 **서로 다른 날짜 수**를 세며, 날짜 판정은 넘긴 시각의 오프셋 기준이다. 하루 한 번으로 접는 것은 저장 구현의 일이다.
- 실패해도 던지지 않는다(디스크가 말을 안 듣는다고 앱이 안 뜨면 안 된다). 호출자는 감싸지 않는다. 취소만 예외이며 그때는 기록하지 않는다.
- 지금 이 기록을 읽는 쪽은 없다. 기록은 그대로 남긴다.

---

## 17. 다른 명세로 넘기는 것 (교차 참조)

Core 가 언급하지만 정의는 다른 영역에 있는 것. 이 문서를 근거로 빠뜨리지 않도록 적어 둔다.

| 항목 | Core 에서 본 단서 |
|---|---|
| 감시 백오프 알림 문구 | 테스트 주석의 `자동 갱신이 느려졌습니다` (tests/Watching/WatchBackoffTests.cs:81). 정식 문구·표시 위치는 화면 쪽 |
| 연속 오버플로 횟수를 세고 대기를 거는 쪽 | 페인 화면 모델이 시계를 쥐고 `Delay`·`IsConsecutive`·`IsThrottled` 를 쓴다 |
| 썸네일 요청 스케줄러 | "확장자당 한 번 조회", "동시 요청 4개", 형식 아이콘 실패를 삼킴 — 호출자 규칙 (tests/Presentation/IThumbnailSourceTests.cs:18-20, src/Presentation/ITypeNameProvider.cs:27-30) |
| 유형 이름 확장자당 한 번 조회 | 페인 화면 모델의 규칙 |
| 뷰 상태 파일 형식·마이그레이션 | 구버전 단수 탭 필드 → `Single`, 기존 사용자는 2분할로 들어옴, 저장 위치 `%APPDATA%\flex-dir\`. JSON 필드 이름은 Core 에 없다 |
| 설정·즐겨찾기 파일 형식 | 서로, 그리고 뷰 상태와 다른 파일. 형식은 Core 에 없다 |
| 분할 배치 표 | 페인 수 → 슬롯 배치는 화면 쪽 표. `MaxPanes` 를 늘리면 그 표도 늘려야 한다 |
| 4분할 등에서 모자란 페인 채우기 | 활성 페인을 복제해 채운다(화면 쪽) |
| 컬럼 폭·트리 폭 자르기 | 페인 화면 모델·트리 화면 모델이 자른다(범위 값은 그쪽) |
| 위치 파싱 거부·이름 거부 사유별 사용자 문구 | `LocationParseError`·`ChildNameError` 의 문구는 화면 쪽 |
| 공유 목록 열거와 그 오류 코드 표 | `\\server` 는 디렉터리 열거가 아니라 `WNetEnumResource`(mpr.dll) 경로이고 오류 코드 8종을 따로 갖는다 |
| VS Code 실행 인자 | 에디터 실행 시 넘기는 인자는 Core 에 없다 |
| 계약 밖 예외 방어 | 폴더 열거·파일 조작·유형 이름·형식 아이콘에서 계약 밖 예외가 나와도 페인이 '읽는 중'에 남거나 프로세스가 죽지 않게 하는 것은 호출자 몫 |
| 상태표시줄에 넘기는 문화권·시간대 | 어떤 문화권(현재 사용자 로케일인지)과 시간대(로컬인지)를 넘기는지는 화면 쪽 |

---

## 불확실한 것

코드에서 읽었으나 동작이 확정되지 않았거나, 테스트가 고정하지 않아 코드에서만 유도한 것.

1. **대소문자 표의 런타임 차이** — 표는 .NET 10.0.15 와 이 기기의 Windows ICU(72.1)에서 뽑았다. 기존 저장 파일을 만든 .NET 9 나 다른 Windows 빌드와는 드문 문자에서 다를 수 있다. 어느 문자가 다른지는 확인하지 않았다.
3. **이름 그룹 라벨의 첫 글자** — 첫 UTF-16 코드 단위만 본다. 이름이 보조 평면 문자(이모지 등)로 시작하면 라벨이 짝 없는 상위 서로게이트 한 글자가 된다. 빈 이름이면 예외가 난다(실제로는 오지 않는다고 본 것). (코드에서 유도, 재현 안 함)
4. **수정 날짜 그룹과 모르는 시각** — 날짜 표시(8.2)는 기본값 시각을 빈 칸으로 막지만, 수정 날짜 그룹(7.2)은 막지 않는다. 기본값 시각을 음수 오프셋 시간대로 바꾸면 표현 범위를 넘어 예외가 날 수 있고, UTC 이상이면 `오래 전` 이 된다. 네트워크 공유 항목(수정 시각 없음)이 그룹화된 목록에 섞일 때의 실제 동작은 확인하지 않았다. (코드에서 유도, 재현 안 함)
5. **수정 날짜 그룹의 "지금"·시간대** — 호출자가 어떤 시각·시간대를 넘기는지(로컬 시간대인지)는 Core 에 없다.
6. **ko-KR 날짜·시간 문자열의 실제 모양** — 짧은 날짜/시간 패턴은 실행 환경의 문화권 데이터(ICU 또는 Windows NLS, 사용자 재정의 포함)에서 온다. 테스트는 불변 문화권 값만 고정한다. 현재 앱이 보이는 정확한 문자열(예: `2026-08-04 오전 12:30` 인지)은 확인하지 않았다.
7. **경로 파싱의 특수 접두** — `\\.\pipe\x` 는 서버 `.` 이 버려져 서버 `pipe` 의 UNC 로, `\\.\C:\` 는 `:` 때문에 `AlternateDataStream` 으로, `\\?\Volume{…}\` 와 `\\?\` 뒤가 드라이브가 아닌 것은 `RelativePath` 로 판정된다. IPv6 리터럴 서버(`\\fe80::1\…`)는 `:` 때문에 거부된다. 의도된 동작인지 테스트가 없다. (코드에서 유도, 재현 안 함)
8. **로컬과 UNC 의 문자 검사 시점 차이** — 로컬은 `..` 해소 전, UNC 는 해소 후에 검사해 `C:\a|b\..\c` 는 거부, `\\srv\a|b\..\c` 는 수락된다. 의도인지 우연인지 알 수 없다. (코드에서 유도, 재현 안 함)
9. **끝이 점인 파일 이름** — `file.` 은 확장자 `""`, 확장자 뺀 이름 `file` 이 된다(점이 사라진다). 테스트가 없다. (코드에서 유도)
10. **드라이브 루트에서 Windows Terminal 인자** — 루트 `C:\` 의 표시형은 `\` 로 끝나므로 `-d "{path}"` 가 `-d "C:\"` 가 된다. Windows 명령줄 파싱에서 `\"` 는 이스케이프된 따옴표로 읽혀 인자가 깨질 수 있다. 실제 동작은 확인하지 않았다. (코드에서 유도, 재현 안 함)
11. **변경 묶음에서 추가 뒤 이름 변경** — `Added old` 다음 `Renamed old→new` 면 `old` 가 갱신 대상에 남는다(옛 이름의 최종 상태를 바꾸지 않는다). 호출자가 `old` 를 다시 읽으면 없음이 나와 무시될 것으로 보이나, 호출자 쪽 처리는 이 영역 밖이다. (코드에서 유도)
12. **목록 대조의 이름 변경 새 이름이 쓸 수 없는 이름일 때** — 새 위치를 예외 판본(`Combine`)으로 만들므로, 감시가 구분자 등이 든 새 이름을 내면 예외가 난다. 파일시스템이 그런 이름을 낼 수 없다는 전제로 보인다.
13. **정렬 비교기의 "폴더 먼저 끔"** — Core 테스트에만 쓰인다. 실제 앱에서 끄는 경로가 있는지는 이 영역에서 알 수 없다.
14. **설정·즐겨찾기 읽기 실패 시 정확한 동작** — "기본값으로 조용히 접지 않는다"는 테스트 클래스 주석과 fake 의 실패 주입 장치에서 읽은 것이다. 실패를 예외로 올린 뒤 화면이 무엇을 보이는지(기본값으로 일단 띄우는지, 저장을 막는지)는 이 영역 밖이다.
15. **사용 기록의 하루 판정** — "넘긴 시각의 오프셋 기준 날짜"라고만 적혀 있고, 그 날짜를 세는 쪽(옛 게이트)은 폐기되어 지금 읽는 쪽이 없다. 저장 구현이 같은 날 여러 번을 어떻게 접는지는 이 영역 밖이다.
16. **여유 공간 "0 B" 표현** — 포트 주석은 0 을 내면 "여유 공간 0 B" 가 뜬다고 쓰지만 실제 형식(8.1)은 `0 KB` 를 낸다. 주석의 예시 문자열일 뿐 동작 차이는 아닌 것으로 본다.
