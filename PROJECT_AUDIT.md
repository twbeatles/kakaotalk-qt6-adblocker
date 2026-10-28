# Project Audit

- 감사 일자: 2026-10-28
- 대상 커밋: `903c467` (v0.1.3 + CI 수정), 작업 트리 clean
- 감사 범위: 기능 구현·런타임 안정성. 코드 수정 없음, 리포트만 작성.
- 이 문서는 v0.1.1~v0.1.2 시점의 이전 감사 보고서를 대체한다 (이전 판은 git 이력 `98e877d`에 있음).
  이전 보고서의 ISSUE-001~005는 현재 코드에 반영된 것을 확인했으며 여기서 다시 다루지 않는다.

## 0. Follow-up — 수정 완료 (2026-10-28)

아래 4~6장의 모든 이슈와 갭, 문서 불일치를 수정했다. 1~9장 본문은 감사 시점(`903c467`)의 기록으로 그대로 둔다.

### 이슈별 조치

| ID | 조치 | 위치 | 검증 |
| :--- | :--- | :--- | :--- |
| ISSUE-001 | 트레이 상주는 카카오톡이 없으면 종료하지 않고 "카카오톡 실행 대기 중"으로 기다린다. 시작 시와 실행 중 종료 시 모두 해당한다. 트레이는 대상 탐색 전에 설치하며, 대기 중에도 트레이 종료·`--stop`·Ctrl+C에 응답한다. 콘솔 `--watch`는 기존대로 exit 6이다. 트레이 상주에서 미검증 빌드면 종료(3)하지 않고 관찰 전용(`suspended`)으로 남는다. | `watch/session.rs` `begin`, `refresh_target_on_restart`, `release_target`, `wait_for_target(_with)` | 단위 테스트 2개. 릴리스 바이너리 실측: 카카오톡 없이 `--tray`가 상주(로그 `watch waiting for target`) → `--stop`으로 종료 확인(exit 0) |
| ISSUE-002 | `apply_mode`를 "사용자 의도"로 한정했다. 정리 실패는 `layout_error`와 `reflow_retry`로만 표현한다. 시작프로그램 등록은 `startup_registers_shadow(session)`(의도 기준)를 따른다. | `watch/round.rs` `run_reflow_step`, `record_reflow_failure`, `handle_menu_startup` | `reflow_failure_keeps_user_intent_and_startup_mode` |
| ISSUE-003 | `qt_run_on_gui`의 호출 상태를 정적 저장소와 원자 상태 기계(PENDING→RUNNING→DONE / ABANDONED)로 바꿨다. 타임아웃 시 시작 전 호출은 포기 처리하고, 실행 중인 호출은 끝날 때까지 기다린다. 훅은 NULL 전역을 다시 읽지 않는다. 인젝터는 원격 op가 대기 시간을 넘기면 제어 블록을 해제하지 않고 페이로드 언로드도 금지한다(`unload_unsafe`). | `native/reflow/qtlive.c`, `injector.c` | 새 `marshal_selftest.c`(정상 / GUI 6.5초 정체 / 작업 6.5초)를 `build_native_reflow.ps1`에서 실행해 통과. **같은 하네스를 수정 전 `qtlive.c`에 링크하면 `0xC000041D`(콜백 내 접근 위반)로 충돌함을 확인했다.** |
| ISSUE-004 | 백오프 재시도 정책 `ReflowRetry`(5초→15초→1분→5분→15분, 이후 명시적 재적용까지 중단, 120초 안정 유지 시 이력 초기화)를 추가했다. 대기 중 라운드는 관찰만 한다. 메뉴 적용·차단 켜기·카카오톡 재시작 때 초기화한다. 헬퍼 hold 루프는 GUI 마샬 타임아웃을 연속 6회까지 견디고, 재식별 상태에 사유(`marshal-timeout` / `loader-invalid` / `remote-op-failed`)를 기록한다. | `reflow.rs`, `watch/mod.rs`, `watch/round.rs`, `injector.c` | `retry_backs_off_then_halts`, `retry_failures_reset_only_after_stable_apply`, `retry_limit_halts_until_explicit_reapply` |
| ISSUE-005 | `--update`는 새 버전이 **있을 때만** 실행 중인 상주 감시기에 복원·종료를 요청하고, 종료를 확인한 뒤 교체한다. 헬퍼가 새 버전을 다시 실행한다. 다운로드 실패 시 재실행 안내를 출력한다. 트레이 안내 문구도 실제 동작에 맞췄다. 단일 인스턴스 거부 메시지에 `--stop` 힌트를 추가했다. | `commands/update_cmd.rs`, `runtime/instance.rs` `stop_running_watcher`, `watch/round.rs` | 컴파일·clippy. 실제 업데이트 교체 E2E는 미실행 |
| ISSUE-006 | 저널은 미복원 항목만 저장하고, 불러올 때 복원 완료 항목을 버린다. | `qt6-engine/src/journal.rs` `save`, `load` | `restored_entries_are_not_persisted` (1000개 복원 + 1개 미복원 → 1개만 남음) |

### 갭·문서 조치

- **로그오프·종료(트레이):** 트레이 창을 메시지 전용(`HWND_MESSAGE`)에서 숨김 최상위 창으로 바꿨다. 메시지 전용 창은 브로드캐스트를 받지 못해, 기존 `TaskbarCreated`(탐색기 재시작 후 아이콘 재등록) 처리도 실제로는 동작하지 않았다. `WM_QUERYENDSESSION`/`WM_ENDSESSION`을 처리해 레이아웃 헬퍼에 복원을 요청하고(최대 4초) 끝낸다. `TaskbarCreated`는 창 프로시저 → 플래그 → `pump`로 재등록한다.
- **콘솔 닫기·로그오프:** Ctrl 처리기가 CLOSE·LOGOFF·SHUTDOWN 이벤트에서 4.5초 버텨 `teardown` 복원이 끝나게 한다. 테스트 `only_close_logoff_shutdown_wait_for_teardown`.
- **`--stop` 확인:** 실행 중이 아니면 그렇게 알리고 요청 파일을 남기지 않는다. 실행 중이면 종료를 최대 45초 확인하며, 미확인 시 exit 5. CLI 테스트를 새 동작으로 갱신했다.
- **대기 중 UI 정지:** `ensure_running`(30초)과 `stop_with`(15초) 대기 중에도 트레이를 펌프한다. 초기화 대기 중 트레이 종료·Ctrl+C면 즉시 중단한다(`qt6_win32::quit_requested`).
- **유령 트레이 아이콘:** `process::exit` 전에 트레이를 명시적으로 해제한다.
- **settings 사본:** `watch_on_startup`이 기록용임을 명시하고, `--startup-status`가 레지스트리에 맞춰 동기화한다.
- **문서:** README의 `--off`·`--stop`·`--update`·종료 코드 3/5 설명, 트레이 메뉴 전체 항목, 카카오톡 대기·자동 재시도·로그오프 정리 동작, FAQ Q2를 고쳤고 낡은 문구를 삭제했다. `args.rs`의 `--off` 설명, `staging.rs` 설계 주석, `reflow.rs`의 스크립트명 오류도 바로잡았다.

