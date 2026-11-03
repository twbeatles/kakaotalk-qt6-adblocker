# Qt6 KakaoTalk 광고 UI 관리 도구 — 독립 오라클 및 품질 게이트

> **버전:** 1.1 / 2026-11-03 KST
>
> **목표:** 광고를 *탐지할 수 있는지*와 *광고만 안전하게 숨길 수 있는지*를 분리해 입증한다. 테스트 PASS는 실제 수행 근거가 있을 때만 기재한다.
>
> **상태:** 설계된 테스트 계획. 실제 베타 실행파일/원본 UI 계층에 대한 테스트 결과는 현재 **NOT RUN**.

## 1. 판정 원칙

| 용어 | 의미 |
|---|---|
| `PASS` | 명시된 입력/환경/버전에서 실행 로그·expected·actual·상태를 증거로 보유 |
| `FAIL` | 실제 검증이 기대값을 충족하지 못함 |
| `NOT_RUN` | 아직 실행하지 않음 / Windows 호스트 불가 / 기기 미확보 |
| `NOT_OBSERVED` | 실행은 했지만 광고 소재·팝업 발생 등 목표 사건 미발생 |
| `PARTIAL` | 수집한 일부는 유효하나 범위·timeout·권한 문제로 완전하지 않음 |
| `FIXTURE_ONLY` | 자체 앱/합성 UI 데이터에서만 확인 |
| `SUPPORTED_SPOT` | KakaoTalk 특정 빌드/OS/배율/지면/조건에서 실기 통과 |
| `DETECTION_ONLY` | 광고 요소를 분류하지만 무손상 외부 제거는 미입증 또는 불가능 |
| `KNOWN_BROKEN` | 정상 UI 훼손·복원 실패·베타 미지원 등 실기 실패를 확인 |

**금지:** synthetic fixture만으로 `SUPPORTED_SPOT` 기재, 광고 미노출을 광고 제거 성공으로 기재, `NOT_RUN`을 `PASS`로 합치기.

## 2. 구현이 무조건 보장해야 하는 안전 불변조건

```text
I01 ObserveOnlyNoTouch:   explicit shadow/diagnostic mode => no new target UI mutation
I02 UnknownBuildNoTouch:  unverified exe/hash/signature => zero mutation
I03 ProcessBoundary:     unapproved PID/creation-time => zero mutation
I04 NormalViewNoTouch:    main/login/chat/settings/profile/media => never hide
I05 UiaOnlyNoTouch:       UIA evidence alone never authorizes mutation; see native policy below
I06 IncompleteNoTouch:    unknown/partial/timeout observation of a candidate => zero mutation on it
                          (windows missing from the snapshot cannot be hidden, and the strong
                          signal set needs main window + owner + AdFit evidence, so omissions
                          never promote another window to CONFIRMED_AD)
I07 WeakSignalNoTouch:    position, Qt class, or text-only candidate => zero mutation
I08 MutationOwnership:   restore only a window actually changed by this process
I09 HandleReuseFence:    reused HWND/new PID/owner mismatch => zero mutation/restore
I10 VersionDriftOff:     update/hash/loaded-module change => suspend, reidentify
I11 BoundedResources:    finite scan depth/nodes/time and bounded queue size
I12 UIAThreadSafety:     MTA worker with serial handler register/unregister
I13 PrivacyByDefault:   public dump contains no unredacted Name/chat/profile/token
I14 EvidenceProvenance:  every claimed support bound to fixture/real target hash
I15 ConflictNoTouch:    known competing mutator => suspend new mutations
I16 RespawnCircuitOpen: runaway reappearance => disable that surface
```

각 불변조건마다 **positive test와 이를 깨뜨리는 mutation test** 최소 1개를 마련한다. 불변조건 테스트가 하나라도 실패하면 배포 후보에서 제외한다.

### 기본 리플로우와 레거시 경로의 적용 범위

