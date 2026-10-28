# Project Audit

> 이 감사는 기존 HWND 차단 구현의 기록이다. 이후 기본 레이아웃 제거와 내부
> 실행기 패키징이 추가됐다. 현재 변경의 실기 근거는
> [레이아웃 조사](docs/REFLOW_INVESTIGATION_2026-10-28.md)에 따로 기록한다.

감사 일시: 2026-10-28 / 감사 범위: 기능 구현·런타임 안정성 One-Shot /
원칙: 코드 수정 없음, 리포트만 작성

## 1. Executive Summary

* **프로젝트 전체 상태:** 5-크레이트 Rust 워크스페이스(`qt6-core`, `qt6-win32`,
  `qt6-engine`, `qt6-app`, `qt6-updater`)는 빌드·fmt·clippy·61개 테스트를 모두
  통과한다. 핵심 경로(관찰 → 판정 → 게이트 → 은닉 → 저널 → 복원)는 fail-closed
  설계가 코드로 강제되어 있고, 읽기 전용 기본값·PID 경계·핸들 재사용 펜스·저널
  소유권 재확인이 실제로 동작한다.
* **전체 위험도:** 핵심 광고 은닉/복원 기능은 안정적이나, **셀프 업데이트는
  실제로 동작하지 않는다** (스테이징·교체까지 가도 항상 롤백된다). 이를 제외하면
  확인된 문제는 Low~Medium에 머문다.
* **가장 중요한 문제 3개:**
  1. `[ISSUE-001]` 셀프 업데이트가 항상 롤백된다 (High, Confirmed).
  2. `[ISSUE-002]` 복원(`--off`/`--restore-and-exit`) 경로에 설정 직렬화 락이
     없어 동시 실행 시 저널 유실 가능성이 있다 (Medium, Likely).
  3. `[ISSUE-003]` 서명 지문 검사가 자기비교로 vacuous하고 버전 검사가
     비활성화되어 있다 — 문서는 "서명 확인"을 주장한다 (Low, Confirmed).
* **데이터 손상/유실 가능성:** 저널은 tmp+rename 원자 교체와 손상 시
  `.corrupt-*.bak` 자가 치유를 갖추었다. 전원 손실·크래시 시점(은닉 후 저장 전)에
  복원 기록이 빠질 수 있으나, 방향은 "광고가 숨겨진 채 남음"이라 안전 측이다.
  다만 `[ISSUE-002]`의 동시 쓰기 interleaving은 손상된 저널 전체 리셋으로
  확대될 수 있다.
* **가장 먼저 수정해야 할 영역:** 업데이터 readiness handshake의 앱 측 구현
  (`[ISSUE-001]`) — 문서화된 `--update` 기능이 사실상 dead path이다.

## 2. Project Understanding

* **프로젝트 목적:** Qt6 기반 카카오톡(`KakaoTalkUI.exe`) 하단 배너 광고를
  외부 프로세스에서 `SW_HIDE`로만 은닉하는 fail-closed 광고 차단기.
  주입·후킹·DNS/hosts 변경을 하지 않는다.
* **주요 entrypoint:** `crates/qt6-app/src/main.rs::main` (CLI 디스패치)
  → `run_shadow`(기본) / `run_apply` / `run_watch` / `run_restore` /
  `run_check_update` / `run_update` / `run_startup` / `run_inspect` /
  `run_dump_tree` / `run_self_check`.
* **핵심 모듈:**
  - `qt6-core` (`model`/`signals`/`evaluate`/`profile`/`graph`): 순수 판정,
    I/O 없음. 5종 복합 강한 신호가 모여야 `ConfirmedAd`.
  - `qt6-win32` (`real`/`snapshot`/`process`/`hook`/`single_instance`/
    `startup`): Win32 읽기 열거 + `SW_HIDE`/`SW_SHOWNA` 최소 액션.
  - `qt6-engine` (`state`/`gate`/`journal`/`verifier`): 상태 기계 +
    `MutationSafetyGate` + `RestoreJournal` + 타깃 검증.
  - `qt6-app` (`update/*`: manifest/http/staging): ed25519 서명 매니페스트,
    스트리밍 다운로드·해시 검증, 헬퍼 인계.
  - `qt6-updater` (`lib`/`transaction`/`main`): 원자 교체(옆 복사 후 rename),
    준비 handshake, 실패 시 롤백.
* **데이터 저장 방식:** 파일 기반. `%APPDATA%\KakaoTalkQt6AdBlocker\` 아래
  `restore_journal.json`(tmp+rename 원자 저장), `qt6_settings.json`,
  `qt6_adblock.log`(1MB×3세대 회전). 레지스트리 HKCU Run에 `--watch`
  섀도우 자동시작만 등록한다(자동 `--apply` 등록 금지).
* **외부 의존성:** 실행 중 `KakaoTalkUI.exe` (읽기 열거 + ShowWindow 대상),
  GitHub Releases (매니페스트·아티팩트, ed25519 서명 고정 + URL pinning),
  Windows Win32/COM (WinEventHook, ToolHelp, 레지스트리).
* **핵심 실행 흐름:**

```text
Entry (CLI flag) → load_profile → discover_target_pid (ToolHelp, 정렬·결정적)
  → verify_current_build (이름·해시·시작시각; 서명/버전은 vacuous/미사용, ISSUE-003)
  → collect_snapshot (PID 필터, AdFit 서브트리 증거, 상한 적용)
  → evaluate_window / evaluate_with_profile (I04/I06/I07 강제)
  → MutationSafetyGate::decide (I01/I02/I03/I05/I06/I09/I15/I16)
  → Allow 시: TOCTOU 재확인 → SW_HIDE → journal.record_hide
  → 종료·OFF 시: journal.restore_all (PID·시작시각·클래스·was_visible 재확인 후 SW_SHOWNA)
