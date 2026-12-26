# PROJECT_AUDIT.md — 기능 구현·런타임 안정성 감사

- 감사일: 2026-12-25
- 대상: `771f0ef` (v0.1.17). 추적 파일은 변경이 없는 상태였다.
- 원칙: 제품 코드는 수정하지 않았다. 재현은 저장소 밖 복사본에서만 했다. 실행하지 못한 검증은 NOT_RUN으로 적는다.
- 조치: 2026-12-25에 §4의 7건과 §5·§6·§8의 제안을 반영했다. 결과와 남은 항목은 §10에 있다. §1~§9는 조치 전 `771f0ef` 기준의 감사 기록이며 줄 번호도 그 시점의 것이다.
- 이슈 번호: 이전 감사에 이어 ISSUE-035부터 쓴다. 이전 번호의 상태는 §3.4에 있다.

## 1. Executive Summary

**전체 상태는 양호하고 런타임 위험도는 낮음~보통이다.** Critical·High 결함은 찾지 못했다. 새 이슈는 7건이다(Medium 2, Low 5).

| 이슈 | 내용 | 심각도 | 우선순위 | 신뢰도 |
|---|---|---|---|---|
| ISSUE-035 | 다른 Windows 세션의 카카오톡을 관리 대상으로 고를 수 있다 | Medium | 1 | Likely |
| ISSUE-036 | 시작시각을 읽을 수 없는 대상에서 재식별과 경고 풍선이 매 라운드 반복된다 | Medium | 1 | Confirmed (반복 동작) |
| ISSUE-037 | CI가 버전을 고정하지 않은 stable을 써서 현재 stable에서 clippy가 실패한다 | Low | 1 | Confirmed |
| ISSUE-038 | CI privacy scan이 파일 내용을 검사하지 않는다 | Low | 2 | Confirmed |
| ISSUE-039 | 살아 있는 다른 카카오톡의 복원 기록을 폐기한다 (레거시 경로) | Low | 2 | Confirmed |
| ISSUE-040 | [업데이트 설치]를 거듭 누르면 거짓 "업데이트 실패" 창이 뜬다 | Low | 3 | Confirmed |
| ISSUE-041 | 청소 대상에서 빠진 임시파일 이름이 있다 | Low | 3 | Confirmed |

사용자가 가장 크게 겪을 문제는 ISSUE-035와 036이다. 한 PC에 두 사용자가 동시에 로그인해 각자 카카오톡을 쓰면 한쪽의 차단이 동작하지 않고 경고가 반복될 수 있다. 혼자 쓰는 PC에서는 발생 조건이 성립하지 않는다.

**데이터 손상 가능성은 낮다.** 카카오톡의 대화 데이터나 파일을 쓰는 경로는 없다. 유일하게 확인된 데이터 유실은 ISSUE-039의 복원 기록이며, 카카오톡을 재시작하면 화면이 돌아온다.

## 2. Project Understanding

### 목적과 구조

카카오톡 PC Qt6판(`KakaoTalkUI.exe`)의 광고 영역을 접는 Windows 10/11 64-bit 전용 도구다. 원본 파일 무변조, 관리자 권한 불필요, 종료 시 원상 복구가 제품 약속이다.

| 구성 | 역할 |
|---|---|
| [qt6-core](crates/qt6-core/src) | 광고 창 판정과 프로파일 (I/O 없음) |
| [qt6-win32](crates/qt6-win32/src) | 프로세스·창·뮤텍스·트레이·시작프로그램 |
| [qt6-engine](crates/qt6-engine/src) | 변경 게이트, 대상 검증, 복원 저널 |
| [qt6-app](crates/qt6-app/src) | CLI, 상주 세션, 레이아웃 헬퍼 관리, 업데이트, 설정 |
| [qt6-updater](crates/qt6-updater/src) | 실행 파일 교체·백업·복구 |
| [native/reflow](native/reflow) | 카카오톡에 주입되어 QML Loader를 숨기고 되돌리는 C 헬퍼 |

### 핵심 실행 흐름

| 흐름 | 입력·검증 | 상태 변경 | 결과·오류 처리 |
|---|---|---|---|
| 상주 차단 (기본) | 단일 인스턴스 → 설정 읽기 → PID 탐색 → 서명·해시 검증 | 헬퍼가 이미지 해시를 재대조하고 구조·크기를 확인한 뒤 Loader를 숨김 | 상태 파일로 확인. 실패 시 5~900초 백오프, 메인 화면이 없으면 30초 간격 대기 |
| 레거시 적용 (`--apply`, `--no-reflow`) | 1회 관측으로 검증과 적용의 세대를 고정 | 저널을 먼저 저장하고 창을 재확인한 뒤 `SW_HIDE` | 저장 실패 시 숨기지 않음, 종료 코드 5 |
| 복원·종료 | 중지 요청 ID, PID·시작시각·창 식별자 | Loader 또는 창 복원 | 요청 ID와 일치하는 결과만 인정. 미확인은 종료 코드 5 |
| 업데이트 | ed25519 매니페스트 → 크기·SHA-256 | 설치 락 인계 → 백업 → 교체 → 새 버전 준비 확인 | 준비 실패 시 롤백, 중단 시 다음 시작에서 복구 |
| 자동 시작 | 레지스트리와 설정 스냅샷 | pending 파일 → 레지스트리 → 설정 | 실패·중단 시 이전 값으로 보상 |