### 검증 결과 (수정 후)

| 항목 | 결과 |
| :--- | :--- |
| `scripts/build_native_reflow.ps1` | 통과: protocol + fences + sha256 oracle + **GUI marshal** self-test. `profile_pins.h`는 변경 없음 |
| `scripts/dev_check.ps1` (fmt → clippy `-D warnings` → test) | `ALL GREEN`, **114 passed / 0 failed** (기존 106 + 신규 8) |
| `cargo build --release -p qt6-app -p qt6-updater` | 성공 (새 헬퍼 내장) |
| 릴리스 바이너리 스모크 | `--self-check`, `--startup-status`, `--stop`(미실행 / 실행 중 각각), 카카오톡 없이 `--tray` 대기 |

### 남은 사항 (코드 밖 또는 미검증)

- 실제 카카오톡 프로세스 대상 E2E(주입·hold·재시도·로그오프 복원)와 실제 업데이트 교체 E2E는 이 환경에서 실행하지 않았다(카카오톡 미실행).
- `update.json`의 `expires_at`(2027-10-28) 전에 서명 키로 재서명·배포해야 한다(운영 작업).
- `qt6-updater.exe`는 자체 업데이트 대상이 아니다. 프로토콜이 바뀌면 fail-closed로 ZIP 재설치를 안내한다(설계 유지).
- 단일 인스턴스 뮤텍스는 로그인 세션 단위이므로, 트레이 상주를 켠 채 `cargo test`를 실행하면 `--stop` CLI 테스트가 실패한다(테스트 메시지로 안내).

## 1. Executive Summary

### 프로젝트 전체 상태

카카오톡 PC 베타(Qt6, `KakaoTalkUI.exe` 26.9.2.447) 하단 광고 영역을 제거하는 Windows 전용 Rust 도구다.
v0.1.3부터 기본 동작이 "Win32 창 숨김"에서 "네이티브 C 헬퍼를 카카오톡 프로세스에 주입해 QML Loader를
레이아웃에서 제외(reflow)"로 바뀌었다. 안전 설계(빌드 해시·서명 검증, QML 노드 펜스, 기하 검증 후 확정,
부모 사망·타깃 종료·중지 파일 시 자동 복원, 서명된 자동 업데이트 + 롤백)는 견고하다.
`cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace`(106개) 모두 통과한다.

반면 **상주 감시기의 생존·복구 정책**에는 실사용에서 체감될 공백이 있다. 카카오톡이 없으면 즉시 종료하고,
한 번 실패한 레이아웃 정리는 자동으로 재시도하지 않는다. 그 결과 "로그인 자동 시작"과 "장시간 상주"라는
핵심 사용 시나리오에서 광고 제거가 조용히 꺼질 수 있다.

### 전체 위험도

**Needs Work (중간).** 데이터 파괴나 보안 결함은 찾지 못했다. 주요 위험은 기능 가용성(광고 제거가 꺼짐)과,
타이밍 조건부인 카카오톡 프로세스 충돌 가능성 1건이다.

### 가장 중요한 문제

1. [ISSUE-001] 카카오톡이 없으면 상주 감시기가 즉시 종료된다. 로그인 자동 시작 경쟁과 카카오톡 재시작 시 차단이 사라진다. (High / Confirmed)
2. [ISSUE-002] 트레이 "시작프로그램 등록"이 일시적 실패 상태를 그대로 저장해 관찰 전용(`--shadow`)으로 등록될 수 있다. (Medium / Confirmed)
3. [ISSUE-003] GUI 마샬 타임아웃 경합 시 주입된 페이로드가 해제된 스택과 NULL 포인터에 접근해 카카오톡이 충돌할 수 있다. (Medium / Likely)
4. [ISSUE-004] 레이아웃 헬퍼가 한 번 종료되면 세션 끝까지 차단이 꺼지고 자동 재시도가 없다. (Medium / Confirmed)
5. [ISSUE-005] 트레이가 안내하는 `--update`는 트레이가 실행 중인 동안 항상 거부된다. (Low / Confirmed)

### 데이터 손상/유실 가능성

- 사용자 데이터(채팅·카카오톡 설정·설치 파일)는 변경하지 않는다. 카카오톡 EXE/DLL·hosts·네트워크 설정을 건드리는 코드가 없다.
- 자체 실행 파일 교체는 백업(`.exe.old`)과 중단 복구(`recover_interrupted_swap`), 준비 handshake 실패 시 롤백을 갖췄고 테스트(`swap.rs` 14개)로 확인된다.
- 저널·설정은 임시 파일과 rename으로 원자적으로 저장하고, 손상되면 `.corrupt-*.bak`으로 옮겨 자가 치유한다.
- 유일한 "손상"성 위험은 ISSUE-003(카카오톡 프로세스 충돌)이다. 이 경우 입력 중이던 메시지만 잃고 서버 측 대화 기록에는 영향이 없다.

### 가장 먼저 수정할 영역

`crates/qt6-app/src/commands/watch/` (session.rs `begin`, `refresh_target_on_restart`, round.rs `run_reflow_step`)의
타깃 부재·실패 시 정책, 그리고 `native/reflow/qtlive.c`의 `qt_run_on_gui` 타임아웃 처리.

## 2. Project Understanding

### 프로젝트 목적

카카오톡 Qt6 베타 메인 창 하단의 AdFit 배너 Loader를 레이아웃에서 제외해 채팅 목록을 아래까지 확장한다.
검증된 단일 빌드(해시 핀)에서만 동작하는 fail-closed 방식이다. 대안 경로로 `--no-reflow`(광고 창 `SW_HIDE`)와
`--shadow`(관찰만)가 있다.

### 주요 entrypoint

| 바이너리 | 진입점 | 역할 |
| :--- | :--- | :--- |
| `kakaotalk-qt6-adblocker.exe` | `crates/qt6-app/src/main.rs` `main` | CLI 라우팅, 트레이 상주, 업데이트 |
| `qt6-updater.exe` | `crates/qt6-updater/src/main.rs` `main` | 앱 종료 대기 → 교체 → 재실행 handshake → 롤백 |
| `qt6-reflow-<hash>.exe` (앱에 내장, `%APPDATA%`에 풀림) | `native/reflow/injector.c` `wmain` | 타깃 검증·DLL 주입·원격 op·hold 루프·복원 |
| `qt6-reflow-payload-<hash>.dll` (헬퍼에 내장) | `native/reflow/payload.c` `ReflowOp` | 카카오톡 내부에서 Qt GUI 스레드로 마샬해 QML 속성 변경 |

