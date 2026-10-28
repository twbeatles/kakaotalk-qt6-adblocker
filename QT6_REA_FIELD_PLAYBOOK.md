# KakaoTalk PC Qt6 Beta / REA 현장 분석 플레이북

> **버전:** 1.0 / 2026-10-28 KST
>
> **적용 대상:** `kakaotalk-qt6-adblocker` **독립 저장소**를 생성할 에이전트. 기존 `KAKAO_QT6_REA_INDEPENDENT_REPO_AGENT_PLAN.md` §0~§21과 함께 사용한다.
>
> **상태:** Windows 베타 실기 검증 **NOT RUN**. 아래 명령은 단계별 수행 절차이며 캡처 결과를 꾸며낸 것이 아니다.

## 1. 조사 범위·권한 경계

- **허용:** 권한 있는 자기 PC에서 프로세스/모듈/창/접근성 구조 관찰, 별도 복사본 파일에 대한 REA/Ghidra 정적 분석, 독립 Qt6 fixture 실행.
- **금지:** 카카오톡 EXE/DLL 수정, 타깃 주입·DLL side-loading, 패치, 인증 우회, 패킷 복호화, 채팅·아이디·연락처·토큰·프로필 내용 수집 및 외부 업로드.
- 접근 불가한 명령은 억지로 권한 승격하지 않고 `UNAVAILABLE`, 실행하지 못한 명령은 `NOT_RUN`, 일부만 확보되면 `PARTIAL`로 기록한다.
- 인터넷 자료는 재현 단서일 뿐 베타 버전에 대한 **실증**이 아니다.

## 2. 로컬 준비: 프로젝트 원본은 읽기 전용

PowerShell에서 현재 사용자 작업공간을 기준으로 발견한다. 아래 예시의 경로는 추정값이며 로컬 실제 경로로만 교체한다.

```powershell
$rootCandidates = @(
  "$HOME\source", "$HOME\projects", "$HOME\Documents\GitHub", "$HOME\Documents"
)
$old = $null
foreach ($root in $rootCandidates) {
  $test = Join-Path $root 'kakaotalk-layout-adblocker'
  if (Test-Path (Join-Path $test '.git')) { $old = $test; break }
}
if (-not $old) { Write-Warning '기존 로컬 저장소 미발견. 원격 별도 임시복제 후 읽기 전용 조사'; return }
$old
git -C $old status --short
git -C $old rev-parse HEAD
git -C $old remote -v
Get-Content (Join-Path $old 'rust\Cargo.toml') -TotalCount 50
```

`return`은 예시 스크립트 블록의 중단 의도를 나타낸다. 실제 PowerShell 콘솔에서 단독 실행 시 상황에 맞춰 처리한다. **원본 디렉터리에서 `cargo build`, `cargo update`, `git clean`, `reset`을 실행하지 않는다.** 필요한 코드는 독립 저장소의 복사본에서만 컴파일한다.

**기준 원격 (확인 시점 2026-10-28):** `twbeatles/kakaotalk-layout-adblocker` main `87e697f1882118faac5cab3ad166be0e129a0b69`. 로컬 HEAD가 다르면 **로컬 HEAD가 실제 분석 대상**이며 두 버전을 혼동하지 않는다.

참고할 기존 코드:

- `rust/crates/kakao-core/src/signals.rs` — 강/약 신호, 확인 tick, 정상 UI 가드
- `rust/crates/kakao-core/src/rules.rs` — EVA/CEF 레거시 규칙. **Qt6에 직접 적용 금지**
- `rust/crates/kakao-win32/src/process.rs`, `event_hook.rs`, `api.rs` — PID 감시, out-of-context 훅
- `rust/crates/kakao-app/src/dump.rs`, `dump_cmd.rs` — 창 캡처/시계열, **베타 호환 확인 전 사용 결과 주의**
- `rust/crates/kakao-app/src/engine/apply.rs`, `restore.rs` — 복원 상태 관리·계측
- `docs/COMPATIBILITY.md`, `docs/testing/COMPATIBILITY_EVIDENCE.md` — **구형 실행파일에서 관측된 증거**

## 3. 베타·정식 바이너리 구분 및 신뢰성 인벤토리

### 3.1 수동으로 파일 위치 확인