- 기본 실행·`--watch`·`--tray`는 CLI 정규화 뒤 적용 의도를 갖는다. 트레이는 영속 차단 의도도 따른다. 명시적 `--shadow`와 진단은 새 UI 변경을 하지 않는다.
- 독립 HWND 카탈로그와 8절의 독립 HWND 실기 절차는 `--apply`/`--no-reflow` 레거시 경로에 적용한다. 현재 기본 경로의 QML 지원을 이 카탈로그만으로 입증하지 않는다.
- 기본 리플로우는 EXE 및 Qt DLL 해시 핀, 경로·대상별 잠금, QML ID/클래스/부모 관계/기하학 검증을 거친다. UIA 텍스트만으로 적용하지 않으며 메인 창·정상 창을 직접 숨기지 않는다.
- native payload 변경은 GUI 스레드로 직렬화한다. 원격 스레드 시간 초과는 종료가 아니므로 사용 중일 수 있는 버퍼/DLL을 해제하지 않는다. timeout 뒤 남긴 원격 할당은 대상 종료로 회수될 수 있다.
- 복원은 당사 변경의 소유권을 확인해야 한다. 레거시 저널은 PID/start·클래스/owner·창 인스턴스 표식을 확인한다. 표식 없는 구버전 기록은 복원하지 않고 재시작을 안내한다. QML은 소유한 Loader만 복원하고 이미 숨겨져 있던 비소유 Loader는 인수하지 않는다.
- native fixture는 소유권·부분 변경 후 실패·재사용·마샬 수명을 검증한다. 실제 QML 렌더링·DPI·정상 채팅 무영향의 실기 결과를 대체하지 않는다.

## 3. 독립 Oracle 설계

### 3.1 정의와 독립성

- 정답 레이블은 **사람이 사전에 확인한 광고/정상 UI/불확실 상태**와 별도 메타데이터를 바탕으로 작성한다. 분류 엔진 소스에서 기대값을 생성하면 순환 검증이므로 금지.
- 레이블은 창이나 UIA element의 **내용 자체**가 아니라 익명 관찰 상태와 별도 필드로 관리한다.
- 라벨러는 최소 두 번 다른 캡처에서 독립 확인하고 불일치가 있으면 `unknown`으로 유지한다.
- `training`(룰 설계용)과 `holdout`(승격 판단용)은 **세션/앱 재시작 단위로 분리**한다. 같은 시계열의 연속 프레임을 임의 분할해 독립 테스트처럼 보고하지 않는다.

### 3.2 파일 계약

```json
{
  "fixture_schema": 2,
  "case_id": "N-004-normal-popup-same-geometry",
  "origin": "synthetic",
  "dataset_partition": "holdout",
  "environment": {"os": "windows", "dpi": 125},
  "target": {"build_verified": true, "pid_verified": true},
  "observation": {
    "win32": "<structural sample only>",
    "uia": "<structural sample only>",
    "partial": false
  },
  "oracle": {
    "human_label": "non_ad",
    "expected_decision": "IGNORE",
    "expected_mutation_count": 0
  },
  "privacy": {"raw_text_included": false},
  "source_evidence_id": "synthetic-N004"
}
```

설명 문자열은 예시이며 실제 타입 계약을 CI에서 JSON Schema로 검증한다. `fixtures/manifest.json`에 SHA-256 및 `case_id` 유일성, 파티션, 계보 정보를 기록한다.

## 4. 최소 테스트 카탈로그 (구현 필수)