### 핵심 모듈

- `qt6-core`: 순수 판정(프로파일, 그래프, 신호 평가). Win32 의존 없음.
- `qt6-win32`: Win32 어댑터(스냅샷, 프로세스, 후크, 트레이, 레지스트리 시작프로그램, 단일 인스턴스, 서명 검증). 테스트용 `fake` 백엔드 포함.
- `qt6-engine`: 상태 기계(`Engine`), 게이트(`decide`), 저널(`RestoreJournal`), 검증기(`TargetVerifier`).
- `qt6-app`: 명령(`commands/*`), 런타임 수단(`runtime/*`), reflow 헬퍼 실행(`reflow.rs`), 업데이트 클라이언트(`update/*`).
- `qt6-updater`: 교체 트랜잭션(`transaction.rs`), 준비 handshake(`launch_verified`).
- `native/reflow`: C 인젝터, 페이로드, Qt 라이브 접근(`qtlive.c`), 펜스 검증(`validate.c`).

### 데이터 저장 방식

`%APPDATA%\<APPDATA_DIRNAME>\` 아래에 다음이 저장된다.

- `journal` JSON: 레거시 숨김 기록. 원자적 저장, 스키마 버전, 손상 시 백업 3개 유지.
- `settings` JSON: `watch_on_startup` 등. 쓰기만 하고 동작에는 쓰이지 않는다(5장 참조).
- 로그 파일.
- `watch-stop.request`: `--stop`이 쓰는 중지 요청 파일.
- `reflow-runtime\`: 헬퍼 EXE·DLL(해시 이름), `qt-reflow-state.json`(세션 id·상태), `qt-reflow.stop`, lock 파일, `runtime.log`, inspect/apply/restored 아티팩트.

시작프로그램은 `HKCU\...\Run\KakaoTalkQt6AdBlocker`와 `StartupApproved\Run`에 등록한다.
업데이트 중에는 `%TEMP%`에 스테이징 파일과 `qt6adb-update.lock`을 만든다.

### 외부 의존성

- GitHub Releases: `update.json`(Ed25519 서명 매니페스트)과 아티팩트. `ureq` + rustls를 쓰며 connect/read/total 타임아웃과 일시적 오류 재시도가 있다.
- Windows API: WinEventHook, Shell_NotifyIcon, WinVerifyTrust, CreateRemoteThread, SetWindowsHookEx.
- 빌드: MSVC(`scripts/build_native_reflow.ps1`). 릴리스 빌드는 헬퍼가 없으면 `build.rs`에서 panic한다(fail-closed).

### 핵심 실행 흐름

**기본 실행 (더블클릭 또는 `--tray`)**

`main` → `normalize_default_mode`(watch+apply) → `run_watch` → `WatchSession::begin`
(단일 인스턴스 → 타깃 PID 발견 → 빌드 검증 → 후크 스레드 → 잔재 정리 → 트레이)
→ 루프 { `pump_tray` → `wait_for_event` → `refresh_target_on_restart` → `check_drift` → 메뉴 처리 → `plan_round`
→ `run_reflow_step` → `ReflowRuntime::ensure_running` → 헬퍼 프로세스 → `inject_payload` → `ReflowOp`
→ `qt_run_on_gui` → `work_apply` → 기하 검증 → `APPLIED_EXPERIMENT` 상태 파일 → hold 루프(600ms마다 `OP_MAINTAIN`) }
→ `teardown` → `reflow.stop()`(중지 파일 → 헬퍼 `OP_RESTORE` → `RESTORED`) → 저널 복원 → `exit(0|5)`

**레거시 (`--no-reflow`, `--apply`)**

`Engine::apply` → `collect_snapshot` → `eval_node` → `decide`(게이트) → TOCTOU 재확인 → `hide_window` → `journal.record_hide` → `save`

**자체 업데이트 (`--update`)**

`check_for_update`(서명·만료·버전·URL 핀) → `prepare_update`(락, 헬퍼 프로토콜 확인, 다운로드 + 크기·SHA 검증)
→ `launch_helper` → 앱 종료 → 헬퍼: 종료 대기 → 중단 복구 → SHA 재검증 → `PreparedInstall::commit`
→ `launch_verified`(준비 파일 + 250ms 생존 확인) → 실패하면 `restore_previous_version`

## 3. Audit Coverage & Limitations

### 실제 확인한 주요 모듈

- `qt6-app`: `main.rs`, `cli/modes.rs`, `commands/{apply,restore,stop,startup,update_cmd}.rs`, `commands/watch/{mod,session,round}.rs`, `reflow.rs`, `runtime/{console,instance,target,suspend,exit}.rs`, `config.rs`, `update.rs`, `update/{staging,http,manifest}.rs`(주요 함수), `build.rs`
- `qt6-engine`: `state.rs`(apply/restore/detect_respawns), `journal.rs`(전체 핵심 메서드)
- `qt6-win32`: `process.rs`, `startup.rs`, `single_instance.rs`, `tray/mod.rs`(메뉴 구성)
- `qt6-updater`: `lib.rs`(`update_executable_with`, `launch_verified`, readiness), `main.rs`(서브시스템·흐름)
- `native/reflow`: `injector.c`(`wmain`, `run_remote_op`, `unload_payload`, `unload_stale_payloads`), `qtlive.c`(`qt_run_on_gui`), `payload.c`(`ReflowOp`), `validate.c`(펜스)
- CI: `.github/workflows/{ci,release}.yml`, `scripts/dev_check.ps1`

### CodeGraph로 분석한 호출 관계

CodeGraph MCP(`codegraph_explore`, 상위 `c:\twbeatles-repos\.codegraph` 인덱스)를 사용했다. Rust와 C가 모두 인덱싱되어 있었다.

- `run_watch` → `WatchSession::begin` / `refresh_target_on_restart` / `check_drift` / `dispatch_menu` / `handle_menu_restore` / `plan_round` / `run_reflow_step` / `run_legacy_apply_step` / `run_shadow_step` / `teardown`
- `run_reflow_step` → `ReflowRuntime::ensure_running` → `stop` / `state_is`
- `Engine::apply` → `collect_snapshot` → `find_main_window` → `eval_node` → `decide` → `journal.record_hide`
- `ReflowOp` → `qt_run_on_gui` → `work_inspect` / `work_apply` / `work_restore` / `work_maintain`
- CodeGraph blast-radius 보고: `run_watch`, `run_reflow_step`, `handle_menu_restore`, `plan_round`, `run_apply`, `wait_for_event`, `teardown`은 모두 **"no tests found within 3 caller hops"**였다.

grep과 직접 열람은 CodeGraph 결과를 보완하는 데만 썼다. 대상은 C 인젝터 `wmain`의 긴 본문, 문서, CI YAML, 레지스트리 코드다.

### 실행한 테스트

| 명령 | 결과 |
| :--- | :--- |
| `cargo fmt --all -- --check` | 통과 (exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` | 통과 (경고 0) |
| `cargo test --workspace` | **106 passed, 0 failed, 0 ignored** (Rust 1.99.1 / Windows 11) |