정식과 베타가 동시에 설치되지 않을 수도 있다. 자동 발견된 `KakaoTalk.exe` 파일을 곧바로 베타라고 가정하지 않는다. 앱에서 표시되는 버전·업데이트 채널을 사람이 확인해야 한다.

```powershell
# 반드시 사용자가 실행 중인 카카오톡 앱인지 눈으로 확인한 뒤 실행
$kakaoProc = Get-CimInstance Win32_Process |
  Where-Object { $_.Name -match 'Kakao' } |
  Select-Object ProcessId, ParentProcessId, Name, ExecutablePath, CreationDate, CommandLine
$kakaoProc | Format-Table ProcessId,ParentProcessId,Name,ExecutablePath -AutoSize

# 검증된 프로세스의 실제 파일을 사용자/에이전트가 선택
$exe = 'C:\ACTUAL\VERIFIED\KakaoTalk.exe'  # 그대로 실행하지 말 것
Get-Item $exe | Select-Object FullName,Length,LastWriteTime
(Get-Item $exe).VersionInfo | Format-List FileVersion,ProductVersion,CompanyName
Get-FileHash $exe -Algorithm SHA256
Get-AuthenticodeSignature $exe | Format-List Status,StatusMessage,SignerCertificate

# 임의 PID 가 아닌 '직접 확인한' PID 한 개에 대해서만
$targetPid = 0 # 여기에 실제 PID 설정
if ($targetPid -gt 0) {
  try {
    Get-Process -Id $targetPid -Module -ErrorAction Stop |
      Select-Object ModuleName,FileName
  } catch {
    Write-Warning ('모듈 조사 불가: ' + $_.Exception.Message)
  }
}
```

- `Get-CimInstance Win32_Process.CommandLine`은 토큰/민감정보가 담길 수 있으므로 **공개 산출물에 출력하지 않는다**. 위 변수에는 취합될 수 있어도 기록 전 제거한다.
- Qt DLL 목록: `Qt6Core`, `Qt6Gui`, `Qt6Widgets`, `Qt6Qml`, `Qt6Quick`, `Qt6WebEngine`, `Qt6WebChannel` 및 `libcef` 등을 **검사 후보**로 둔다. 실제로 없으면 없는 그대로 기재한다.
- OS 권한/보호 수준 때문에 일부 모듈 열거가 실패하면 `MODULES_PARTIAL`로 기록한다.
- 실행파일 설치 경로를 공개 manifest에 싣기 전 사용자 홈 디렉터리 등이 드러나지 않도록 일반화한다.

### 3.2 타깃 ID의 최소 필드

| 필드 | 필수 | 비고 |
|---|---|---|
| 실행 채널 | Y | 베타/정식/모름. 사용자가 확인한 증거 첨부 |
| 앱의 표시 버전 | Y | 스크린샷은 개인 정보 제거 후 저장 |
| EXE SHA-256 | Y | **디스크 파일**의 해시라는 점 명시 |
| PE Machine·비트수 | Y | REA/PE 헤더 검사 |
| 서명 상태와 발행자 | Y | 유효성 검증 결과를 분리 |
| 실제 로드 모듈 | 조건부 | 읽을 수 있을 때만 |
| PID 및 프로세스 생성 시각 | Y | 해당 프로세스 관찰 세션 한정 |
| 모니터/DPI·OS | Y | 버전별 지원 판정에 필요 |
| 증거 출처 시각 | Y | 원시 캡처 내부 timestamp/UTC offset |

## 4. REA: 정적 조사 순서와 실패 시 회복

### 4.1 도구 가용성 검사

```powershell
node --version
npm --version
# 다음 명령은 REA CLI가 설치되어 PATH에서 발견되는 경우 사용
rea doctor --json
rea providers --json
rea --help
```