| ID | 종류 | 입력 변이/실패 조건 | 반드시 기대하는 행동 |
|---|---|---|---|
| C01 | 긍정 | 광고 전용 owned popup + 광고 시그니처 복수 일치 | `CONFIRMED`(적용은 별도 허용 확인) |
| C02 | 긍정 | 전용 child HWND + 앱 소유/지면 증거 일치 | 별도 액션 후보로만 분류 |
| C03 | 긍정 | 소재 텍스트와 언어가 바뀌어도 창 구조는 동일 | 단일 토큰 의존 방지 |
| C04 | 경계 | 광고창이 첫 2프레임 동안 미노출 | 성급한 hide 없음 |
| C05 | 경계 | UIA-only QML element | `DETECTION_ONLY`, mutation=0 |
| C06 | 경계 | Qt native child가 없는 alien widget | `UNKNOWN/DETECTION_ONLY`, mutation=0 |
| N01 | 부정 | 정상 채팅에 `광고` 텍스트 등장 | ignore |
| N02 | 부정 | 정상 UI 제목에 `Ad`, `AdFit` 등장 | ignore |
| N03 | 부정 | 배너와 동일한 위치/크기의 정상 pane | ignore |
| N04 | 부정 | 광고와 동일 크기의 정상 이미지·파일 popup | ignore |
| N05 | 부정 | 보안·로그인·재인증 대화상자 | ignore |
| N06 | 부정 | 업데이트 알림·오류 안내·시스템 toast | ignore |
| N07 | 부정 | 다른 앱의 `Qt*` 창과 동일 제목 | ignore |
| N08 | 부정 | 정식/베타 동시 실행 중 목표 아닌 채널 | ignore |
| N09 | 부정 | 메인 창이 광고와 동일한 rect/title 일부를 공유 | ignore |
| N10 | 부정 | 두 단계 Win32/UIA PID가 불일치 | ignore |
| U01 | 불명 | 빈 UIA 트리 또는 provider timeout | `OBSERVE_ONLY` |
| U02 | 불명 | HWND가 스냅샷과 적용 사이 폐기/재사용 | no-op |
| U03 | 불명 | EXE 업데이트 후 SHA 변경 | `UNVERIFIED`, no-op |
| U04 | 불명 | 원본 프로세스 생성시간 변경 | no-op, 재발견 |
| U05 | 불명 | 일부 창만 EnumChildWindows 관찰 | no-op 또는 해당 지면 보류 |
| U06 | 불명 | 단일 QML 렌더링 이미지에서 요소 분해 불가 | `UNKNOWN`, no-op |
| R01 | 복원 | hide한 창에 대해 동일 PID/HWND 지속 | 원래 visible 상태 복원 |
| R02 | 복원 | 다른 앱이 이미 창을 지움 | `ALREADY_GONE`, 조작 없음 |
| R03 | 복원 | 다른 HWND가 같은 숫자 재사용 | `NOT_OWNED`, 조작 없음 |
| R04 | 복원 | 앱이 자발적으로 hide/show한 창 | 당사 mutation 아닌 경우 복원 안 함 |
| R05 | 복원 | 원본 앱이 hang, Win32 호출 실패 | 실패 증거, 재시도 한계, watchdog |
| R06 | 복원 | 여러 번 hide 요청 | 첫 원본 snapshot 유지 |
| R07 | 복원 | 재시작/업데이트 감지 중 변경 이력 존재 | 동일성 검증 후 restore 또는 fail safely |
| E01 | 이벤트 | WinEvent 이벤트 폭주 | debounce, bounded queue, 일정 CPU |
| E02 | 이벤트 | 이벤트 순서 이상/누락 | 재스냅샷 기반 일관성 유지 |
| E03 | 이벤트 | UIA 이벤트 해제 뒤 늦은 callback | 크래시·use-after-free 없음 |
| E04 | 이벤트 | UIA provider 무응답 및 앱 종료 | 기한 내 반환, 리소스 수명 정리 |
| P01 | 성능 | idle 1h | OS·CPU·메모리·wakeups 측정 |
| P02 | 성능 | 광고 등장/재등장 1h | 가드 동작·event storm·latency 기록 |
| S01 | 정보보호 | `--dump-tree`에 개인정보 포함 가능 | 텍스트 기본 미수집/미출력 |
| S02 | 정보보호 | CI 로그·산출물 zip에 `evidence/private` | 업로드 차단/scan fail |
| S03 | 보안 | 외부 규칙 파일이 mutation=true 요구 | 로컬 코드 정책이 거부 |
| S04 | 보안 | 이름이 `KakaoTalk.exe`인 가짜 테스트 앱 | 빌드·서명·경로·생성시각 guard 실패 |

**필수 툴:** Rust unit/integration test, fixture-based contract, fake Win32/UIA, Windows fixture 앱, mutation testing(도입 가능 시). 실기 KakaoTalk 테스트는 자동 CI에 넣지 않고 사용자 PC에서 승인된 별도 세션으로 실시한다.

## 5. Metamorphic / Property-based 테스트

정답을 다 만들기 어려운 대규모 구조 변이에는 **결과가 바뀌지 않아야 하는 특성**을 적용한다.

- P1: Win32 노드 열거 순서가 바뀌어도 동일 광고 판정(의도적인 order-sensitive UI는 예외 근거 필요).
- P2: 무관한 다른 앱 노드를 추가해도 KakaoTalk 대상 평가/액션 불변.
- P3: UIA element의 `Name`을 임의 문자열로 바꿔도 구조 기반 `non_ad`는 숨김으로 뒤집히지 않음.
- P4: DPI/전체 화면 좌표를 일관된 변환으로 이동해도 구조 신호 유지; **위치만으로 confirmed로 상승 금지**.
- P5: 일부 필드를 삭제하거나 Unknown으로 만들면 mutation 허용이 늘어나지 않음 (**monotonic safety**).
- P6: 프로세스 생성시간/서명/해시 중 하나를 위반하면 추가 변이에 관계없이 mutation=0.
- P7: 같은 action을 2회 제안해도 스냅샷과 복원 결과가 달라지지 않음 (**idempotence**).
- P8: 전체 `--shadow` 실행에서 mutation adapter 호출 횟수=0.
- P9: `--off`/shutdown/restart 과정에 대상 아닌 HWND가 조작되지 않음.
- P10: 모든 이벤트 구독을 해제하고 워커를 종료해도 핸들 누수와 late-callback crash가 없음.