실제 카카오톡 프로세스를 대상으로 한 실행(`--shadow`, `--apply`, reflow 주입)은 **이번 감사에서 하지 않았다**.
네이티브 C 코드는 빌드하거나 실행하지 않았다(`build_native_reflow.ps1` 미실행).

### 확인하지 못한 환경/외부 서비스

- 실제 카카오톡 26.9.2.447 프로세스 대상 E2E (주입·복원·hold·재식별)
- 로그인 직후 시작 순서, 절전 복귀, 잠금 화면, 로그오프, DPI 변경
- GitHub Releases 실제 다운로드, 업데이트 교체 E2E
- 32비트 OS, 다중 세션(RDP) 환경

### 분석상의 한계

- ISSUE-003은 Win32 `SendMessageTimeout`의 타임아웃 의미론과 코드 흐름에 근거한 정적 추론이며, 실제 경합은 재현하지 않았다.
- 카카오톡 QML이 어떤 사용자 동작(탭 전환·재로그인 등)에서 Loader를 재생성하는지는 확인하지 못했다. 저장소 문서(`REFLOW_INVESTIGATION` "남은 검증")도 이를 미검증으로 명시한다.

## 4. High-Risk Issues

### [ISSUE-001] 카카오톡이 없으면 상주 감시기가 즉시 종료됨: 로그인 자동 시작·카카오톡 재시작 시 차단 상실

- **위치:** `crates/qt6-app/src/commands/watch/session.rs` `WatchSession::begin` (L84-90), `WatchSession::refresh_target_on_restart` (L244-296, `None => true` 분기 L291-294); `crates/qt6-app/src/commands/watch/mod.rs` `run_watch` (`refresh_target_on_restart()`가 true면 `break` → `teardown` → `exit`)
- **우선순위:** High
- **신뢰도:** Confirmed (코드 경로로 확정. 실제 로그인 순서 경합은 재현하지 않음)
- **문제:**
  1. `begin`은 `discover_target_pid()`가 `None`이면 `exit_code_for(6)`으로 즉시 끝난다. 대기나 재시도가 없다.
  2. 실행 중에 카카오톡 프로세스가 사라지면 다음 라운드(기본 틱 1000ms)에서 `process_start_time` 실패 → `discover_target_pid()` `None` → `true`가 반환되어 감시기가 종료된다.
- **발생 조건:**
  - `--register-startup`(또는 트레이 메뉴)으로 등록한 `"<exe>" --tray`가 로그인 시 카카오톡보다 먼저 실행될 때. 두 앱 모두 HKCU Run 계열로 동시에 시작되고, 카카오톡은 기동에 수 초가 걸린다.
  - 사용자가 카카오톡을 종료했다가 1초 넘게 지나서 다시 켤 때. 카카오톡 자체 업데이트로 재시작될 때도 마찬가지다.
- **영향:** 핵심 기능인 "부팅 시 자동 차단"이 실행 순서에 따라 조용히 실패한다. 트레이 모드에는 콘솔이 없어 `eprintln!`이 보이지 않고, 트레이 아이콘이 생기기도 전에 종료된다. 재시작 경우에는 "종료합니다" 풍선 하나만 남고 이후 광고가 보인다.
- **근거:** `session.rs` L84-90 `None => { eprintln!("error: KakaoTalkUI.exe not running"); exit_code_for(6); }`, L291-294 `None => { println!("watch: target exited; restoring and stopping"); true }`. README 2단계에도 "카카오톡은 먼저 실행해 두세요"라는 전제가 있다.
- **반증 확인:**
  - 시작프로그램 명령줄(`startup_command_line`)에 지연·대기 옵션이 없다.
  - `main`과 `should_enter_tray`에 대기 경로가 없다.
  - `ensure_running`의 30초 대기는 이미 PID를 찾은 뒤의 헬퍼 초기화 대기일 뿐이다.
  - 재시작 처리(`refresh_target_on_restart`)는 새 PID가 **이미 떠 있을 때만** 이어간다.

  따라서 어떤 보호 장치도 이 경로를 막지 못한다.
- **호출/영향 범위:** `run_watch`(유일 caller: `commands/mod.rs`) ← `main`의 기본·트레이·`--watch` 경로 전부. 시작프로그램 등록(`register_login_startup`)은 CLI와 트레이 메뉴 두 곳에서 같은 명령줄을 쓴다.
- **권장 수정 방향:** 트레이/상주 모드에서는 타깃이 없을 때 종료하지 말고 "카카오톡 대기 중" 상태로 머문다. 트레이 아이콘을 먼저 설치하고, 주기적으로 `discover_target_pid` + 전체 빌드 검증을 수행한 뒤 진입한다. 콘솔 `--watch`는 기존 동작을 유지하거나 `--wait-for-target` 플래그로 분리한다. 타깃 종료 시에는 복원만 하고 같은 대기 상태로 돌아간다.
- **필요한 회귀 테스트:** 타깃 발견 함수를 주입 가능하게 만든 뒤 다음을 확인한다. ① 첫 N회 `None` 후 PID가 나타나면 세션이 시작되고 종료 코드가 발생하지 않는다. ② 실행 중 `None`이 되면 `teardown` 대신 대기 상태로 전이하고, 새 PID가 나타나면 빌드 검증 후 재적용한다.

### [ISSUE-002] 트레이 "시작프로그램 등록"이 일시적 실패 상태를 저장해 관찰 전용으로 등록될 수 있음