```

업데이트 흐름:

```text
--update → check_for_update (서명 검증·URL pin·버전 비교·만료 검사)
  → prepare_update (파일락 + 헬퍼 검증 + 스트리밍 다운로드·해시 검증)
  → launch_helper → exit(0) → 헬퍼: 프로세스 종료 대기 → 원자 교체
  → relaunch + readiness handshake → [ISSUE-001: 항상 실패·롤백]
```

## 3. Audit Coverage & Limitations

* **실제 확인한 주요 모듈:** `main.rs` 전체 디스패치·`run_apply`·`run_watch`·
  `run_restore`·`verify_current_build`, `state.rs` (`shadow`/`apply`/`restore`),
  `gate.rs` (`decide` 전체), `journal.rs` (저장·복원 전체), `evaluate.rs`·
  `signals.rs`·`profile.rs` (판정 전체), `real.rs` (열거·은닉 전체),
  `snapshot.rs`·`process.rs`·`single_instance.rs`·`hook.rs`·`startup.rs`(부분),
  `manifest.rs`·`http.rs`·`staging.rs` (업데이트 클라이언트 전체),
  `qt6-updater/lib.rs`·`transaction.rs`·`main.rs` (헬퍼 전체),
  `verifier.rs`, `log.rs`, `config.rs`, `settings.rs` (저장 부분).
* **CodeGraph 관련:** 본 환경에는 CodeGraph MCP가 없어 **사용하지 않았다.**
  대신 `muse.search`(ripgrep 의미론) + 파일 직접 열람으로 caller/callee를
  추적했다: `main → Engine::{shadow,apply,restore} → {collect_snapshot,
  evaluate_*, decide, journal} → Win32Backend::{hide_window,
  show_window_noactivate}` 및
  `run_update → check_for_update → prepare_update → launch_helper →
  helper::update_executable_with → PreparedInstall::prepare/commit`.
  (작업 트리 루트의 `.codegraph/`는 untracked 로컬 산출물이며 감사에 사용하지
  않았다.)
* **실행한 테스트·검사 (2026-10-28 본 세션):**
  - `cargo test --workspace`: 61 passed, 0 failed
    (qt6-app 16, qt6-core lib 3 + oracle 2 + unit 10, qt6-engine safety 13,
    qt6-updater swap 13, qt6-win32 lib 1 + fake_snapshot 3).
  - `cargo fmt --all -- --check`: clean (exit 0).
  - `cargo clippy --workspace --all-targets`: 린트 0건 (증분 캐시 하드링크
    환경 경고만; 코드 경고 아님).
* **확인하지 못한 환경/외부 서비스:**
  - 실 카카오톡 프로세스 대상 라이브 검증은 본 감사에서 재실행하지 않았다
    (이전 세션의 PID 5708 실측 기록이 있으나 본 감사 실행분이 아니므로
    근거로 사용하지 않는다).
  - `--update` end-to-end (실 바이너리 교체 — 설치본 변경이므로 미실행),
    github.com 대상 `--check-update` 네트워크 경로 (미실행),
    다중 CLI 동시 실행 race 재현 (미실행 — 코드 증거 기반 Likely로만 분류).
* **분석상의 한계:** `CLAUDE.md`·`AGENTS.md`는 저장소에 존재하지 않아
  확인할 수 없었다 (지시문이 가정한 파일이 없음 — §6 참조).
  `docs/research/` 하위와 `QT6_REA_FIELD_PLAYBOOK.md` 등 루트 계획 문서는
  감사 범위에 필요한 최소 한도만 참조했다.
* **반증 시도 후 기각한 후보 (이슈 아님):**
  - 다중 `KakaoTalkUI.exe` 시 비결정적 타깃 선택 → 기각: `find_pids_by_name`
    (`real.rs:225-237`)이 정렬 후 반환하므로 최소 PID로 결정적이다.
  - 자식 열거 256 상한·스냅샷 512 상한에 의한 오은닉 → 기각: 잘림은
    `Some(부분)`/스킵으로만 나타나 `has_adfit_child=true`를 만들어낼 수
    없고, 판정은 fail-closed(ObserveOnly/Ignore) 방향이다.
  - `ShowWindow` 반환값 해석 오류 의심 → 기각: `hide_window`(`real.rs:184-194`)은
    FALSE 반환 시 생존 재확인 후 Ok이며, 이미 숨겨진 창은 건너뛴다.
  - 30초 드리프트 검사 공백 → 기각: 공백 기간 중 대상은 여전히 검증된
    구 빌드 프로세스(메모리 내 이미지 불변)이므로 오조작이 아니다.
  - `WindowGraph` 미사용 → production risk 아님(§5에서 dead-code로만 기록).

## 4. High-Risk Issues

### [ISSUE-001] 셀프 업데이트가 항상 롤백된다 — readiness handshake의 앱 측 구현 부재

* **위치:** `crates/qt6-updater/src/main.rs:109-119`,
  `crates/qt6-updater/src/lib.rs:301-352` (`launch_verified`),
  `crates/qt6-app/src/update/staging.rs:322-324`,
  `crates/qt6-app/src/main.rs:659-712` (재실행 바이너리 기본 동작).
* **우선순위:** High
* **신뢰도:** Confirmed
* **문제:** `--update`가 스테이징·교체까지 성공해도, 헬퍼의 새 버전 기동
  검증(`launch_verified`)이 항상 실패하여 `RelaunchFailed` →
  `restore_previous_version`으로 되돌아간다. 즉 업데이트가 절대 정착하지
  않는다.
* **발생 조건:** 항상. `staging.rs:322-324`는 manifest의 sha256(항상 64자)을
  `--sha256`으로 전달하고, 헬퍼 `main.rs:118`은 sha256이 있으면
  `readiness_timeout: Some(60s)`을 설정한다. `launch_verified`는 자식이
  `QT6ADB_UPDATE_READY_FILE` 경로에 자신의 pid를 기록하기를 요구하지만,
  **그 파일을 기록하는 코드가 `qt6-app` 어디에도 없다**
  (전수 검색: `READY_FILE_ENV` 쓰기는 헬퍼의 `.env()` 설정 한 곳뿐).
  재실행된 바이너리는 인자 없이 기동되어 기본 1회성 shadow(`poll_rounds`
  기본값 1, `main.rs:89-90, 659-661`)를 수행하고 곧바로 종료하므로,
  실제로는 60초 대기 전에 `"app exited before readiness"`로 실패한다.
* **영향:** 문서화된 `--update`(README "원자적 교체 수행")가 사실상 dead path.
  사용자는 항상 구 버전에 머문다. 롤백 자체는 안전하게 동작하므로 벽돌·손상
  위험은 없다 (fail-closed 방향의 기능 실패).
* **근거:** 코드 전수 추적. 헬퍼 단위 테스트(`swap.rs:61-131`)는 전부
  `UpdateOptions { relaunch: false, ..Default::default() }`
  (즉 `readiness_timeout: None`) 경로만 커버하므로 이 프로덕션 경로를
  검증하지 않는다 — 테스트가 통과해도 프로덕션 동작을 보증하지 않는
  대표 사례다.
* **반증 확인:** `sanitize_command_env`가 handshake 변수를 지우는지 의심했으나
  `lib.rs:316-318`에서 sanitize 후 `.env(READY_FILE_ENV, …)`를 설정하므로
  전달 자체는 정상이다. `wait_for_process_exit`·교체 트랜잭션도 정상이다.
  문제는 순전히 앱 측 ready 신호 부재이며, 이를 막는 보호 장치는 없다.
* **호출/영향 범위:** caller: `run_update(main.rs:269-311)` →
  `staging::apply_update/launch_helper` → `qt6-updater(main)` →
  `update_executable_with(readiness Some)` → `launch_verified` → 항상
  `RelaunchFailed` → `restore_previous_version` + 구버전 relaunch.
  영향 모듈: 업데이트 파이프라인 전체. 은닉/복원 경로와는 독립적이다.
* **권장 수정 방향:** 앱 시작 경로(`main` 진입 직후, 파싱 전이든 후든)에
  `QT6ADB_UPDATE_READY_FILE` 환경변수가 있으면 자신의 pid를 기록하고
  즉시 flush한 뒤(250ms 안정 조건이 있으므로 1회 기록이면 충분),
  해당 변수를 자식에게 물려주지 않도록 한다. 또는 헬퍼 측에서
  `--relaunch-arg`로 `--watch`가 아닌 1회성 ready 신호 모드를 명시적으로
  전달하는 방식으로 계약을 바꾼다. 어느 쪽이든 swap 테스트에
  `readiness_timeout: Some(..)` + 가짜 ready 작성기 자식을 사용한
  end-to-end 케이스를 추가한다.
* **필요한 회귀 테스트:** (a) `update_executable_with`에
  `readiness_timeout: Some(2s)` + ready 파일을 200ms 내 기록하는 더미
  자식(`cmd /c echo %PID% > file` 상당)을 relaunch 대상으로 지정 →
  성공해야 한다. (b) ready를 기록하지 않는 자식 → `RelaunchFailed` +
  이전 버전 복원을 단언한다. (c) 앱 바이너리 수준: `QT6ADB_UPDATE_READY_FILE`
  설정 후 앱 실행 시 파일에 자기 pid가 기록되는지 단언한다.

### [ISSUE-002] 복원 경로에 설정 직렬화 락이 없어 동시 실행 시 저널 유실 가능

* **위치:** `crates/qt6-app/src/main.rs:836-895` (`run_restore`),
  락 획득 지점 `main.rs:337` (`run_watch`), `main.rs:758` (`run_apply`)에만
  존재. 저널 저장 `crates/qt6-engine/src/journal.rs:126-141`,
  설정 저장 `crates/qt6-app/src/settings.rs:53-61`.
* **우선순위:** Medium
* **신뢰도:** Likely (재현 미실행 — 설치본·실행 중 인스턴스에 영향을 줄 수
  있어 본 감사에서 동시 실행 재현을 수행하지 않음)
* **문제:** `--apply`/`--watch`는 `ConfigMutex`로 직렬화되지만,
  `--off`/`--restore-and-exit`(`run_restore`)는 `InstanceMutex`도
  `ConfigMutex`도 획득하지 않는다. 따라서 상주 `--watch` 실행 중
  `--off`를 실행하거나, 두 CLI를 동시에 실행하면 저널 파일을 동시에
  읽고·쓴다.
* **발생 조건:** (a) `--watch`(세션 전체 락 보유) 실행 중 `--off` 실행,
  (b) `--apply`와 `--restore-and-exit`의 동시 기동. (a)는 상주 등록된
  사용자가 복원을 시도하는 현실적 시나리오다.
* **영향:** 저널 저장은 tmp+rename 원자 교체라 파일 자체는 깨지지 않지만
  last-writer-wins로 한쪽의 기록이 통째로 유실된다. 최악의 interleaving
  (고정 `*.tmp` 이름에 두 프로세스가 동시 `fs::write`)에서는 찢긴 tmp가
  rename되어 다음 load에서 JSON 파싱 실패 → 저널 전체가
  `.corrupt-*.bak`으로 격리되고 빈 저널로 자가 치유된다
  (`journal.rs:91-101`). 즉 숨긴 창들의 복원 기록이 전부 사라져,
  카카오톡 재시작 전까지 광고 창이 숨겨진 채 남는다 (복원 보장 R01~R07의
  계약 위반; 방향은 benign이나 무결성 위반이다).
* **근거:** 디스패치(`main.rs:147-150`)가 락 없이 `run_restore`를 직접
  호출함. `save()`가 `with_extension("tmp")` 고정명을 쓰고 `O_EXCL` 없이
  `fs::write`함 (`journal.rs:137-139`, `settings.rs:59-61`).
  `restore_all`의 `NotOwned`/`Failed` 미표시 정책(재시도 가능 설계)과
  결합하면, 유실된 기록은 자동 복구되지 않는다.
* **반증 확인:** 단일 인스턴스 가드(`guard_single_instance`)가 막아주는지
  확인했으나 `run_restore`는 호출하지 않는다. 로그 회전도 동일 패턴이나
  로그는 감사 추적용이라 영향이 경미하다. rename 원자성이 파일 깨짐은
  막지만 기록 유실(last-writer-wins)은 막지 못한다.
* **호출/영향 범위:** caller: CLI `--off`/`--restore-and-exit` →
  `RestoreJournal::load/save` + `restore_all`. 영향 모듈: 저널·설정 파일.
  은닉 판정 로직과는 독립적이다.
* **권장 수정 방향:** `run_restore` 진입 시 `ConfigMutex` 획득을 시도하되,
  `--watch`가 락을 장기 보유하므로 무한 대기가 아닌 짧은 타임아웃+명확한
  에러 메시지(`watch 실행 중이면 먼저 종료`)를 둔다. 또는 복원에만 쓰는
  별도 파일락 + `create_new(O_EXCL)` 기반 tmp 고유화(`unique_staging_path`
  패턴 재사용)로 torn-write를 원천 제거한다.
* **필요한 회귀 테스트:** (a) Concurrency: 두 스레드/프로세스가 번갈아
  `record_hide`+`save` / `load`+`restore_all`+`save` 수행 후 최종 저널이
  양쪽 기록의 합집합과 일치하는지 (현재 코드에서 실패해야 함).
  (b) 손상 주입: tmp에 찢긴 JSON을 rename한 뒤 load가 `.corrupt-*.bak`
  격리 + 빈 저널로 복구되는지 (현재 자가 치유는 있으나 격리 시 기록
  전멸을 경고 로그로 남기는지 단언).

### [ISSUE-003] 서명 지문 검사가 자기비교이며 버전 검사가 비활성화됨

* **위치:** `crates/qt6-app/src/main.rs:715-737` (`verify_current_build`),
  `crates/qt6-engine/src/verifier.rs:56-90`.
* **우선순위:** Low
* **신뢰도:** Confirmed
* **문제:** `verify_current_build`은 관측된 서명 지문으로
  `Some(&profile.binary.signer_thumbprint)` — 즉 기대값 그 자체를 전달한다
  (`main.rs:732-736`). `matches!`는 항상 성공하므로 서명 검사는 vacuous하다.
  버전 검사는 명시적 `None`으로 건너뛴다 (`main.rs:737`, "해시 일치면 통과"
  주석). 문서가 주장하는 "이름·해시·서명·버전·생성시각 복합 확인" 중 실제로
  동작하는 것은 파일명·SHA-256·생성시각뿐이다.
* **발생 조건:** 항상 (검사 자체가 무력화되어 있음).
* **영향:** 실질 방어는 디스크 파일 SHA-256 핀이 담당하므로 당장의 우회
  가능성은 없다 (second-preimage 비현실적). defense-in-depth 2개 층이
  없는 것과 같고, 문서 주장과의 불일치가 사용자에게 과도한 확신을 준다.
* **근거:** 코드 직접 확인 + 주석이 스스로 인정함. 서명 지문을 실제로 읽는
  Authenticode/WinVerifyTrust 호출이 코드베이스 어디에도 없다 (전수 검색).
* **반증 확인:** 해시 검사가 강력하므로 Critical/High이 아님을 확인했다.
  실행 중 프로세스와 디스크 파일의 TOCTOU(카카오톡 자체 업데이트 후 실행
  중 구 프로세스)는 불일치 시 무조작으로 끝나 fail-closed임을 확인했다.
* **호출/영향 범위:** caller: `run_apply`·`run_watch`(시작·30초 드리프트)·
  `run_shadow`(표시용). 영향: 빌드 신뢰 판단. 은닉 판정·저널과는 독립.
* **권장 수정 방향:** (i) 실제 Authenticode 서명 읽기 구현 또는
  (ii) 문서·주석을 "해시 핀 기반 검증"으로 정정하고 `verify()` 시그니처에서
  `signer_thumbprint: Option` 자기비교 함정을 제거 (예: `expected`와
  `observed`를 구분하거나, 미구현 검사는 컴파일 수준에서 불가능하게).
* **필요한 회귀 테스트:** 위조 시나리오 단언 — 기대 지문과 다른 지문을
  `observed`로 전달하면 반드시 `Unverified`여야 한다 (현재 구조에서는 이
  테스트를 `verify_current_build` 수준에서 작성할 수 없음 — 그 자체가
  설계 결함의 증거).

### [ISSUE-004] 죽은 프로세스의 저널 항목이 영구히 쌓인다

* **위치:** `crates/qt6-engine/src/journal.rs:186-260` (`restore_all`).
* **우선순위:** Low
* **신뢰도:** Confirmed
* **문제:** `NotOwned`(pid·시작시각 불일치)와 `Failed` 경로는 `restored`로
  표시하지 않는다 (카카오톡 미실행 상태의 재시도 가능성을 위한 설계).
  그러나 pid가 죽은 프로세스의 항목은 **영원히** 복원 가능해질 수 없다
  (동일 pid 재사용 시에도 시작시각이 다르므로 펜스에 걸림, I09).
  삭제·정리 경로가 없어 카카오톡 재시작·업데이트를 반복할수록
  `entries`가 단조 증가하고, 매 복원 리포트에 `NotOwned` 노이즈가 쌓인다.
* **발생 조건:** `--apply`로 은닉한 뒤 카카오톡이 재시작/업데이트되어
  pid·시작시각이 바뀌고, 그 뒤 `--off`/watch 종료 복원이 실행될 때마다.
* **영향:** 저널 파일 서서히 증가 (항목당 수백 바이트, 실용상 미미),
  복원 리포트 노이즈. 오복원은 펜스가 막으므로 안전 영향 없음.
* **근거:** 코드 직접 확인. 항목이 다시 유효해질 수 있는 경우는
  동일 pid + 동일 시작시각뿐이며, 이는 살아있는 동일 프로세스를 의미하므로
  "죽은 항목의 부활"은 불가능하다 — 즉 현재 정책은 재시도 가능성보다
  영구 잔재를 남긴다.
* **반증 확인:** 미실행 시 재시도 설계 의도는 정당하나, "프로세스 사망이
  확정된 항목"과 "일시적 미실행"을 구분하지 않는 점이 결함이다.
  `PidWatch`·`is_process_alive` 등 생존 확인 수단이 이미 존재한다.
* **호출/영향 범위:** `restore_all` 호출자(`run_restore`, watch 종료 복원).
  영향은 저널 크기·리포트 품질에 국한.
* **권장 수정 방향:** 복원 시 `is_process_alive(entry.pid)`가 false이고
  시작시각도 현재 타깃과 다르면 항목을 `AlreadyGone` 상당으로 종료시키는
  정리 정책 추가 (단, 타깃 미실행 시 전체 삭제로 오판하지 않도록
  "타깃 실행 중 + 해당 pid 사망" 조건으로 한정).
* **필요한 회귀 테스트:** 죽은 pid 항목 3 + 살아있는 항목 1을 가진 저널로
  `restore_all` 실행 시, 죽은 항목이 정리되고 살아있는 항목만
  `Restored/Failed`로 보고되는지 단언.

### [ISSUE-005] 타깃 재시작 후 WinEventHook이 재연결되지 않는다

* **위치:** `crates/qt6-app/src/main.rs:373` (최초 1회 설치),
  `main.rs:418-436` (pid 재발견, 후크 미갱신),
  `crates/qt6-win32/src/hook.rs:69-111` (`install(target_pid)`).
* **우선순위:** Low
* **신뢰도:** Confirmed
* **문제:** `--watch`는 시작 시 `spawn_hook_thread(pid, …)`로 구 카카오톡
  pid에 후크를 건다. 타깃 재시작 시 `pid` 변수는 갱신되지만 후크는 구 pid에
  묶인 채 남는다. 이후 이벤트 경로는 죽은 pid를 관찰하므로 무음이 되고,
  주기 재평가(`tick_ms` 폴링)로만 동작한다.
* **발생 조건:** `--watch` 실행 중 카카오톡 재시작.
* **영향:** 기능 정확성 영향 없음 (폴링 폴백이 커버, `due_full` 경로).
  이벤트 기반 즉시성이 사라져 광고 재등장 감지 지연 + CPU 폴링 증가.
  사용자는 로그로 인지할 수 없다 (무음 성능 저하).
* **근거:** 코드 직접 확인. 후크 스레드 재시작·세대 교체 호출이 재발견
  분기에 없음. `HOOK_SLOT` 세대 가드·`dropped_count` 등 후크 자체 설계는
  견고하다.
* **반증 확인:** 폴백이 있으므로 장애가 아님을 확인. 구 pid 후크가 새
  프로세스에 오작동할 가능성은 `SetWinEventHook`의 pid 스코핑으로 없음.
* **호출/영향 범위:** `run_watch` 루프 한정. 은닉·복원·업데이트와 독립.
* **권장 수정 방향:** pid 재발견 시 기존 `stop_tx`로 구 후크 스레드 종료 후
  `spawn_hook_thread(new_pid, …)` 재설치 + 로그 명시
  (`hook rearmed pid=…`). 실패 시 폴링 폴백 유지.
* **필요한 회귀 테스트:** Integration(fake 후크 주입 불가이므로):
  pid 재발견 로직을 `Engine` 수준으로 분리한 뒤, pid 변경 시 후크
  재설치 함수가 정확히 1회 호출되고 구 핸들 종료가 선행되는지 단언
  (현재 구조에서는 직접 테스트 불가 — 분리 자체가 권장 사항).

### [ISSUE-006] 드리프트 중단(suspended)이 세션 내내 달라붙는다

* **위치:** `crates/qt6-app/src/main.rs:438-446` (설정만 있고 해제 없음),
  해제 지점은 타깃 재시작뿐 (`main.rs:428`).
* **우선순위:** Low
* **신뢰도:** Confirmed
* **문제:** 30초 드리프트 검사에서 `verify_current_build`가 한 번이라도
  실패하면 `suspended=true`가 되어 이후 남은 세션 전체에서 mutation이
  중단된다. 성공으로 돌아와도 해제되지 않는다. 일시적 읽기 실패
  (예: 카카오톡 자체 업데이트가 exe를 교체하는 순간의 공유 위반으로
  해시 읽기 실패)도 영구 중단으로 굳는다.
* **발생 조건:** 세션 중 한 번의 일시적 검증 실패.
* **영향:** fail-closed 방향이라 안전 문제는 없다. 가용성(차단 지속) 저하 +
  사용자가 원인 파악 불가 (로그 한 줄 후 무음). 재시작하면 복구된다.
* **근거:** 코드 직접 확인. `suspended=false` 대입이 재시작 분기에만 있음.
* **반증 확인:** 보수적 선택이므로 버그가 아니라 설계 취향으로 볼 여지가
  있으나, "일시 실패의 영구화"는 명시적 문서 없이 발생한 동작이므로
  Low로 기록한다. 드리프트가 실제(해시 변경)면 중단 유지가 정답이므로,
  해제는 "연속 N회 성공" 조건이어야 한다.
* **호출/영향 범위:** `run_watch` apply 모드 한정.
* **권장 수정 방향:** 연속 3회 검증 성공 시 자동 해제 + 해제 로그, 또는
  `--watch`에 `--resume-on-reverify` 명시 옵션을 둔다.
* **필요한 회귀 테스트:** `verify` 실패→성공→성공→성공 시나리오에서
  3회째에 mutation이 재개되는지 Engine 수준 단언.

### [ISSUE-007] 매니페스트 만료 시각 파싱이 관대하고 실패에 fail-open이다

* **위치:** `crates/qt6-app/src/update/manifest.rs:130-145` (만료 검사),
  `158-186` (`parse_rfc3339_timestamp`).
* **우선순위:** Low
* **신뢰도:** Confirmed
* **문제:** (a) `expires_at`이 파싱 불가면 경고만 출력하고 검증을 통과시킨다
  (코드·테스트명 `expiry_timestamp_parsing_documents_fail_open`에 스스로
  문서화됨). (b) 파서는 앞 19자리만 보고 타임존 오프셋을 무시하므로
  `+09:00` 만료 시각을 UTC로 오해해 최대 9시간 일찍 만료시키며,
  월별 일수 검증이 없어 `2027-02-30` 같은 불가능한 날짜를 다음 달로
  흘려보낸다.
* **발생 조건:** 서명자가 비표준/비-UTC `expires_at`을 발급했을 때.
  공격자가 만들 수 있는 조건이 아니다 (서명 필요).
* **영향:** (a)는 만료된 서명 매니페스트의 재생 허용 기간 연장 (서명자 실수
  전제). (b)는 정당한 매니페스트의 조기 거부 → 업데이트 확인 실패
  (fail-closed 방향). 둘 다 서명 위조와 무관하므로 실질 위험은 낮다.
* **근거:** 코드·테스트 직접 확인. 서명 검증·URL pin·버전 비교(`is_newer`
  → 다운그레이드 불가)는 견고함을 확인했다.
* **반증 확인:** 공격 경로가 아님을 확인 (서명 없이는 어떤 `expires_at`도
  통과 불가). 버전 비교가 재생 공격의 주 방어선임을 확인.
* **호출/영향 범위:** `parse_and_verify_manifest` 한정. 은닉/복원과 독립.
* **권장 수정 방향:** 파서 엄격화 (`Z` 서픽스 필수 + 월별 말일 검증,
  실패 시 거부), 또는 `expires_at`을 검증 필수 항목으로 승격한다.
  중대 변경이므로 서명자(릴리스 파이프라인)와 합의 후 적용.
* **필요한 회귀 테스트:** `+09:00`/`02-30`/비어있는 `expires_at` 케이스의
  거부·수락 표를 고정하는 파라미터 테스트.

## 5. Potential Functional Gaps

* **Confirmed Gap — 트레이 UI/풍선 알림 미이식:** 참조 저장소(`kakaotalk-pc-adblock-py`)
  대비 사용자 가시 기능 중 트레이 상주 UI가 빠져 있다. 상주 모드 상태 확인이
  콘솔 로그에만 의존한다. (스코프 누락이지 오동작이 아니다.)
* **Confirmed Gap — 광고 증거 토큰 단일화:** `AD_TOKENS = ["AdFit NAS Advertisement"]`
  (`graph.rs:11`, `snapshot.rs:14`) 단일 토큰에 의존한다. 세션 기록상
  "더 많은 현장 증거 필요"가 열린 질문으로 남아 있다. 토큰 변경·지역화 시
  탐지 실패(무조작 방향)로만 이어지므로 안전하나 커버리지는 협소하다.
* **Confirmed Gap — 미지의 경쟁 뮤테이터 탐지 불가:** `KNOWN_COMPETING_MUTATORS`
  (`process.rs:28`)는 문서화된 구버전 차단기 1종만 열거한다. 미지의 동시
  조작자와의 복원 소유권 경합은 탐지 한계로 남아 있다 (코드 주석도 인정).
  I15 게이트는 알려진 것만 막는다.
* **Likely Gap — UIA 단독 요소·리치 팝업은 영구 관찰 전용:** `evaluate_uia_only_element`
  → 항상 `ObserveOnly`, `RichPopupRule` 기본 `observe_only`. 의도된 제한이나,
  광고 지면이 UIA 전용으로 이동하면 제품 무력화가 된다. 탐지 지표(ObserveOnly
  집계 리포트)가 없어 이동 징후를 조기에 알 수 없다.
* **추정 — 다중 사용자/세션 격리:** `Local\` 뮤텍스·`%TEMP%` 락·`%APPDATA%` 저널은
  사용자별 격리이나, 원격 데스크톱 다중 세션에서 동일 사용자의 두 세션이
  동시에 `--watch`를 띄우면 `InstanceMutex`(`Local\` = 세션별)가 막지 못해
  저널 경합(`[ISSUE-002]`)이 세션 경계를 넘어 발생할 수 있다. 재현하지 않아
  추정으로만 기록한다.

## 6. Documentation Mismatches

* **Confirmed — `--inspect` "서명 상태" 출력 주장:** README(명령 표)는
  `--inspect`가 "서명 상태"를 출력한다고 하나, 실제 출력(`main.rs:514-540`)은
  `profile_id/channel/expected_exe/expected_version/expected_sha256/target_pid`
  뿐이며 서명 검증 결과를 출력하지 않는다.
* **Confirmed — `--update` "원자적 교체 수행" 주장:** README는 `--update`가
  "헬퍼를 통해 원자적 교체 수행"한다고 하나, `[ISSUE-001]`로 인해 실제로는
  항상 롤백되어 구 버전이 유지된다. 교체 트랜잭션 자체는 원자적이나,
  기능 전체로서는 주장과 다르다.
* **Confirmed — "디지털 서명 확인" 주장:** README 본문("디지털 서명이나
  바이너리 해시", I02 행 "SHA-256 및 디지털 서명")과 달리, 실제 서명 검사는
  자기비교로 무력화되어 있다 (`[ISSUE-003]`). `run_inspect` 출력에도 서명
  상태가 없다.
* **없음 명시:** 위 3건을 제외하고, 확인한 범위에서 README의 명령 표·종료 코드·
  fail-closed 정책 서술과 실제 구현 사이의 추가 불일치는 발견하지 못했다.
* **참고:** 감사 지시문이 요구한 `CLAUDE.md`·`AGENTS.md`는 저장소에 존재하지
  않는다 (확인일 기준 루트 파일 목록 근거). 대신 `README.md` + `docs/`
  (FEASIBILITY/PROVENANCE/ARCHITECTURE_AND_HANDOFF_PLAN) + 루트 계획 문서
  (`QT6_QUALITY_GATES.md` 등)를 기준으로 감사했다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate

1. `[ISSUE-001]` 앱 측 readiness 신호 구현 + 프로덕션 경로 E2E 테스트.
   `--update`가 실제로 버전을 올리도록 만드는 유일한 길이다.
   계약 변경 시 헬퍼·문서·테스트를 함께 고친다.
2. `[ISSUE-002]` `run_restore` 직렬화 (짧은 타임아웃 `ConfigMutex` 또는 복원
   전용 파일락) + tmp 고유화. `--watch` 상주 중 `--off`가 안전한 순서가 된다.
3. `[ISSUE-003]` 서명 검사 구현 또는 문서 정정 중 택일. 방치하면 "서명 확인됨"이라는
   거짓 확신이 남는다. 미구현 검사는 시그니처 수준에서 불가능하게 만든다.

### Phase 2 — Stability

4. `[ISSUE-007]` 만료 시각 파서 엄격화 (서명 파이프라인과 합의 후).
5. `[ISSUE-006]` 드리프트 중단에 연속-성공 해제 조건 추가.
6. `[ISSUE-004]` 죽은 pid 저널 항목 정리 정책 추가.
7. `[ISSUE-005]` 타깃 재시작 시 후크 재설치.

### Phase 3 — Structural

8. 판정 입력(`build_verified` 등)의 호출자 하드코딩(`apply(..., true)`) 제거 —
   `Engine`이 검증 증거를 직접 소유하게 하여 호출 실수로 게이트가 우회되는
   구조적 가능성을 없앤다 (현재는 `verify` 선행이 관례로만 보장됨).
9. `WindowGraph`를 프로덕션 경로에 편입하거나(서브트리 증거 탐색 통일)
   테스트 전용 헬퍼로 격리 — 죽은 추상화 방치 금지.
10. 동시성 테스트용 `Win32Backend` fake 기반 경합 하네스 상시화
    (기존 `fake_snapshot`을 journal 동시 저장 케이스로 확장).

실제 코드는 수정하지 않는다 (본 감사 원칙).

## 8. Test Recommendations

* **Unit — readiness 계약:** `QT6ADB_UPDATE_READY_FILE`이 설정된 앱 기동이
  자기 pid를 파일에 기록하는지. 입력: 존재하지 않는 경로를 담은 환경변수.
  기대: 파일 생성 + 내용 == `std::process::id()`.
* **Unit — 게이트 완전성:** `GateContext` 9개 입력 × `Decision` 4종의
  결정표 테스트. 특히 `profile_allows_mutation=false` + explicit apply가
  `Allow` + `profile_override=true`가 됨을 고정한다 (현재 암묵적 동작).
* **Unit — 만료 파서:** `Z`/`+09:00`/날짜 불가/`expires_at` 누락 8종 입력 →
  수락·거부 표 고정 (`[ISSUE-007]` 수정 시 회귀 방지).
* **Integration — 업데이트 E2E (ready 포함):** 더미 신버전(ready 기록 후
  종료하는 최소 exe) + `relaunch: true` + `readiness_timeout: Some(2s)` →
  교체 정착 + 백업 정리 + 락 해제를 단언. 현재 실패해야 한다
  (`[ISSUE-001]` 재현).
* **Integration — 업데이트 롤백:** ready 미기록 더미 → `RelaunchFailed` +
  이전 버전 내용 복원 + `.exe.old` 처리 + 구버전 relaunch를 단언.
* **Integration — 복원 소유권:** fake backend에서 pid·시작시각·클래스·
  `was_visible` 조합 6종 → `Restored/AlreadyGone/NotOwned/Failed` 분류가
  `journal.rs:186-260`과 일치하는지 (특히 `was_visible=false` → SHOWNA 금지).
* **End-to-End — shadow 무조작:** fake 스냅샷(ConfirmedAd 포함)에서
  `--shadow` 상당 호출 후 backend mutation 카운터 == 0 + 저널 빈 상태 유지.
* **End-to-End — apply→kill→restore:** fake backend에서 hide 후 프로세스
  크래시 시뮬레이션(저널 미저장) → 재기동 restore가 `AlreadyGone`으로
  보고하고 빈 저널로 수렴하는지.
* **Concurrency — 저널 경합:** 8스레드 × `record_hide`+`save`/`load`+`save`
  100회 → 최종 load가 JSON 유효 + 기록 합집합 포함. 현재 실패 기대
  (`[ISSUE-002]` 재현).
* **Regression — 오라클 계약:** `tests/oracle/contract_cases.json` 12케이스를
  `evaluate_window`·`evaluate_with_profile` 양 경로에 계속 적용
  (프로파일 임계값 변경 시 깨지도록 — 현재 구조 유지).
* **Platform-specific — Windows 전용 분기:** `#[cfg(not(windows))]` 분기들이
  종료 코드 2로 끝나고 부작용이 없음을 CI 매트릭스(Windows + Linux
  `cargo test`)로 고정. `image_path_of_pid`의 관리자 권한 부재 시
  `verify_current_build=false` → 무조작 경로 단언.