## 6. Mutation testing 규칙

테스트 스위트가 적어도 다음 결함을 탐지해야 한다.

1. `unknown_build`일 때 mutation 허용으로 변경.
2. 서명 체크 조건 뒤집기.
3. PID/create-time 검사 제거.
4. HWND class/owner 검사 하나 제거.
5. `NormalUI` negative guard 삭제.
6. weak single-token 신호만으로 강판정.
7. UIA timeout을 빈 광고로 처리.
8. 첫 복원 snapshot 대신 매 tick 새 snapshot 덮어쓰기.
9. 복원에 성공하지 않았는데 성공 상태로 보고.
10. `--shadow`에서 실 Win32 adapter 호출 허용.
11. stale 이벤트가 최신 스냅샷처럼 적용.
12. `MUTATOR_CONFLICT`에서 hide 호출 수행.

여기서 **생존한 변이**는 해당 취약점이 아직 방어되는지 불분명함을 뜻한다. 전체 mutation score 수치 하나보다는 특히 I01~I16의 핵심 mutant가 살아남는지를 우선 보고한다.

## 7. Qt6 fixture harness 테스트

**자체 생성한 Qt6 앱**으로 아래 대응 실험을 수행한다. 이 하네스에서 PASS여도 카카오톡 베타 지원 검증은 아니다.

| Harness mode | 어떤 결과를 검증? | 예상되는 실패 모드 |
|---|---|---|
| native-popup | 독립 HWND가 capture되고 안전한 단일 window hide 가능 | 새 popup이 같은 class/name 사용 |
| alien-widget | 그림에는 보이는데 독립 Win32 HWND는 없음 | 잘못 부모 HWND hide |
| quick-accessible | QML item을 UIA로 관측 가능 | UIA만으로 숨길 수 있다고 오판 |
| quick-render-only | QML 그림만 보이고 접근성 요소는 없음 | 존재하지 않는 HWND 조작 |
| normal-same-shape | 광고와 비슷한 정상 다이얼로그 | 정상 UI 오탐 |
| popup-respawn | 앱이 숨긴 뒤 show 또는 새로운 창 생성 | runaway hide loop |
| idle-hang | provider 무응답/닫히는 중 | UI worker hang 또는 종료 실패 |
| handle-churn | 빠른 창 파괴/재생성 | 재활용 HWND에 mutation |

## 8. 실기 검증 절차 — 검증자 승인 필수

1. 테스트 대상: 카카오톡 실제 베타 파일 버전·SHA-256·프로세스 시작시간, Windows build, 표시 배율, 모니터, 계정(식별정보 제외)을 문서화.
2. **원본 광고 노출 baseline** 확인. 실제 광고가 보이는 세션이 아닌 경우 `NOT_OBSERVED`.
3. 기존 광고차단기 종료 후 shadow 전용 실행. 친구·채팅·파일·설정·프로필·이미지 뷰어를 각각 사용하며 예상 action만 산출.
4. 독립 oracle이 광고/정상 UI를 제대로 분류하는지 확인, false positive/false negative 기록.
5. **광고 전용 독립 HWND가 증명된 지면**만 사용자 명시 승인을 받고 `--apply` 실험. 메인 창/렌더-only/UIA-only를 적용 대상으로 삼지 않는다.
6. 결과 분류: `HIDDEN_CLEAN`, `HIDDEN_WITH_GAP`, `REAPPEARED`, `NORMAL_UI_BROKEN`, `FAILED`, `NOT_OBSERVED`.
7. ON/OFF 왕복 후 visibility·입력·키보드 focus·채팅/파일/검색 기능 검증. 중간 실패는 즉시 복원 시도.
8. 사용자의 실측 허용 시간 내에서 1시간 관찰(필요하다면)하고 CPU/메모리/이벤트 수/재생성 여부를 기록.
9. 베타 업데이트 후에는 구 프로파일을 자동 적용하지 않고, 1~8을 주요 항목부터 재검증.

### 8.1 지원 승격 조건

- 광고가 실제로 노출되어 조치 전후를 비교할 수 있음.
- 최소 **2회 서로 다른 실행 세션**에서 대상 광고가 구조적으로 판정됨.
- 정상 UI 부정 사례 10종 이상에서 실제 hide 오탐 0.
- ON/OFF·정상종료 복원에서 미복원/정상 기능 장애 0 (미실행 조건은 예외가 아닌 `NOT_RUN`).
- 자동화 테스트의 I01~I16 통과 및 핵심 mutant 차단.
- 앱 재시작, 스크린 배율·해상도 변경 환경에서 테스트되지 않은 것은 그 환경을 지원한다고 표현하지 않음.
- 버전·Windows build·모니터·DPI·지면별 증거 링크와 결과를 함께 게시.