### 저장 방식과 외부 의존성

- DB는 없다. SQL, 트랜잭션 격리, 마이그레이션 항목은 해당 사항이 없다.
- 상태는 `%APPDATA%\KakaoTalkQt6AdBlocker\`의 JSON·신호 파일에 둔다. 설정과 저널은 임시파일, fsync, rename 순서로 저장한다.
- 외부 의존성은 GitHub Releases, Windows Authenticode, 카카오톡의 Qt6 DLL과 QML 구조다.

## 3. Audit Coverage & Limitations

### 3.1 방법과 범위

- 확인한 문서: `README.md`, `AGENTS.md`, `CLAUDE.md`, `NATIVE_AUDIT.md` 일부, 워크스페이스 설정, CI·릴리스 워크플로, 네이티브 빌드 스크립트. `GEMINI.md`는 저장소에 없다.
- CodeGraph MCP로 상주 흐름의 호출 관계와 영향 범위를 확인했다. 나머지 호출자 확인은 원문 열람과 텍스트 검색으로 했다.
- 집중해서 읽은 코드: 상주 세션, 적용·복원·중지·업데이트·시작프로그램 명령, 엔진, 프로세스·뮤텍스·후크·트레이, 업데이트 통신·스테이징, 업데이터, 네이티브 `injector.c`·`payload.c`·`qtlive.c`.
- 일부만 읽은 코드: 진단 출력, 트레이 문구 모델, 아이콘 처리, 네이티브 셀프테스트, 릴리스 스크립트, `docs/`.

### 3.2 직접 실행한 검증

| 검증 | 결과 |
|---|---|
| `cargo test --workspace --locked` (x64, Rust 1.101.0) | **330건 통과, 0 실패** |
| `sign_update` 예제 테스트 | 4건 통과 |
| `cargo fmt --all -- --check` | 통과 |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | **실패 1건** (ISSUE-037). 해당 린트만 허용하면 나머지는 통과 |
| `build_native_reflow.ps1` (저장소 밖 복사본) | 빌드와 셀프테스트 통과 (`--protocol-version`, `--test-gates`, SHA-256 대조, GUI 마샬 포함) |
| 재현 테스트 4건 (저장소 밖 복사본) | 036, 039, 041 재현. 035는 구성 동작만 확인 |
| CI privacy scan 명령을 로컬에서 실행 | 검출 0건. 파일 내용을 읽게 바꾸면 검출됨 (ISSUE-038) |
| `v0.1.17`의 GitHub Actions 기록 | `ci`와 `release` 모두 성공 (Rust 1.100.1) |

- 감사 호스트는 ARM64 Windows 11이다. ARM64용 MSVC 링커가 없어 기본 툴체인으로는 빌드되지 않았고, 이미 설치된 x64 툴체인으로 실행했다. 앞선 실패는 환경 문제이며 제품 결함으로 세지 않았다.
- `cargo test`는 `sweep_stale_staging`을 실제 `%TEMP%`에 대해 호출한다. 이번 실행도 제품 접두사가 붙은 24시간 지난 파일이 있었다면 지웠을 수 있다(§8).

### 3.3 미확인 영역 (NOT_RUN)

- 실제 카카오톡 대상의 적용·복원·업데이트. 호스트에는 `KakaoTalkUI.exe`가 실행 중이지 않았다.
- 두 사용자가 동시에 로그인한 환경, Windows 10, 절전 복귀, 강제 종료 중 복원.
- 실제 네트워크 장애와 전체 업데이트 사이클.

### 3.4 이전 감사 이슈

| 번호 | 상태 |
|---|---|
| ISSUE-001~030, N-001~002 | 조치 이력은 이 파일의 git 이력과 [NATIVE_AUDIT.md](NATIVE_AUDIT.md)에 있다. 이번에 전수 재검증하지 않았다 |
| ISSUE-031 크래시 임시파일 청소 | 조치됨. 빠진 이름은 ISSUE-041로 분리 |
| ISSUE-032 절전 복귀 뒤 차단 중단 | 조치 코드 확인. 실기 미검증 |
| ISSUE-033 잠금·로그인 화면에서 재시도 소진 | 조치 코드와 테스트 확인 |
| ISSUE-034 최소화 창에서 재시도 소진 | 조치됨 (2026-12-18 기록 기준) |

## 4. Findings

### [ISSUE-035] 다른 Windows 세션의 카카오톡을 관리 대상으로 고를 수 있다

- **위치:** [target.rs:7](crates/qt6-app/src/runtime/target.rs#L7) `discover_target_pid`, [process.rs:130](crates/qt6-win32/src/process.rs#L130) `try_process_ids`
- **심각도 및 우선순위:** Medium / 1순위
- **신뢰도:** Likely. 세션을 구분하지 않는 열거는 확인했지만, 두 사용자가 로그인한 실기에서는 재현하지 않았다.
- **문제 및 발생 조건:** 대상 탐색은 시스템 전체에서 이름이 `KakaoTalkUI.exe`인 프로세스를 모아 PID가 가장 작은 것을 고른다. 세션이나 소유자는 보지 않는다. 사용자 전환으로 두 명이 동시에 로그인해 있고 다른 사용자의 PID가 더 작으면 그 프로세스를 고른다.
- **실제 영향:** 권한이 없는 프로세스이므로 검증이 실패하고 관찰 상태에 머문다. 현재 사용자의 카카오톡은 정상인데도 차단되지 않고, "지원 확인되지 않은 카카오톡 빌드"라는 잘못된 안내가 나온다. 이어서 ISSUE-036이 발생한다.
- **코드·테스트 근거:** 저장소에 세션 ID를 조회하는 코드가 없다. 같은 열거 함수로 `csrss.exe`를 조회하자 여러 세션에 속하는 2개가 반환됐고, 둘 다 시작시각 조회는 실패했다.
- **반증 검토 및 보호 장치:** 검증이 fail-closed라 다른 사용자의 카카오톡을 변경하지는 않는다. `Global\` 뮤텍스는 이 상황을 막지 못한다. 차단기 중복만 다루고 카카오톡의 세션은 보지 않는다. README의 "2개 이상이면 1개만 관리" 고지는 다른 사용자의 프로세스를 고르는 경우를 설명하지 않는다.
- **호출 관계 및 영향 범위:** 상주 시작, 재탐색, `--apply`, `--off`가 이 함수를 쓴다. 열거 결과는 생존 PID 판정에도 쓰인다.
- **권장 수정 방향:** 현재 프로세스와 세션 ID가 같은 후보만 고른다. 생존 확인용 열거는 전체 범위를 유지해야 다른 세션의 기록을 죽은 것으로 오판하지 않는다.
- **회귀 테스트:** 후보 `(PID 100, 세션 1)`, `(PID 900, 세션 2)`를 세션 2에서 고르면 900이어야 한다. 같은 세션 후보가 없으면 `None`이어야 한다.

### [ISSUE-036] 시작시각을 읽을 수 없는 대상에서 재식별과 경고가 매 라운드 반복된다

- **위치:** [lifecycle.rs:108](crates/qt6-app/src/commands/watch/session/lifecycle.rs#L108) `refresh_target_on_restart`, [lifecycle.rs:196](crates/qt6-app/src/commands/watch/session/lifecycle.rs#L196) `announce_unverified_build`
- **심각도 및 우선순위:** Medium / 1순위 (ISSUE-035와 함께)
- **신뢰도:** Confirmed (반복 동작). 실사용 트리거는 ISSUE-035이며 Likely다.
- **문제 및 발생 조건:** 시작시각 조회가 실패하면 `0`으로 저장한다. `same_known_generation`은 `0`을 항상 다른 세대로 보므로, 같은 PID인데도 라운드마다 새 대상으로 처리한다.
- **실제 영향:** 상주의 재평가 간격 하한인 약 1초마다 로그 2줄과 경고 풍선이 나올 수 있다. 로그는 회전하므로 디스크를 채우지는 않지만, 이전 진단 기록이 빨리 밀려난다. 재시도 상태도 매번 초기화된다.
- **코드·테스트 근거:** 복사본에서 접근할 수 없는 프로세스를 대상으로 4회 호출하자 `unverified build`와 `target re-identified`가 각각 4회 기록됐다. 트레이가 없는 테스트이므로 풍선 표시는 코드 경로로만 확인했다([lifecycle.rs:210](crates/qt6-app/src/commands/watch/session/lifecycle.rs#L210)).
- **반증 검토 및 보호 장치:** `0`을 같은 세대로 보지 않는 것은 의도된 안전 규칙이고 테스트도 있다. 문제는 판정이 아니라 알림에 중복 제거가 없는 점이다. 자동 업데이트 확인은 실행당 1회로 제한되어 반복되지 않는다.
- **호출 관계 및 영향 범위:** `run_watch` 루프 → `refresh_target_on_restart` → `announce_unverified_build`. 기본 경로와 레거시 상주가 모두 해당한다.
- **권장 수정 방향:** 세대 판정은 그대로 둔다. 같은 PID에서 시작시각을 계속 읽지 못하면 "확인 불가" 상태로 한 번만 알리고, 재확인 간격을 늘린다.
- **회귀 테스트:** 시작시각이 계속 `None`인 같은 PID로 4회 재확인하면 알림은 1회, 변경은 0회여야 한다. 이후 시작시각을 읽게 되면 즉시 재식별해야 한다.

### [ISSUE-037] 버전을 고정하지 않은 stable 때문에 품질 게이트가 현재 실패한다

- **위치:** [helper.rs:125](crates/qt6-app/src/update/staging/helper.rs#L125), [rust-toolchain.toml](rust-toolchain.toml), [ci.yml:15](.github/workflows/ci.yml#L15), [release.yml:34](.github/workflows/release.yml#L34)
- **심각도 및 우선순위:** Low (런타임 영향 없음) / 1순위 (다음 배포를 막음)
- **신뢰도:** Confirmed (로컬 실행). 1.101.0을 쓰는 CI 실행 기록은 아직 없다.
- **문제 및 발생 조건:** Rust 1.101.0의 clippy가 `.and_then(&verified)`를 `needless_borrows_for_generic_args`로 거부한다. 마지막 CI는 1.100.1에서 통과했다. 두 워크플로 모두 최신 stable을 설치하므로 코드가 같아도 다음 실행은 실패할 것으로 보인다.
- **실제 영향:** 제품 동작은 정상이다. 다음 푸시와 릴리스 빌드가 clippy 단계에서 멈춰 긴급 수정 배포가 늦어질 수 있다.
- **코드·테스트 근거:** `cargo clippy ... -D warnings`가 이 1건으로 종료 코드 101을 냈다. 해당 린트를 허용하면 전체가 통과했다.
- **반증 검토 및 보호 장치:** 의존성은 `Cargo.lock`으로 고정되지만 컴파일러는 고정되지 않는다. `rust-toolchain.toml`도 `stable`만 지정한다.
- **호출 관계 및 영향 범위:** `ci`와 `release` 워크플로 전체.
- **권장 수정 방향:** 이 줄을 `.and_then(verified)`로 고친다. `rust-toolchain.toml`과 두 워크플로의 버전을 같은 값으로 고정하고, 버전 올리기는 별도 변경으로 다룬다.
- **회귀 테스트:** 고정한 버전에서 clippy가 종료 코드 0이어야 한다. 기존 헬퍼 선택 테스트도 통과해야 한다.

### [ISSUE-038] CI privacy scan이 파일 내용을 검사하지 않는다

- **위치:** [ci.yml:76-82](.github/workflows/ci.yml#L76-L82)
- **심각도 및 우선순위:** Low / 2순위
- **신뢰도:** Confirmed
- **문제 및 발생 조건:** `git ls-files`의 출력을 `Select-String`에 바로 넘긴다. PowerShell은 이 입력을 파일이 아니라 문자열로 취급하므로 파일 **이름**만 검사한다.
- **실제 영향:** 로컬 사용자 경로가 커밋돼도 CI가 "clean"으로 통과한다. 개인정보 보호 게이트가 있다고 믿게 되는 점이 문제다.
- **코드·테스트 근거:** 같은 명령은 0건을 냈지만, 각 항목을 파일로 읽게 바꾸자 이 감사 이전의 `PROJECT_AUDIT.md`에서 로컬 저장소 경로 11줄이 나왔다. 그 버전이 포함된 커밋의 CI는 성공으로 기록돼 있다.
- **반증 검토 및 보호 장치:** 확장자로 민감 파일을 막는 앞 단계는 파일명을 보는 것이 맞으므로 정상이다. 이번 검색에서 실제 사용자명이나 토큰 노출은 찾지 못했다. 이번 개정으로 해당 경로 11줄은 현재 파일에서 사라지지만 git 이력에는 남는다.
- **호출 관계 및 영향 범위:** `ci` 워크플로만 해당한다. 앱의 로그 마스킹([redact.rs](crates/qt6-app/src/runtime/redact.rs))과는 별개다.
- **권장 수정 방향:** `ForEach-Object { Get-Item -LiteralPath $_ }`를 거쳐 파일 내용을 읽게 한다. 수정하면 패턴을 정의한 `ci.yml`과 예시 경로를 적은 `RELEASE.md`가 검출되므로 예외를 좁게 둔다.
- **회귀 테스트:** 금지 경로가 든 임시 `.md`는 실패하고, 정상 파일은 통과해야 한다.

### [ISSUE-039] 살아 있는 다른 카카오톡의 복원 기록을 폐기한다

- **위치:** [journal.rs:236](crates/qt6-engine/src/journal.rs#L236) `retire_stale_generations`, [state.rs:410](crates/qt6-engine/src/state.rs#L410) `prepare_generation`
- **심각도 및 우선순위:** Low (레거시 경로와 다중 실행이 겹쳐야 함) / 2순위
- **신뢰도:** Confirmed (`FakeWin32` 재현)
- **문제 및 발생 조건:** 카카오톡 A의 광고 창을 레거시 방식으로 숨긴 뒤, PID가 더 작은 카카오톡 B가 실행된 상태에서 `--off`나 `--apply`를 실행하면 발생한다. 현재 대상과 PID가 다르다는 이유만으로 A의 기록을 종료 처리한다. A가 살아 있는지는 보지 않는다.
- **실제 영향:** A의 창은 숨겨진 채 남고, 이후 A를 대상으로 다시 복원해도 기록이 없어 복원되지 않는다. `--off`는 `NotOwned`를 실패로 세지 않으므로 다른 실패가 없으면 종료 코드 0이다. A를 재시작하면 회복된다.
- **코드·테스트 근거:** 실제 `Engine::apply`로 창을 숨긴 뒤 두 PID를 모두 생존 목록에 넣고 재현했다. 기록은 `NotOwned`로 끝났고, A로 돌아간 복원 결과는 0건, 창은 숨김 상태였다. 종료 코드 판정은 [restore.rs:100](crates/qt6-app/src/commands/restore.rs#L100)에 있다.
- **반증 검토 및 보호 장치:** `prune_dead_entries`는 살아 있는 PID를 남기지만 바로 뒤의 폐기 단계가 이를 무효로 만든다. 기본 레이아웃 경로는 이 저널로 복원하지 않으므로 영향이 없다.
- **호출 관계 및 영향 범위:** `apply`, `restore`, 상주 재탐색, 메뉴 복원, 종료가 `prepare_generation`을 공유한다.
- **권장 수정 방향:** 생존 목록이 있고 PID가 살아 있는 기록은 남긴다. 같은 PID에서 시작시각만 다르면 지금처럼 폐기한다. 처리하지 못한 기록이 남으면 `--off`가 성공으로 끝나지 않게 한다.
- **회귀 테스트:** A를 숨긴 뒤 A·B가 살아 있는 상태에서 B로 세대를 준비하면 A 기록이 남아야 한다. 이어서 A를 복원하면 창이 보여야 한다. A가 종료됐으면 `AlreadyGone`이어야 한다.

### [ISSUE-040] [업데이트 설치]를 거듭 누르면 거짓 실패 창이 뜬다

- **위치:** [update_round.rs:174](crates/qt6-app/src/commands/watch/round/update_round.rs#L174) `handle_menu_install_update_with`
- **심각도 및 우선순위:** Low / 3순위
- **신뢰도:** Confirmed (실행 경로)
- **문제 및 발생 조건:** 설치 메뉴는 누를 때마다 `--update` 프로세스를 띄운다. 첫 프로세스가 내려받는 동안 상주와 메뉴가 그대로 살아 있으므로 다시 누를 수 있다.
- **실제 영향:** 두 번째 프로세스가 설치 락을 얻지 못해 "업데이트 실패" 메시지 상자를 띄운다. 첫 업데이트는 정상으로 진행되므로 사용자가 결과를 오해한다.
- **코드·테스트 근거:** 중복 방지 플래그 [lock.rs:7](crates/qt6-app/src/update/staging/lock.rs#L7)은 프로세스 안에서만 유효하다. 기존 테스트 `install_update_requires_a_found_version`도 연속 호출에서 매번 실행을 시도하는 동작을 허용한다.
- **반증 검토 및 보호 장치:** 설치 락이 파일 교체를 한 번으로 제한하므로 실행 파일 손상으로 이어지지 않는다.
- **호출 관계 및 영향 범위:** 트레이 메뉴 → `spawn_update_process` → `run_update` → `prepare_update`.
- **권장 수정 방향:** 세션이 자식 프로세스 핸들을 보관하고, 살아 있으면 "이미 설치 중"이라고 안내한다. 자식이 실패로 끝나면 다시 누를 수 있어야 한다.
- **회귀 테스트:** 첫 자식이 실행 중일 때 두 번 누르면 실행은 1회여야 한다. 자식이 실패한 뒤 누르면 2회째 실행을 허용해야 한다.

### [ISSUE-041] 청소 대상에서 빠진 임시파일 이름이 있다

- **위치:** [sweep.rs:21](crates/qt6-app/src/update/staging/sweep.rs#L21) `sweep_stale_staging`, [sweep.rs:55](crates/qt6-app/src/update/staging/sweep.rs#L55) `is_atomic_tmp`
- **심각도 및 우선순위:** Low / 3순위
- **신뢰도:** Confirmed
- **문제 및 발생 조건:** 만드는 이름과 청소하는 이름이 다르다.
  - 내장 업데이터 사본 `qt6-updater_embedded_*.exe`: 옆 폴더에 업데이터가 없는 사용자가 업데이트할 때마다 생긴다([helper.rs:100](crates/qt6-app/src/update/staging/helper.rs#L100)).
  - 신호 임시파일 `*.signal-<id>.tmp`: 쓰기와 rename 사이에 강제 종료되면 남는다([exit_report.rs:124](crates/qt6-app/src/exit_report.rs#L124)).
- **실제 영향:** 디스크에 작은 파일이 쌓인다. 기능이나 복원 판정에는 영향이 없다.
- **코드·테스트 근거:** 25시간 지난 파일로 재현했다. `helper` 사본은 지워졌고 `embedded` 사본과 신호 임시파일은 남았다.
- **반증 검토 및 보호 장치:** 실패 경로는 사본을 직접 지우지만, 성공 경로에서는 업데이터가 자기 파일을 지우지 않는다. 트레이의 [기록 지우고 종료]는 `%APPDATA%` 폴더를 비우지만 `%TEMP%`는 대상이 아니다.
- **호출 관계 및 영향 범위:** `prepare_update`, `launch_pending_recovery`, 중지 요청·결과 저장.
- **권장 수정 방향:** 두 이름을 청소 목록에 더한다. 만드는 쪽과 청소하는 쪽이 접두사 상수를 공유하게 한다.
- **회귀 테스트:** 격리 폴더에서 25시간 지난 두 종류는 지워지고, 새 파일과 다른 프로그램의 파일은 남아야 한다.

### 검토 후 결함으로 올리지 않은 항목

| 후보 | 판단 |
|---|---|
| 저널 저장 뒤 은닉이 취소되면 재등장 차단기가 잘못 열림 | 다음 라운드에 다시 숨긴다. 60초 안에 좁은 경합이 5번 반복돼야 해서 현실성이 낮다 |
| 해시 읽기 실패 시 서명만으로 검증 통과 | 기본 경로는 헬퍼에 넘길 해시를 만들지 못해 적용되지 않는다 |
| 검증과 주입 사이 PID 재사용 | 프로세스를 연 뒤 이미지 이름과 해시를 다시 확인한다 |
| 원격 작업 시간 초과 뒤 DLL 해제로 카카오톡 충돌 | 작업이 끝나지 않으면 DLL과 메모리를 해제하지 않는다 |
| 업데이트 도중 중단으로 실행 파일 유실 | 백업, 해시, pending 표식, 설치 락으로 복구한다. 관련 교체 테스트 32건 통과 |
| SQL·셸·경로 조작 | SQL이 없다. 하위 프로세스는 셸 없이 인자 배열로 실행하고, 내려받는 주소는 서명과 고정 URL로 제한한다 |

## 5. Potential Functional Gaps

**확인된 공백**

- 여러 카카오톡을 동시에 관리하지 못한다. README에 고지된 제한이지만, 다른 세션을 고르는 문제(ISSUE-035)는 별개로 고쳐야 한다.
- 상주 중에는 설정 락을 상주가 계속 쥐고 있어, 다른 콘솔에서 `--register-startup`을 실행하면 5초 뒤 실패한다. 트레이 메뉴로는 바꿀 수 있다.

**가능성 높은 공백**

- `--update`가 상주 종료를 45초 안에 확인하지 못하면 종료 코드 6으로 끝나지만 중지 요청은 남는다([update_cmd.rs:72](crates/qt6-app/src/commands/update_cmd.rs#L72)). 상주가 뒤늦게 종료하면 아무도 다시 시작하지 않아 차단이 꺼진 채 남는다. [기록 지우고 종료] 확인 창이 열려 있으면 메인 루프가 멈추므로 이 조건이 성립할 수 있다. 실행으로 확인하지는 않았다.

**검증이 필요한 가설**

- 업데이트 확인 스레드가 패닉하면 채널 단절을 처리하지 않아 "이미 확인 중"에 머물 수 있다([update_round.rs:115](crates/qt6-app/src/commands/watch/round/update_round.rs#L115)). 패닉을 일으키는 입력은 찾지 못했다.
- `qt6_settings.startup-pending.json`이 손상되면 격리하지 않으므로 설정 읽기와 저장이 계속 실패할 수 있다([startup.rs:179](crates/qt6-app/src/commands/startup.rs#L179)). 원자 저장이라 앱 자체의 중단만으로는 생기기 어렵다.
- 창 제목 `카카오톡`이 고정값이다. 카카오톡이 언어 설정에 따라 메인 창 제목을 바꾼다면 창을 찾지 못한다. 실제 동작은 확인하지 못했다.

## 6. Documentation Mismatches

| 문서 | 불일치 | 권장 |
|---|---|---|
| [CLAUDE.md](CLAUDE.md) 문서 포인터 | 감사 문서의 조치 상태를 §10이라 하지만 §10이 없다 | §3.4와 §4로 수정 |
| [CLAUDE.md](CLAUDE.md) 종료 코드 | 4를 "관심 오류"로 적었다. [main.rs:13](crates/qt6-app/src/main.rs#L13)은 "관찰 오류"다 | 오타 수정 |
| [CLAUDE.md](CLAUDE.md) 종료 코드 | 6을 "권한·잠금 실패"로 적었다. 코드는 "권한·타깃 검증 실패"이고 실제로는 대상 미실행과 잠금 실패에도 쓴다 | 세 경우를 모두 적기 |
| [AGENTS.md:41](AGENTS.md#L41) | 이 파일의 ISSUE-003을 먼저 읽으라고 하지만 본문은 git 이력에만 있다 | 규칙의 핵심을 `AGENTS.md`에 직접 적기 |
| [README.md:93](README.md#L93) | "처음 찾은 프로세스"가 다른 로그인 사용자의 것일 수 있음을 알리지 않는다 | ISSUE-035 수정 후 "현재 로그인 세션"으로 명시 |
| [ci.yml:67](.github/workflows/ci.yml#L67) | 단계 이름은 로컬 경로를 막는다고 하지만 내용은 검사하지 않는다 | ISSUE-038 수정 |

## 7. Recommended Fix Plan

| 단계 | 작업 | 의존 관계 | 난이도 |
|---|---|---|---|
| 즉시 수정 | 1. ISSUE-037 린트 수정과 툴체인 고정 | 없음. 이후 변경의 CI를 위해 먼저 한다 | 낮음 |
| 즉시 수정 | 2. ISSUE-035 같은 세션의 대상만 선택 | 1 이후 | 낮음~중간 |
| 즉시 수정 | 3. ISSUE-036 알림 중복 제거 | 2와 함께 검증 | 낮음 |
| 안정성 개선 | 4. ISSUE-039 살아 있는 프로세스의 기록 보존 | 2 이후 | 중간 |
| 안정성 개선 | 5. ISSUE-038 privacy scan 수정 | 이 보고서 개정본이 먼저 반영돼야 통과 | 낮음 |
| 안정성 개선 | 6. ISSUE-040 설치 중복 방지, `--update` 시간 초과 처리 | 없음 | 낮음~중간 |
| 안정성 개선 | 7. ISSUE-041 청소 목록 보완 | 없음 | 낮음 |
| 구조 개선 | 8. 대상 선택을 `(PID, 세션, 시작시각)` 후보를 받는 순수 함수로 분리 | 2와 함께 하면 효율적 | 중간 |

문서 수정(§6)은 관련 코드 변경과 함께 처리한다.

## 8. Test Recommendations

- **단위:** §4의 회귀 테스트. 특히 세션별 대상 선택, 시작시각 조회 실패, 살아 있는 두 PID의 저널.
- **통합:** 설치 프로세스의 실행 중·실패·재시도 상태. `--update` 시간 초과 뒤 상주가 늦게 종료하는 경우.
- **테스트 격리:** `sweep_stale_staging_never_panics`가 실제 `%TEMP%`를 청소한다([sweep.rs](crates/qt6-app/src/update/staging/sweep.rs)). 폴더를 인자로 받게 해 격리하고, 무엇을 지우고 남기는지 검증한다.
- **동시성:** 상주 루프(`run_watch`), 종료(`teardown`), 헬퍼 기동(`ensure_running`)은 CodeGraph에서 가까운 테스트 호출자가 확인되지 않았다. 가짜 헬퍼로 기동 중 중지, 헬퍼 조기 종료, 응답 시간 초과를 검증한다.
- **실기 E2E:** 적용 → 복원 → 카카오톡 재시작 → 절전 복귀. 업데이트 전체 사이클.
- **플랫폼:** 두 사용자가 동시에 로그인한 Windows 11, Windows 10 x64.
- **CI:** privacy scan에 일부러 실패하는 입력을 넣어 게이트가 동작하는지 확인한다.

## 9. Final Assessment

| 항목 | 평가 | 근거 |
|---|---|---|
| 기능 정확성 | 양호 | 판정·검증·복원 테스트 통과. 다른 세션 대상 선택은 결함 |
| 안정성 | 양호 | 백오프, 시간 제한, 단일 실행 보호가 있다. 시작시각 조회 실패 시 알림이 반복된다 |
| 데이터 무결성 | 양호 | 원자 저장과 선기록이 있다. 다중 실행 시 레거시 복원 기록이 유실된다 |
| 오류 복구 | 양호 | 업데이트 롤백과 잔재 감지가 있다. 강제 종료와 절전 복귀는 실기 미검증 |
| 호환성 | 보통 | x64 빌드와 테스트는 Windows 11에서 통과. Windows 10과 다중 사용자는 미검증 |
| 테스트 신뢰도 | 보통~양호 | 330건 통과. 상주 루프와 실제 카카오톡 E2E가 비어 있고 CI 게이트 2개에 문제가 있다 |

**가장 먼저 수정할 문제**

1. **ISSUE-037:** 다음 배포를 막을 수 있고 수정이 작다.
2. **ISSUE-035:** 사용자 전환 환경에서 핵심 기능이 동작하지 않을 수 있다.
3. **ISSUE-036:** 같은 상황에서 반복 경고로 문제를 키운다.

## 10. 조치 결과 (2026-12-25 조치, 2026-12-26 `main` 푸시. 릴리스는 미게시)

| 항목 | 조치 | 회귀 테스트 |
|---|---|---|
| ISSUE-035 | 현재 로그인 세션의 후보만 고르는 순수 함수 `rank_session_targets`로 분리. 생존 판정은 전체 세션을 유지 | `target_selection_stays_in_the_current_session`, `target_selection_prefers_an_identifiable_process` |
| ISSUE-036 | 시작시각을 읽지 못하는 같은 PID는 1회만 알리고 관찰 모드를 유지. 읽게 되면 바로 재식별 | `unreadable_target_is_announced_once_until_it_becomes_readable` |
| ISSUE-037 | 린트 수정. `rust-toolchain.toml`과 두 워크플로를 1.101.0으로 고정 | clippy 종료 코드 0 |
| ISSUE-038 | 내용을 읽는 `scripts/privacy_scan.ps1`로 교체. 예외는 `<이름>` 형식과 픽스처 사용자 `me`뿐이다 | `scripts/test_privacy_scan.ps1` (유출 4종과 로그 파일 거부, 정상 파일 통과) |
| ISSUE-039 | 죽었다고 확인된 다른 PID의 기록만 닫음. 처리하지 못한 기록이 남으면 `--off`가 종료 코드 5와 안내를 냄 | `another_live_process_keeps_its_restore_record` |
| ISSUE-040 | 세션이 설치 프로세스를 보관하고 실행 중이면 안내만 함 | `install_update_runs_one_installer_at_a_time` |
| ISSUE-041 | 빠진 이름 2종 추가. 만드는 쪽과 청소하는 쪽이 접두사 상수를 공유 | `stale_staging_copies_are_swept_only_from_the_given_folder`, `sweep_stale_appdata_tmps_keeps_fresh_foreign_and_managed_files` |
| §5 `--update` 시간 초과 | 자기가 낸 중지 요청을 거둬 상주를 유지. 이미 종료 중이면 최대 30초 더 기다려 이어서 진행 | `only_an_abandoned_update_withdraws_its_own_stop_request`, `update_waits_for_a_watcher_that_is_already_shutting_down` |
| §5 업데이트 확인 중단 | 결과 없이 끝난 확인을 실패로 처리해 재시도 허용 | `update_check_that_ends_without_a_result_can_be_retried` |
| §5 손상된 pending 파일 | 격리하고 1회만 오류로 알림 | `damaged_pending_change_is_quarantined_and_does_not_block_settings` |
| §5 상주 중 시작프로그램 등록 | 잠금 구조는 유지. 오류와 README에 트레이 메뉴와 `--stop`을 안내 | `busy_settings_error_names_the_available_alternatives` |
| §6 문서 불일치 | `CLAUDE.md`, `AGENTS.md`, `README.md`, `docs/RELEASE.md` 수정. 감사 문서의 조치 상태는 이 절이다 | 해당 없음 |
| §8 헬퍼 생명주기 | 적용 대기를 분리하고 가짜 헬퍼 프로세스로 검증 | `reflow::runtime::tests`의 5건 (적용·복원, 기동 중 중지, 조기 종료, 기동 시간 초과, 무응답) |
| §8 테스트 격리 | 청소 테스트가 실제 `%TEMP%`를 건드리지 않게 폴더를 주입 | ISSUE-041과 같음 |

권장안과 다르게 한 점이 하나 있다. ISSUE-036의 재확인 간격은 늘리지 않았다. 조회 비용이 카카오톡을 기다릴 때와 같고, 간격을 늘리면 읽을 수 있게 된 시점의 재식별이 늦어진다.

### 검증

| 검증 | 결과 |
|---|---|
| `cargo test --workspace --locked` (x64, Rust 1.101.0) | 347건 통과, 0 실패 |
| `sign_update` 예제 테스트 | 4건 통과 |
| `cargo fmt --check`, `cargo clippy ... -D warnings` | 통과 |
| `test_privacy_scan.ps1`, `privacy_scan.ps1` | 통과 |
| 네이티브 헬퍼 | C 코드 변경이 없어 다시 빌드하지 않음 |
| GitHub Actions (`b581760`) | `ci` 통과, `release` 수동 빌드 통과 (run 51870194441, 51870211058) |
| 로컬 릴리스 빌드 (x64, 미서명) | 네이티브 셀프테스트와 `--self-check` 통과 |

### 남은 항목

- 새 버전 게시: `update.json` 서명키가 있는 PC에서 [docs/RELEASE.md](docs/RELEASE.md) 절차로 진행해야 한다.
- 실제 카카오톡 적용·복원, 두 사용자 동시 로그인, Windows 10, 절전 복귀, 전체 업데이트 사이클은 여전히 NOT_RUN이다. ISSUE-035는 합성 후보로만 검증했다.
- 상주 루프 전체(`run_watch`, `teardown`)는 프로세스를 끝내는 구조라 통합 테스트가 없다.
- 여러 카카오톡 동시 관리는 고지된 제한으로 유지한다.
- 창 제목 `카카오톡` 고정은 실제 동작을 확인하지 못해 바꾸지 않았다.
- `--update`가 거둔 요청에 다른 `--stop`이 합류해 있었다면 그 `--stop`은 시간 초과(종료 코드 5)로 끝난다.