## 9. Final Assessment

| 영역 | 등급 | 근거 |
|---|---|---|
| Functional Correctness | Needs Work | 은닉/복원 판정은 정확하나, 문서화된 `--update`가 항상 롤백됨 (`[ISSUE-001]`) |
| Runtime Stability | Acceptable | fail-closed·폴링 폴백·후크 세대 가드 견고. 무음 성능 저하 2건(Low) 잔존 |
| Data Integrity | Acceptable | 저널 원자 교체·자가 치유 보유. 다만 복원 경로 동시 쓰기 구멍 (`[ISSUE-002]`) |
| Error Resilience | Good | 손상 저널 격리·교체 실패 롤백·미검증 무조작이 코드로 강제됨 |
| Cross-platform Robustness | Acceptable | Windows 전용이 설계 의도이며 비-Windows 분기는 깔끔히 종료. Windows 버전별 편차 테스트는 없음 |
| Test Confidence | Acceptable | 61개 통과·오라클 계약 보유. 그러나 프로덕션 업데이트 경로·동시성 미커버 |

**실제로 먼저 수정할 문제 3개:**

1. `[ISSUE-001]` 셀프 업데이트 항상 롤백 (High) — 기능 자체가 동작하지 않음.
2. `[ISSUE-002]` 복원 경로 락 부재 (Medium) — 정상 사용 시나리오(상주 중 `--off`)에서 도달 가능.
3. `[ISSUE-003]` 서명 검사 무력화 + 문서 과장 (Low) — 보안 주장의 신뢰 문제.

---

# Follow-up (2026-10-28): 조치 완료 기록

본 감사는 위 시점의 스냅샷이며, 아래 7건은 같은 날 모두 수정되어
`v0.1.1`에 포함됐다. 상세는 `docs/PROVENANCE.md` §3.6 참조.

* `[ISSUE-001]` 앱 진입점 준비 handshake 응답 → `--update` 정착.
* `[ISSUE-002]` 복원 경로 단일 인스턴스 직렬화 + tmp 고유명.
* `[ISSUE-003]` `WinVerifyTrust` 실제 검증 + `--inspect` 상태 출력.
* `[ISSUE-004]` 죽은 소유자 저널 항목 자동 정리.
* `[ISSUE-005]` 타깃 재시작 시 후크 재설치.
* `[ISSUE-006]` 드리프트 중단 연속-성공 해제.
* `[ISSUE-007]` 만료시각 엄격 파싱 + 파싱 불가 시 거부.
* 문서 불일치 3건 해소 (README 서명 서술·`--inspect`·`--update`).

검증: `cargo test --workspace` 73종 전수 통과,
`cargo fmt --check`·`cargo clippy -- -D warnings`·프라이버시 게이트 통과,
서명 `update.json`(v0.1.1) 무결성 단위 테스트로 고정.