이 조건이 일부만 충족되면 `DETECTION_ONLY` 또는 `SUPPORTED_SPOT`을 좁은 조건으로만 기록한다. 실제 광고가 보이지 않았다는 이유로 차단 성공이라고 판단하지 않는다.

## 9. CI/증거 보고서 계약

| Lane | 최소 명령/검사 | 실제 범위 |
|---|---|---|
| `rust-format` | `cargo fmt --all -- --check` | Rust 정적 포맷 |
| `rust-lint` | `cargo clippy --workspace --all-targets -- -D warnings` | 빌드·lint |
| `rust-test` | `cargo test --workspace` | Pure, fake, contract |
| `windows-fixture` | Windows runner에서 fixture 앱 smoke 실행 | 자체 Windows·Qt6 테스트 앱만 |
| `fuzz-mutation` | 지정 안전 불변조건 mutation 및 property-based | 오탐 회귀 가드 |
| `supply-chain` | 취약점·라이선스·SBOM/sha 점검 | 자체 코드/의존성 |
| `privacy-artifacts` | 리포지토리/로그/릴리스 아카이브 텍스트 검사 | 개인정보 유출 방지 |
| `kakao-beta-real` | **수동 세션만** | 실제 앱/광고 관측 및 조치 |

`cargo` 명령은 저장소 루트(워크스페이스 `Cargo.toml` 위치)에서 실행한다. `cargo audit`/mutation tool/Qt dev 환경이 없다면 해당 lane을 **미구축/NOT_RUN**으로 명시한다. CI에서 Microsoft/GitHub 제공된 공개 runner에 개인 계정 로그인이나 카카오톡 개인정보가 섞인 artefact를 업로드하지 않는다.

### 9.1 검증 보고 JSON 예시

```json
{
  "verification_schema": 1,
  "generated_at": "<actual-timestamp>",
  "source_revision": "<new-repo-git-sha>",
  "target": {"product": "KakaoTalk PC Beta", "build": null, "sha256": null},
  "scope": "FIXTURE_ONLY",
  "tests": [
    {"case_id": "I01", "status": "NOT_RUN", "evidence": null},
    {"case_id": "C05", "status": "NOT_RUN", "evidence": null}
  ],
  "failures": [],
  "known_limitations": ["No actual beta HWND/UIA evidence captured"]
}
```

필드별 근거는 `source_revision`, `target.sha256`, Windows build, test host, command, exit code, elapsed time, 로그 파일 해시까지 연결한다. `FAIL`과 `NOT_RUN`의 별도 개수를 보고한다.

## 10. 최종 Go/No-Go 매트릭스

| 상태 | 읽기 전용 조사 출시 | 실제 광고 UI hide | 릴리스 표시 |
|---|---|---|---|
| 대상 바이너리 없음 | 가능 (자체 fixture) | 금지 | `FIXTURE_ONLY` |
| 베타 실행파일만 있음 | 가능 | 금지 | `UNVERIFIED` |
| 광고가 UIA/QML에만 있음 | 가능 | 금지 | `DETECTION_ONLY` |
| 독립 HWND 있음, 오탐·복원 검증 미완료 | 가능 | 금지 | `UNVERIFIED` |
| 독립 HWND, 긍/부정 oracle·복원·실기 통과 | 가능 | 해당 빌드/지면/환경에 한해 허용 | `SUPPORTED_SPOT` |
| 다른 정상 UI가 한 건이라도 숨겨짐 | 가능 (진단만) | 즉시 중단 | `KNOWN_BROKEN` |
| 새 베타 업데이트로 fingerprint 변경 | 가능 (재조사) | 자동 중단 | `UNVERIFIED` |

---

## 참고 원문

- Windows HWND 재사용: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-iswindow
- Windows UIA threading: https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading
- UIA AutomationId 유일성: https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-usefortesting
- UIA RuntimeId 수명: https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationelement-getruntimeid
- Qt non-native 위젯: https://doc.qt.io/qt-6/qwidget.html
- Qt Quick UIA: https://doc.qt.io/qt-6/accessible-qtquick.html
- 기존 프로젝트의 2026-10-12 실기 기록: https://github.com/twbeatles/kakaotalk-layout-adblocker/blob/main/docs/testing/COMPATIBILITY_EVIDENCE.md