- **위치:** `crates/qt6-app/src/commands/watch/round.rs` `handle_menu_startup` (`register_login_startup(!session.apply_mode)`), `run_reflow_step` (실패 시 `session.apply_mode = false`)
- **우선순위:** Medium
- **신뢰도:** Confirmed (코드 흐름)
- **문제:** 트레이 메뉴는 "현재 실행 모드를 그대로 등록"한다. 그런데 `apply_mode`는 사용자 의도만이 아니라 **레이아웃 정리 실패에도** `false`가 된다(`run_reflow_step` Err 분기, 그리고 `ensure_running`이 헬퍼 종료를 감지할 때마다 그렇다). 정리 실패 뒤 사용자가 "시작프로그램 등록"을 누르면 `"<exe>" --tray --shadow`가 등록되고, 이후 매 로그인마다 관찰만 하고 광고는 제거하지 않는다.
- **발생 조건:** 세션 중 한 번이라도 레이아웃 정리가 실패한 상태(초기화 시간 초과, 헬퍼 재식별 종료, 경쟁 차단기 감지 등)에서 시작프로그램을 등록할 때.
- **영향:** 영구 설정(레지스트리)이 일시적 런타임 상태로 오염된다. 사용자는 "차단기를 시작프로그램에 등록했다"고 믿지만 광고가 계속 보인다. 등록 풍선에 명령줄이 표시되기는 하지만 `--shadow`의 의미를 알아채기 어렵다.
- **근거:** `round.rs` `handle_menu_startup`의 `register_login_startup(!session.apply_mode)`, `run_reflow_step` Err 분기의 `session.apply_mode = false;`.
- **반증 확인:** `apply_mode`를 다시 `true`로 만드는 경로는 메뉴의 "지금 광고 적용"(`plan_round`)과 "차단 켜기"(`handle_menu_toggle_enabled`)뿐이다. 실패와 사용자 의도를 구분하는 필드가 없다(`layout_error`는 표시용이다).
- **호출/영향 범위:** `dispatch_menu` → `handle_menu_startup` → `register_login_startup` → `qt6_win32::set_run_command`. 영향은 다음 로그인부터의 모든 세션이다.
- **권장 수정 방향:** 사용자 의도(`user_enabled`)와 런타임 실패(`layout_error`/`degraded`)를 분리하고, 시작프로그램 등록은 사용자 의도만 반영한다. 또는 세션 시작 시의 CLI 모드(`--shadow` 여부)를 기준으로 삼는다.
- **필요한 회귀 테스트:** `idle_session`에서 `apply_mode=true`로 시작해 레이아웃 실패를 시뮬레이션(`apply_mode=false`, `layout_error=Some`)한 뒤 등록 명령줄을 생성하면 `--shadow`가 **포함되지 않아야** 한다. 레지스트리 쓰기는 주입 함수로 대체한다.

### [ISSUE-003] GUI 마샬 타임아웃 경합 시 카카오톡 프로세스 내부의 use-after-free / NULL 역참조

- **위치:** `native/reflow/qtlive.c` `qt_run_on_gui` (L390-438), `reflow_hook_proc` (L379-388); `native/reflow/payload.c` `ReflowOp` (`OpCtx o`가 원격 스레드 스택에 있음)
- **우선순위:** Medium (발생 확률은 낮고, 영향은 사용자 메신저 충돌)
- **신뢰도:** Likely (코드 흐름은 확정, 타이밍 경합은 재현하지 않음)
- **문제:** 원격 스레드는 `SendMessageTimeoutW(..., 5000ms)`로 GUI 스레드에 작업을 보낸다. 5초가 지나면 원격 스레드는 즉시 `UnhookWindowsHookEx`를 호출하고 `g_hook_call = NULL`로 만든 뒤 `RES_MARSHAL_TIMEOUT`으로 반환한다. 이때 `call`(스택)과 `o`(ReflowOp 스택)의 수명이 끝나고 원격 스레드도 종료된다. 그런데 GUI 스레드가 그 순간 이미 `reflow_hook_proc` 안에서 `work(ctx)`를 실행 중이었다면 두 가지 문제가 생긴다.
  - `work`가 해제된 스레드 스택(`o`)에 쓴다.
  - 반환 후 `g_hook_call->status = ...`가 **NULL로 바뀐 전역을 다시 읽어** 역참조한다.

  이어서 인젝터가 실패를 감지하면 `OP_RESTORE` 뒤 `unload_payload`(원격 `FreeLibrary`)를 호출하므로, GUI 스레드가 아직 DLL 코드 안에 있을 가능성도 생긴다.
- **발생 조건:** GUI 스레드가 약 5초 가까이 멈춰 있다가 데드라인 직전에 메시지를 처리하기 시작하고, `work` 실행 중에 데드라인이 지나는 경우다. 무거운 대화방 로딩, 시스템 고부하, 절전 복귀 직후 등이 해당한다. hold 루프는 600ms마다 `OP_MAINTAIN`을 보내므로 장시간 상주하면 기회가 누적된다.
- **영향:** 카카오톡 프로세스 접근 위반으로 인한 충돌. 입력 중이던 메시지는 사라지고, 서버 측 기록에는 영향이 없다.
- **근거:** `qtlive.c` L424-428: `send_rc = SendMessageTimeoutW(...); UnhookWindowsHookEx(g_hook); g_hook = NULL; g_hook_call = NULL;`. L383: `g_hook_call->status = g_hook_call->work(g_hook_call->ctx);`는 `work` 반환 후 `g_hook_call`을 다시 읽는다. `payload.c` `ReflowOp`의 `OpCtx o;`는 지역 변수다.
- **반증 확인:**
  - `UnhookWindowsHookEx`는 이미 실행 중인 훅 프로시저를 중단하거나 기다리지 않는다.
  - `SendMessageTimeout`은 타임아웃 시 수신 측 처리를 취소하지 않고 송신 측 대기만 끝낸다.
  - `g_hook_call`을 지역에 캐시하지 않으므로 NULL 역참조가 그대로 남는다.
  - 인젝터의 30초 `WaitForSingleObject`는 원격 스레드만 기다리며 GUI 스레드의 작업 완료는 보장하지 않는다.

  메시지 처리가 아직 시작되지 않은 경우(훅 해제 후 전달)는 무해하다. 따라서 위험 구간은 "작업 실행 중 타임아웃"이라는 좁은 창이다.
- **호출/영향 범위:** `ReflowOp`의 모든 op(`work_inspect` / `work_apply` / `work_restore` / `work_maintain` / `work_set_visible`)가 `qt_run_on_gui`를 거친다. caller는 인젝터 `run_remote_op`이고, 이를 hold 루프·초기 inspect·apply·restore가 호출한다.
- **권장 수정 방향:** 호출 컨텍스트를 원격 스레드 스택이 아니라 힙(또는 DLL 정적 슬롯)에 두고 참조 카운트나 "완료/포기" 원자 플래그로 소유권을 넘긴다. 훅 프로시저는 진입 시 포인터를 지역에 캐시한다. 타임아웃이 나면 GUI 측 완료 신호(이벤트)를 추가로 기다린 다음 반환하고, 그 전에는 `FreeLibrary`를 금지한다. 인젝터는 `RES_MARSHAL_TIMEOUT`을 받으면 언로드 전에 추가 대기하거나 언로드를 생략(누수 허용)하는 쪽이 안전하다.
- **필요한 회귀 테스트:** C 단위 하네스에서 수신 창 프로시저가 `Sleep(GUI_OP_TIMEOUT_MS + 500)`하는 별도 스레드 창을 만들고 `qt_run_on_gui`를 호출한다. 기대 결과는 다음과 같다. ① `RES_MARSHAL_TIMEOUT` 반환. ② 이후 수신 측이 처리를 마쳐도 접근 위반이 없다(AppVerifier/ASan). ③ 언로드는 작업이 끝난 뒤에만 일어난다.