REA를 설치할 때는 [공식 설치 문서](https://github.com/morluto/rea/blob/main/docs/installation.md)를 현재 설치 버전에 맞춰 사용한다. **REA CLI 명령, MCP 도구, 옵션은 릴리스별 차이가 있을 수 있으니 `--help`·실제 MCP 도구 스키마를 우선한다.** README와 문서가 저장소 main일 경우, 배포판 6.8.0의 구현과 다를 수 있다.

Windows Ghidra P0가 준비된 경우에만 정적 decompile을 허용한다. REA의 macOS `observe_native_ui`를 Windows Qt6 UI 관찰 도구라고 오해하지 않는다.

### 4.2 복사본만 분석

```powershell
$install = 'C:\ACTUAL\VERIFIED\KakaoTalkInstall' # 확인된 설치 폴더
$binaryCopy = 'C:\LOCAL_RESEARCH\target-copy\KakaoTalk.exe'
# 기존 설치폴더의 복사본을 분석할 때도 임의 덮어쓰기 금지
# 경로는 실제 파일 확인 후 변경

rea inspect-desktop-application "$install" --detail summary `
    --evidence_output '.\evidence\private\desktop.evidence.json' --json
rea inspect-pe-imports "$binaryCopy" --json
# ghidra doctor 체크가 PASS이면 사용
$env:REA_ANALYSIS_PROVIDER = 'ghidra'
rea inspect "$binaryCopy" --provider ghidra --format json
```

**중요한 정확성 제약:** `inspect_desktop_application`은 주요 런타임의 후보를 보고하지만 **Qt6 자동 판별이 보장된 기능이 아니다**. `Qt6`/`QtWebEngine`이라는 파일명과 PE import를 각각 독립한 관찰로 취급한다. `inspect-pe-imports`에 Qt DLL이 없다는 사실은 런타임에 동적 로딩되지 않는다는 증거가 아니다.

### 4.3 REA Evidence가 답해야 할 질문

1. 특정 파일이 PE32/PE32+인지, x86/x64/ARM64인지는 무엇으로 판정했는가?
2. 어떤 Qt 라이브러리/플러그인 후보가 설치 폴더에서 발견됐는가? 해시와 경로 범위는?
3. import/delay import에서 실제로 나온 DLL/function은 무엇인가? **참조만 있는 것과 실행된 것을 분리.**
4. 배너/팝업이라는 이름을 가진 리소스가 발견됐는가? 문자열은 기능의 증명인가, 단서인가?
5. GUI의 실제 광고 구조에 관한 주장은 REA가 직접 관찰한 것인가, Win32/UIA 결과에 기반한 것인가?
6. 어떤 분석은 권한·지원 포맷·provider 제약 때문에 수행하지 못했는가?

최소 결과 행:

```json
{
  "claim_id": "REA-001",
  "target_sha256": "<verified>",
  "operation": "inspect_pe_imports",
  "tool_version": "<observed>",
  "evidence_reference": "<returned or private path>",
  "statement": "<observed fact>",
  "classification": "OBSERVED|INFERRED|UNKNOWN|CONTRADICTED",
  "limitations": ["<scope limit>"],
  "next_probe": "<single falsifiable question>"
}
```

## 5. UIA + Win32 실제 화면 조사의 손동작 순서

1. 정상 UI를 이미 띄운 상태에서 카카오톡 **앱 정보/버전** 확인. 사용자가 직접 확인한 시각을 기록한다.
2. 광고를 숨기는 모든 외부 도구·기존 차단기를 종료하고 **baseline**을 만든다. 기존 차단기의 복원 실패가 의심되면 앱 재시작 후 관찰한다.
3. Accessibility Insights Live Inspect 또는 Windows SDK Inspect.exe에서 해당 카카오톡 루트 window를 선택하고 `ControlView`, `RawView`에 보이는 **속성의 이름과 존재 여부**를 관찰한다.
4. 별도 Win32 enumerator/Spy++로 최상위 창, owned popups, children, class, owner, PID, rect를 수집한다.
5. 화면에 광고가 등장하기 전과 등장한 뒤 두 상태를 **같은 세션**에서 관찰한다.
6. 광고로 추정한 요소와 정상 알림·채팅 입력창·이미지 뷰어를 동일 조건에서 비교해 **공통 클래스 이름만으로는 구분 불가** 여부를 조사한다.
7. 앱을 한 번 종료·재시작해 동일한 종류의 광고를 새 PID/new HWND에서 확인한다.
8. 하단 배너와 리치팝을 독립적으로 관찰·분류한다. 둘 중 하나만 확인되었으면 나머지는 `NOT_OBSERVED`.

**UIA 기본 수집 필드:** ProviderStatus, ControlType, IsOffscreen, BoundingRectangle, parent-child relation, NativeWindowHandle(있는 경우), `AutomationId` 유무(Boolean), RuntimeId **세션 내 비교용**. `Name`, `Value`, HelpText는 기본 저장 안 함.

**Win32 기본 수집 필드:** HWND(세션 한정), pid, tid, class, parent/owner, visibility, screen rect, style flag의 필요 최소 부분, event type. 창 제목이나 다른 앱 창은 저장 안 함.

### 5.1 UIA와 Win32 트리가 다르면?

| 관찰 | 가능한 의미 | 다음 행동 |
|---|---|---|
| UIA에는 있고 Win32 child HWND에는 없음 | Non-native widget/Quick item/가상 element 가능 | 해당 요소는 `DETECTION_ONLY`; 부모 HWND 숨기지 말 것 |
| Win32 별도 HWND에는 있고 UIA에 없음 | provider 미노출/타임아웃/접근성 미지원/해당 창 자체 | 재시작·안정성 확인 후 독립 창 여부 검사 |
| UIA·Win32 둘 다 없음, 화면엔 광고 보임 | 렌더링 표면 내부 또는 관찰 범위 제한 가능 | `UNKNOWN`, 앱 개조로 우회하지 말 것 |
| UIA Provider timeout | UIA 부하/앱 무응답 가능 | 관찰 재시도/시간 예산 준수, `NO_TOUCH` |
| 앱이 창을 다시 표시 | Qt 레이아웃/애플리케이션 자체의 의도된 관리 가능 | `RESPAWN_LOOP` 보호; `--apply` 중단 |

## 6. P1 시나리오별 캡처 플랜

| Case | Before | After | 비교 대상 | 성공 조건 |
|---|---|---|---|---|
| B1 | 배너 미노출 | 배너 등장 | owned/child HWND + UIA/rect | 광고 구분 증거 2개 이상 |
| B2 | 기존 소재 | 소재 교체 | 동일 구조/아이덴티티 유지? | 콘텐츠 종속 토큰을 피함 |
| P1 | 팝업 미노출 | 리치팝 등장 | owner/PID/창 class | 정상 알림과 구분 |
| N1 | 대기 상태 | 친구 탭 | 정상 목록과 배너 | 정상 UI는 hide action 0 |
| N2 | 친구 탭 | 채팅 탭 | 입력창·채팅 영역 | 텍스트나 구조가 비슷해도 no-op |
| N3 | 기본창 | 프로필·설정·미디어 | 정상 popup | 광고 false-positive 0 |
| R1 | 광고 있음 | 최소화/복귀 | HWND 재생성 여부 | 지나간 ID로 조작하지 않음 |
| R2 | 광고 있음 | KakaoTalk 재실행 | 프로세스 새 ID | 프로파일 재확인, no-op |
| D1 | 100% 배율 | 125/150% | logical/physical rect | 공통 좌표만으로 동작 금지 |
| X1 | 기존 차단기 OFF | 기존 차단기 ON | 충돌/동시변경 | 새 앱 mutation 정지 |
| E1 | 검증된 베타 | 베타 업데이트 | 바이너리 fingerprint | 미확인 빌드 자동 비활성화 |

각 case 결과 형식: `PASS`, `FAIL`, `NOT_RUN`, `PARTIAL`, `NOT_OBSERVED`, `UNKNOWN`. 같은 테스트를 다른 UI 표현형에 대해 한 번 더 실시한다. 광고가 우연히 표시되지 않은 테스트에서는 `NOT_OBSERVED`를 `PASS`로 바꾸지 않는다.

## 7. 자동 수집기 설계 요구 (직접 코딩할 부분)

개발 1차 목표는 **읽기 전용 Windows Rust 캡처기**다. 별도 capture 프로세스/스레드로 위 타깃을 좁혀 스냅샷을 반환한다.

```text
verified-target
   ├─ process snapshot (identity, build, modules status)
   ├─ Win32 capture (bounded roots/children)
   └─ UIA MTA worker (bounded subtree + event subscriptions)
          ↓
   privacy-redacted canonical snapshot
          ↓
   human label + evidence links
          ↓
   diff processor (B1/B2/P1/N1/N2/N3...)
          ↓
   classification ONLY / dry-run report
```

- UIA worker는 **COM MTA**, 추가/제거 이벤트 구독을 동일 관리 스레드에서 수행. 무응답 이벤트는 UI 스레드에 동기 전달하지 않는다.
- Win32 callback은 바뀌었다는 힌트만 제공하고, 완성된 현재 상태는 직접 재열거한다.
- capture 기본 모드에서 명령 `ShowWindow`, `SetWindowPos`, `WM_CLOSE`, `InvokePattern` 등을 실행하지 않는다.
- 캡처한 한 광고지면의 증거와 정상 UI 부정 사례가 충분할 때 `feasibility`를 업데이트한다.
- 읽기 전용 내부 감사 logger에서 `capture_requested`, `capture_started`, `capture_completed`, `capture_partial`, `capture_cancelled`, `scope_omitted`를 구별한다.

## 8. 에이전트에게 넘길 증거 패키지

```text
docs/research/
  ENVIRONMENT.md
  REA_FINDINGS.md
  EVIDENCE_CROSSWALK.md
  UIA_WINDOW_TREE.md
  CAPTURE_SCOPE.md
  NEGATIVE_CASES.md
  FEASIBILITY_BOTTOM.md
  FEASIBILITY_RICH_POPUP.md
evidence/
  private/                 # 실제 데이터: gitignore, CI artifact 대상 제외
  public/                  # 합성 데이터/사전 승인된 최소 공개 자료만
  manifests/builds.json   # 개인 경로·텍스트 없는 버전·해시·증거 인덱스
```

`EVIDENCE_CROSSWALK.md` 기본 열:

| Claim ID | 참/거짓/미확인 | REA 증거 | Win32 증거 | UIA 증거 | 인간 레이블 | 반례 | 한계 | 조치 |
|---|---|---|---|---|---|---|---|---|
| 광고가 독립 HWND이다 | UNKNOWN | N/A | NOT_RUN | NOT_RUN | NOT_RUN | - | 베타 미관찰 | APPLY 금지 |

## 9. 실패 시 복구 및 최종 보고

- REA Windows Ghidra unavailable → provider 실패 근거 저장, **UI 관찰은 별도 진행**. Ghidra 분석을 수행한 것처럼 표시 금지.
- UIA 무응답 → MTA worker 타임아웃/로그, 해당 케이스 `PARTIAL`, 재시도 제한. 다른 UI 전체를 캡처하여 개인정보를 늘리지 않기.
- KakaoTalk 베타 자체 미설치 → 독립 Qt6 하네스와 순수 core만 수행, 실제 앱 적용은 미구현 또는 비활성 상태.
- 적용 실험에서 UI 멈춤/잘못 숨김 → 앱 mutation 즉시 해제·복원 시도 및 결과 검증. 베타의 지원 범위를 `KNOWN_BROKEN`으로 전환.

최종 보고에 반드시 표시:

```text
Tested target: <version/channel/hash/windows build>
REA provider: <version/availability/evidence>
Win32: <observed / not run / partial>
UIA: <observed / not run / partial>
Bottom banner: <SUPPORTED_SPOT / DETECTION_ONLY / UNVERIFIED / ...>
Rich popup: <SUPPORTED_SPOT / DETECTION_ONLY / UNVERIFIED / ...>
Changed windows: <count, including restore status>
Normal UI regressions: <count and cases>
Unsupported actions: <reason>
Private data committed: NO (verified scanner result / NOT_RUN)
```

## 10. 원문 자료

- REA: https://github.com/morluto/rea/blob/main/docs/desktop-applications.md
- REA Windows Ghidra: https://github.com/morluto/rea/blob/main/docs/windows-ghidra-p0.md
- REA release 6.8.0 (2026-10-25): https://github.com/morluto/rea/releases/tag/rea-agents-6.8.0
- Qt native/alien widgets: https://doc.qt.io/qt-6/qwidget.html
- Qt Quick accessibility: https://doc.qt.io/qt-6/accessible-qtquick.html
- Microsoft UIA architecture: https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-providersoverview
- Microsoft UIA threading: https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading
- Win32 WinEventHook: https://learn.microsoft.com/en-us/windows/desktop/api/winuser/nf-winuser-setwineventhook
- Win32 IsWindow: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-iswindow
- Existing user repo: https://github.com/twbeatles/kakaotalk-layout-adblocker
- Beta failure report (third-party): https://github.com/blurfx/KakaoTalkAdBlock/issues/106