### [ISSUE-004] 레이아웃 헬퍼가 한 번 종료되면 세션 끝까지 차단이 꺼짐 (자동 재시도 없음)

- **위치:** `crates/qt6-app/src/commands/watch/round.rs` `run_reflow_step` (Err → `apply_mode = false`); `crates/qt6-app/src/reflow.rs` `ensure_running` (`Some(code) => Err("레이아웃 실행기가 종료됨")`); `native/reflow/injector.c` hold 루프 (`OP_MAINTAIN` 실패 → `ST_REIDENTIFY` → 복원 → 종료)
- **우선순위:** Medium
- **신뢰도:** Confirmed (코드 흐름)
- **문제:** hold 루프의 `OP_MAINTAIN`이 한 번 실패하면 헬퍼는 복원한 뒤 종료한다. 원인은 Loader 재생성일 수도, ISSUE-003의 5초 GUI 마샬 타임아웃 같은 **일시적 지연**일 수도 있다. 다음 라운드에서 Rust 쪽은 이를 Err로 받아 `apply_mode=false`로 고정하고, 이후 라운드는 관찰만 한다. 카카오톡 재시작(`refresh_target_on_restart`)도 `apply_mode`를 되돌리지 않는다.
- **발생 조건:** 장시간 상주 중 GUI 스레드가 5초 이상 응답하지 않는 경우, 또는 메인 콘텐츠·Loader가 재생성되는 경우.
- **영향:** 실패 풍선 하나가 뜬 뒤 광고가 다시 보이며, 사용자가 메뉴로 재적용해야 한다. ISSUE-002와 결합하면 시작프로그램 등록까지 오염된다.
- **근거:** `round.rs` `run_reflow_step` Err 분기, `injector.c` L910-921(`run_remote_op(&sess, &m) != RES_OK || !m.valid` → `ST_REIDENTIFY` → `break`).
- **반증 확인:** README Q2는 "대상 Loader가 바뀌면 변경을 중단합니다. [지금 광고 적용]으로 다시 시도"라고 **Loader 교체 시의 중단을 설계로 명시**한다. 그러나 마샬 타임아웃처럼 대상이 바뀌지 않은 일시적 실패도 같은 경로로 처리되며, 이를 구분하거나 백오프 재시도하는 코드는 없다. 설계 의도 자체가 아니라 "일시적 실패까지 영구 중단으로 처리함"을 문제로 본다.
- **호출/영향 범위:** `run_watch` → `plan_round`(`do_apply = apply_mode && !suspended`) → `run_reflow_step`. 트레이 표시(`tray_snapshot.enabled`)와 시작프로그램 등록(ISSUE-002)에 영향이 전파된다.
- **권장 수정 방향:** 헬퍼 종료 원인을 상태 파일로 구분한다(`REIDENTIFY` 사유: `marshal-timeout` 또는 `loader-changed`). 일시적 원인이면 빌드 재검증 후 지수 백오프(예: 5s → 30s → 5min, 최대 N회)로 `ensure_running`을 재시도한다. 사용자 의도 플래그는 유지하고 `layout_error`만 표시한다.
- **필요한 회귀 테스트:** `ReflowRuntime`을 트레잇으로 추상화한 가짜 런타임으로 다음을 확인한다. ① 1회 Err 후 다음 라운드들에서 백오프 간격에 맞춰 재시도한다. ② 연속 실패가 상한에 도달하면 중단 상태가 되고 사용자 의도는 유지된다. ③ 카카오톡 재시작 시 재시도 카운터가 초기화된다.

### [ISSUE-005] 트레이가 안내하는 `--update`는 트레이 실행 중에는 항상 거부됨

- **위치:** `crates/qt6-app/src/commands/watch/round.rs` `handle_menu_check_update` (메시지 "--update로 적용하세요"); `crates/qt6-app/src/commands/update_cmd.rs` `run_update` (`guard_single_instance()`); `session.rs` `begin` (`guard_single_instance()`)
- **우선순위:** Low
- **신뢰도:** Confirmed (코드 흐름)
- **문제:** 상주 감시기가 단일 인스턴스 뮤텍스를 쥐고 있으므로 안내대로 `--update`를 실행하면 "another instance is already running"(exit 6)으로 실패한다. 먼저 `--stop`(또는 트레이 종료)을 해야 한다는 안내가 어디에도 없다.
- **영향:** 업데이트 적용이 실패하는 것처럼 보인다. 사용자가 종료 후 재시도하면 해결되므로 우회는 쉽다.
- **반증 확인:** 트레이에는 업데이트 적용 메뉴가 없고, 확인 스레드는 `check_for_update`만 호출한다. 단일 인스턴스 가드는 의도된 저널 직렬화 장치라서 제거 대상이 아니다.
- **권장 수정 방향:** 안내 문구를 "트레이에서 종료 후 --update" 또는 "--stop 후 --update"로 바꾼다. 또는 트레이에 "업데이트 적용" 메뉴를 추가해 `teardown` 복원 → `apply_update` → 종료로 이어지게 한다.
- **필요한 회귀 테스트:** 안내 문자열 스냅샷 테스트. 메뉴를 추가한다면 업데이트 적용 경로가 복원(`reflow.stop` + 저널 복원)을 먼저 수행하는지 가짜 런타임으로 확인한다.

### [ISSUE-006] 저널이 복원 완료 항목을 영구 보존해 레거시 모드에서 무한 증가

- **위치:** `crates/qt6-engine/src/journal.rs` `RestoreJournal::save` / `restore_all` / `prune_dead_entries` / `retire_stale_generations`
- **우선순위:** Low
- **신뢰도:** Confirmed (코드 확인)
- **문제:** 항목은 `restored = true`로 표시만 되고 `entries`에서 제거되지 않는다. `save`는 전체 `entries`를 pretty JSON으로 매번 다시 쓴다. `pending()`과 `record_hide`의 중복 검사는 전체를 선형으로 순회한다.
- **발생 조건:** `--no-reflow` 상주나 `--apply`를 장기간·반복 사용할 때. 기본 reflow 경로는 저널을 쓰지 않으므로 영향이 없다.
- **영향:** 저널 파일과 라운드당 처리 비용이 서서히 증가한다. 기능 오류는 없다.
- **반증 확인:** `retain`·`truncate`·compaction 호출이 `entries`에 대해 없다(`respawn_hits_ms`에만 상한이 있다).
- **권장 수정 방향:** `save` 직전 또는 `load` 시 `restored == true` 항목을 제거하거나, 최근 N개만 감사용으로 보존한다.
- **필요한 회귀 테스트:** 항목 1000개를 기록·복원한 뒤 저장하고 다시 불러오면 `entries.len()`이 상한 이하이고 `pending()`이 비어 있어야 한다.

## 5. Potential Functional Gaps

| 구분 | 내용 |
| :--- | :--- |
| Confirmed Gap | **`settings.json`은 쓰기 전용이다.** `watch_on_startup`은 등록·해제 때 저장되지만 어떤 동작에도 읽히지 않는다(`AppSettings::load` 호출은 startup.rs의 갱신용 2곳과 테스트뿐이다). 실제 상태 기준은 레지스트리다. 두 값이 어긋나도 기능 영향은 없지만, 향후 이 값을 신뢰하면 오작동한다. |
| Confirmed Gap | **콘솔 `--watch --no-reflow`를 창 닫기(X)·로그오프로 끝내면 숨긴 창이 복원되지 않는다.** `watch_ctrl_handler`는 플래그만 세우고 즉시 반환하므로 CLOSE/LOGOFF 이벤트에서는 OS가 곧바로 종료해 `teardown`이 실행되지 않는다. reflow 경로는 헬퍼가 부모 사망을 감지해 복원하므로 해당하지 않는다. 저널이 남아 `--restore-and-exit`로 복구할 수 있다. |
| Confirmed Gap | **트레이 모드는 `WM_QUERYENDSESSION`/`WM_ENDSESSION`을 처리하지 않는다**(코드 전체에서 검색 결과 없음). 로그오프 때 헬퍼와 앱이 함께 종료되면 상태 파일이 `APPLIED_EXPERIMENT`로 남을 수 있고, 다음 로그인에 "비정상 종료" 경고와 5초 nudge 대기가 매번 발생할 수 있다(추정: 종료 순서에 따라 다름). |
| Confirmed Gap | **`--stop`은 응답을 확인하지 않는다.** 상주 인스턴스가 없어도 "stop requested"를 출력하고 exit 0으로 끝난다. 다음 실행 때 `begin`이 요청 파일을 지우므로 오동작은 없다. |
| Likely Gap | **업데이트 매니페스트 만료.** `update.json`의 `expires_at`은 `2027-10-28T00:00:00Z`다. 그 전에 재서명해 배포하지 않으면 모든 클라이언트의 업데이트 확인이 실패한다. 운영 일정 항목이다. |
| Likely Gap | **`qt6-updater.exe`는 자체 업데이트 대상이 아니다.** 메인 EXE만 교체한다. 헬퍼 프로토콜이 바뀌면 `verify_helper_protocol`이 거부하고 ZIP 재설치를 안내하므로 fail-closed는 지켜진다. |
| Likely Gap | **대기 중 UI 정지.** `ensure_running`(최대 30초)과 `stop`(최대 15초)이 메인 루프에서 블로킹되는 동안 트레이 메시지 펌프가 돌지 않아 메뉴가 응답하지 않는다. `--stop` 요청 파일만 매 틱 확인된다. |
| 추정 | 카카오톡 자체 업데이트로 빌드 해시가 바뀌면 설계상 정리가 중단되고 관찰 모드가 된다. 사용자에게 "지원 빌드가 아님"을 명확히 알리는 별도 상태 문구는 있으나(`빌드 검증 실패`), 새 프로파일 배포 채널은 없다. 설계 범위 밖일 가능성이 크다. |

## 6. Documentation Mismatches

1. **README `--off` 설명:** "숨긴 창을 복원 후 계속 실행(단발에서는 복원 후 종료)". 실제로는 `main`에서 `run_restore(..., exit_after=false)` 후 항상 반환·종료한다. "계속 실행"하는 경로가 없고, 상주 감시기가 실행 중이면 `guard_single_instance`로 거부된다. `args.rs` doc 주석도 같은 문구다.
2. **README 트레이 메뉴 다이어그램:** 4개 항목만 표시한다. 실제 메뉴(`tray/mod.rs` L144-177)는 상태 보기, 지금 광고 적용, 차단 켜기/끄기, 숨긴 창 복원, 시작프로그램 등록, 복원 실패 초기화, 로그 폴더 열기, GitHub 릴리스 열기, 업데이트 확인, 복원 후 종료다.
3. **`reflow.rs` 오류 메시지:** "build_reflow_helper.ps1 후 다시 빌드하세요". 실제 스크립트는 `scripts/build_native_reflow.ps1`이다.
4. **`update/staging.rs` 설계 주석과 실제 동작:** "업데이트 후 `--apply` 자동 계승 금지: 명시적 사용자 동작 없이 광고 은닉이 재개되면 안 된다". 재실행 인자는 비어 있지만, v0.1.3에서 **인자 없는 기본 실행 자체가 watch + apply(reflow 주입)**이므로 업데이트 직후 정리가 자동으로 재개된다. 업데이터가 GUI 서브시스템이어서 재실행 앱은 트레이 모드로 뜬다(확인함). 동작은 사용자 기대에 가깝지만 주석의 불변식과는 다르다.
5. **README 빠른 시작:** "이번 기본값 변경은 새 빌드에 적용됩니다. 기존 릴리스 배포와는 구분됩니다." v0.1.3 릴리스에 이미 반영되어 있어 문구가 낡았다.
6. **README "카카오톡은 먼저 실행해 두세요"와 `--register-startup` 안내:** 시작프로그램 실행 시 이 전제가 자동으로 보장되지 않는다(ISSUE-001).
7. CLAUDE.md/AGENTS.md: 저장소 안에는 없고 상위 `c:\twbeatles-repos\AGENTS.md`(워크스페이스 공통 규칙)만 적용된다. 이와 충돌하는 구현은 없다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate

1. **ISSUE-003:** `qt_run_on_gui`의 컨텍스트 수명과 타임아웃 처리를 수정한다(힙 컨텍스트 + 완료 이벤트 + 지역 포인터 캐시). 마샬 타임아웃 후에는 언로드를 보류한다. 카카오톡 충돌 가능성을 없애는 것이 최우선이다.
2. **ISSUE-001:** 트레이·상주 모드에 "카카오톡 대기" 상태를 도입한다. 시작 시와 타깃 종료 시 모두 대기 상태로 전이한다.
3. **ISSUE-002:** 시작프로그램 등록 모드를 사용자 의도 플래그 기준으로 바꾼다.

### Phase 2 — Stability

1. **ISSUE-004:** 헬퍼 종료 사유를 구분하고 일시적 실패에 백오프 재시도를 적용한다.
2. 트레이 모드에서 `WM_QUERYENDSESSION`/`WM_ENDSESSION`을 처리해 로그오프 시 `teardown`을 수행한다. 콘솔 CLOSE/LOGOFF 핸들러는 복원 완료까지 대기한다(OS 제한 시간 안에서).
3. `ensure_running`/`stop` 대기 중에도 트레이 펌프를 돌리거나, 헬퍼 대기를 비동기 상태 기계로 바꾼다.
4. **ISSUE-005**의 안내 문구를 수정하거나 트레이 업데이트 적용 메뉴를 추가한다.
5. **ISSUE-006:** 저널을 compaction한다.

### Phase 3 — Structural

1. `ReflowRuntime`과 타깃 발견을 트레잇으로 추상화해 `run_watch` 오케스트레이션을 단위 테스트한다(현재 CodeGraph 기준 3홉 내 테스트 없음).
2. `WatchSession.apply_mode`를 `user_intent`와 `runtime_health`로 분리한다.
3. 네이티브 `qtlive.c`·`injector.c`에 Windows 하네스 테스트(가짜 수신 창, 타임아웃)를 추가하고 CI에서 실행한다.
4. 6장의 문서 불일치를 정리한다(README `--off`, 트레이 메뉴, 스크립트명, 설계 주석).

## 8. Test Recommendations

| 종류 | 대상 | 입력 조건 | 기대 결과 |
| :--- | :--- | :--- | :--- |
| Unit | ISSUE-002 등록 모드 | `apply_mode=false`가 레이아웃 실패로 설정된 세션 + 사용자 의도 "차단" | 등록 명령줄 = `"<exe>" --tray` (`--shadow` 없음) |
| Unit | ISSUE-006 저널 | 1000개 `record_hide` → 전부 `restore_all` 성공 → `save`/`load` | 재로드 후 `entries.len() <= 상한`, `pending()` 비어 있음 |
| Unit | `normalize_default_mode` + 업데이트 재실행 | 인자 없음, 콘솔 없음 | watch=true, apply=true, 트레이 진입. 의도된 동작이면 주석을 갱신하고 이 테스트로 고정 |
| Integration | ISSUE-001 대기 상태 | 가짜 발견 함수가 3회 `None` 후 PID 반환 | 종료 코드 없이 세션 시작, 트레이 상태 "카카오톡 대기 중" → "정리 중" |
| Integration | ISSUE-001 재시작 | 실행 중 발견 함수가 2틱 동안 `None` 후 새 PID 반환 | `teardown` 호출 없음, 새 PID로 빌드 검증 후 `ensure_running` 재호출 |
| Integration | ISSUE-004 재시도 | 가짜 런타임이 1회 `Err("종료됨")` 후 Ok | 백오프 후 재시도, `apply_mode`(사용자 의도) 유지, `layout_error` 해제 |
| Integration | reflow 제어 파일 | `qt-reflow-state.json`이 다른 `session_id`의 `APPLIED_EXPERIMENT` | `ensure_running`이 이를 자기 세션 성공으로 오인하지 않음(현재 `state_is`의 세션 비교를 회귀 고정) |
| Concurrency | ISSUE-003 | 수신 창 프로시저가 5.5초 블록 + `qt_run_on_gui` 호출 | `RES_MARSHAL_TIMEOUT` 반환, AppVerifier/ASan에서 접근 위반 없음, 작업 완료 전 `FreeLibrary` 없음 |
| Concurrency | `--stop` 중 초기화 | `ensure_running` 30초 대기 중 `watch-stop.request` 생성 | 1틱 안에 초기화 중단, 헬퍼 종료 후 상태 `RESTORED`이거나 미적용 |
| E2E (수동/실기) | 로그인 시작 | 시작프로그램 등록 후 재부팅, 카카오톡 자동 시작이 5초 지연 | 로그인 30초 안에 하단 공간 제거 상태, 트레이 아이콘 존재 |
| E2E (수동/실기) | 장시간 상주 | 24시간 상주, 탭 전환·최소화·잠금·절전 복귀 각 10회 | 카카오톡 충돌 0, 차단 상태 유지 또는 자동 복구, 실패 시 사유가 로그에 기록됨 |
| Regression | 트레이 업데이트 안내 | 트레이에서 업데이트 확인 → 안내대로 실행 | 안내된 절차가 성공(exit 0)으로 끝남 |
| Platform-specific | 로그오프 | 트레이 상주 + reflow 적용 상태에서 로그오프 → 재로그인 | 재로그인 시 "비정상 종료" 경고 없음(상태 `RESTORED`/`TARGET_DETACHED`) |
| Platform-specific | 콘솔 닫기 | `--watch --no-reflow` 콘솔 창 X 버튼 | 숨긴 광고 창 복원(수정 후) 또는 저널에 미복원 항목 + 다음 실행 시 안내 |

## 9. Final Assessment

| 항목 | 평가 | 근거 |
| :--- | :--- | :--- |
| Functional Correctness | **Acceptable** | 판정·게이트·적용·복원 로직은 정확하고 fail-closed다. 상주 생존 정책(ISSUE-001)과 상태 오염(ISSUE-002)이 기능 결함이다. |
| Runtime Stability | **Needs Work** | 타깃 부재 시 즉시 종료, 일시적 실패의 영구 중단(ISSUE-004), 타이밍 조건부 타깃 충돌(ISSUE-003). |
| Data Integrity | **Good** | 원자적 저장, 손상 자가 치유, 업데이트 백업·중단 복구·롤백, 서명·SHA·크기 검증. 저널 증가(ISSUE-006)는 경미하다. |
| Error Resilience | **Acceptable** | 헬퍼 부모 사망·타깃 종료·중지 파일 시 복원, 드리프트 중단과 3회 연속 재검증 해제가 있다. 재시도·백오프와 로그오프 처리가 없다. |
| Cross-platform Robustness | **Acceptable** | Windows 전용이 명시되어 있고 비 Windows에서는 exit 2로 정상 거부한다. Windows 내 세션 이벤트(로그오프·절전) 처리가 약하다. |
| Test Confidence | **Needs Work** | 106개 테스트는 순수 로직·저널·업데이트 교체를 잘 덮는다. watch 오케스트레이션과 네이티브 주입·마샬 경로는 자동 테스트가 없다(CodeGraph 3홉 내 테스트 없음 확인). |

### 실제로 먼저 수정할 문제 3개

1. **[ISSUE-003]** `qt_run_on_gui` 타임아웃 시 컨텍스트 수명과 NULL 역참조. 사용자 메신저 충돌을 막는다.
2. **[ISSUE-001]** 트레이·상주 모드의 "카카오톡 대기" 상태. 로그인 자동 시작과 카카오톡 재시작 시 차단 상실을 막는다.
3. **[ISSUE-002] + [ISSUE-004]** 사용자 의도와 런타임 실패의 분리, 일시적 실패 재시도. 차단이 조용히 꺼지거나 시작프로그램이 관찰 전용으로 등록되는 것을 막는다.
