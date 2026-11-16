# Project Audit

- 감사 일자: 2026-11-16 (Asia/Seoul)
- 대상: `main` @ `7a81434` (workspace v0.1.8), 시작 시 작업 트리 clean
- 결과: **Medium 1건(Confirmed)**, 문서 불일치 6건. Critical·High는 확인하지 못했다.
- 이전 감사(2026-11-03, `git log -- PROJECT_AUDIT.md`)의 ISSUE-001~004는 조치 기록([docs/AUDIT_REMEDIATION.md](docs/AUDIT_REMEDIATION.md))과 현행 코드를 대조했다. 재발이 없어 다시 등록하지 않았다. 당시 보고서 원문은 git 이력에 남아 있다.

## 0. Remediation Status — 2026-11-16

감사 뒤 같은 날 후속 수정을 진행했다. 1~9절은 수정 전 스냅샷(`7a81434`) 기준의 근거 기록이다.

| 항목 | 조치 |
| --- | --- |
| ISSUE-001 | 종료 결과 판정 `qt6_app::exit_report::summarize_exit` 추가. `teardown`은 판정을 로그·트레이 알림·`watch-exit.result`에 기록한다. `--stop`은 결과를 읽어 미확인 시 종료 코드 5로 안내하고, `--update`는 로그를 남긴다. [차단 끄기]도 복원 실패를 알림에 표시한다 |
| 문서 불일치 1~6 | README의 무조건 복원·백신/사내 규정 무충돌·삭제 후 잔재 없음·CPU 수치·업데이터 범위·`--stop` 설명을 구현에 맞게 수정 |
| 검증 | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`(225 passed, 0 failed, 신규 5), `cargo build --release --locked -p qt6-app -p qt6-updater` |
| 미실행 | 실제 카카오톡 E2E(복원 실패 유도 포함), 실제 트레이 알림 표시 확인, 릴리스 패키징·서명·게시 |

## 1. Executive Summary

**전체 상태:** 여러 차례의 감사 후속으로 안전 장치가 촘촘하다. 빌드 해시/서명 검증, fail-closed 프로파일, 단일 인스턴스·설정 뮤텍스, sync_all 후 rename 저장, 서명 매니페스트 + 크기/해시 검증 업데이트, 원격 스레드 수명 보호, 부모 종료 시 헬퍼 자가 복원이 모두 코드와 테스트로 확인된다. 기존 테스트 220개는 전부 통과했다.

**전체 위험도:** 낮음~중간. 이번에 남은 문제는 기능 실패가 아니라 실패를 성공처럼 보고하는 문제다.

**가장 중요한 문제**

1. **ISSUE-001 / Medium / Confirmed:** 종료·`--stop`·[차단 끄기] 때 기본 리플로우 경로의 복원 실패가 사용자에게 보이지 않는다. 트레이 알림은 정상 종료에서도 "0개 창 복원"을 띄우고, `--stop`은 결과와 관계없이 "복원 후 종료했습니다"를 출력한다.
2. **문서 회귀:** 11/13 README 개편에서 이전 감사 때 고친 "100% 원복" 같은 무조건 표현이 되돌아왔다. 프로세스 주입 방식인데 "백신 오탐·사내 보안 소프트웨어 충돌 위험이 없다"는 문구도 들어갔다(6절).

**데이터 손상/유실 가능성:** 카카오톡 설치 파일·채팅 DB·hosts/DNS에 쓰는 경로는 없다. 앱 자체 설정·저널은 원자적으로 저장된다. 이번 이슈로 데이터 손상이 생기지는 않는다. 다만 복원이 실패하면 광고 Loader가 숨겨진 채 남을 수 있고 사용자는 이를 모른다. 카카오톡을 재시작하면 복구된다.

**먼저 수정할 영역:** 종료 결과 보고 경로(`commands/watch/mod.rs::teardown`, `commands/stop.rs`), 그다음 README 안전 문구.

## 2. Project Understanding

### 목적

카카오톡 PC 베타(Qt6, `KakaoTalkUI.exe`)의 하단 광고 영역을 접고 목록을 확장한다. 관리자 권한 없이 동작하며 종료 시 복원을 시도한다. 저장소에 `CLAUDE.md`·`AGENTS.md`는 없다. 개발 규칙은 [QT6_QUALITY_GATES.md](QT6_QUALITY_GATES.md), [docs/ARCHITECTURE_AND_HANDOFF_PLAN.md](docs/ARCHITECTURE_AND_HANDOFF_PLAN.md), CI(`.github/workflows/ci.yml`, windows-latest: fmt·clippy·test·release build)를 기준으로 했다.

### Entrypoint와 모듈

| 구분 | 위치 | 책임 |
| --- | --- | --- |
| 메인 CLI | `crates/qt6-app/src/main.rs` | 파싱 → `normalize_default_mode` → 명령 분기 (`--stop`·`--update`·`--watch`/`--tray`·`--apply`·`--off` 등) |
| 상주 세션 | `commands/watch/{mod,session/*,round/*}.rs` | `WatchSession::begin` → 이벤트/주기 루프 → `teardown` |
| 리플로우 런타임 | `qt6-app/src/reflow/*` | 내장 네이티브 헬퍼(`qt6-reflow-*.exe`) 기동·상태 파일 대조·복원 요청 |
| 네이티브 헬퍼 | `native/reflow/injector.c`, `payload.c` | 대상 검증 → payload DLL 원격 로드 → QML Loader 숨김·유지·복원 |
| 레거시 HWND 경로 | `qt6-engine`, `qt6-win32` | 창 숨김·복원 저널 (`restore_journal.json`) |
| 업데이트 | `qt6-app/src/update/*`, `crates/qt6-updater` | 서명 매니페스트 확인 → 스테이징 → 헬퍼가 PID 종료 대기 후 교체·재실행 |

### 저장 방식·외부 의존성

- `%APPDATA%\KakaoTalkQt6AdBlocker\`: `qt6_settings.json`(뮤텍스 + sync_all + rename), `restore_journal.json`, `qt6_adblock.log`(1MB×3 회전), `reflow-runtime\`(헬퍼 EXE, payload DLL, `qt-reflow-state.json`, 제어 파일), `watch-stop.request`
- 레지스트리: `HKCU\...\Run`, `StartupApproved\Run`
- 네트워크: GitHub 릴리스의 `update.json`(ed25519 서명, 만료 시각)과 EXE (ureq + rustls, connect 30s / read 60s / total 90s, 일시 오류 2회 재시도)

### 핵심 실행 흐름

```
더블클릭/로그인 → main → normalize_default_mode(watch+apply) → should_enter_tray
  → WatchSession::begin (단일 인스턴스·설정 뮤텍스, 영속 차단 의도, 트레이, 빌드 검증, 잔재 감지)
  → loop { pump_tray → refresh_target_on_restart → check_drift → process_menu
           → run_reflow_step → ReflowRuntime::ensure_running → 헬퍼 --apply --hold
           → payload: OP_INSPECT/OP_APPLY/OP_MAINTAIN }
  → 종료 신호(트레이 [복원 후 종료] / watch-stop.request / Ctrl+C)
  → teardown → ReflowRuntime::stop_with(qt-reflow.stop, 최대 15s) → 저널 복원 → exit(0|5)

--stop  → stop_running_watcher → watch-stop.request 작성 → 인스턴스 뮤텍스 확보 대기(45s) → 결과 출력
--update → check_for_update → stop_running_watcher(hold) → prepare_update → launch_helper → exit
          → qt6-updater: wait pid → 백업·교체·해시 확인 → 재실행
```

## 3. Audit Coverage & Limitations

### 확인한 모듈

`main.rs`, `cli/modes.rs`, `settings.rs`, `config.rs`, `commands/{startup,stop,restore,update_cmd}.rs`, `commands/watch/{mod,session/begin,session/lifecycle,session/policy,round/menu,round/update_round}.rs`, `runtime/{instance,console}.rs`, `reflow/{runtime,state}.rs`, `update/{http,manifest,staging/launch,staging/helper}.rs`, `qt6-updater/src/{main,process}.rs`, `qt6-win32/src/tray/mod.rs`(메뉴 구성), `native/reflow/injector.c`(stop 파일·hold 루프·restore tail).

### CodeGraph로 분석한 호출 관계

- `main` → `normalize_default_mode` / `should_enter_tray` / 명령 분기
- `run_update` → `acquire_instance_for_update` → `stop_running_watcher`
- `launch_helper` ← `apply_update` ← `run_update`; `handle_menu_install_update_with` ← `dispatch_menu`
- `WatchSession` 메서드(`stop_reflow`, `refresh_target_on_restart`, `release_target`, `check_drift`, `retry_tray_install_if_due`) ← `run_watch` 루프
- `dispatch_menu` → `handle_menu_toggle_enabled` 등 메뉴 핸들러

CodeGraph는 C 소스의 원격 호출(`run_remote_op` → payload)과 프로세스 경계(Rust ↔ 헬퍼 상태 파일)를 잇지 못한다. 이 부분은 소스를 직접 읽어 보완했다.

### 실행한 테스트

- 감사 시점: `cargo test --workspace` → **220 passed, 0 failed**
- 수정 후: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` → **225 passed, 0 failed**, `cargo build --release --locked -p qt6-app -p qt6-updater` 성공

### 확인하지 못한 환경

실제 카카오톡 베타 실행·주입·복원(E2E), 실제 트레이 풍선 표시, OS 로그오프/종료, 장시간 동작, DPI/다중 모니터, 실제 GitHub 업데이트 다운로드, 백신/EDR 환경. 네이티브 selftest는 이번에 따로 빌드·실행하지 않았다(`embedded_runtime_matches_the_current_build_artifact`로 내장 헬퍼와 산출물의 일치만 확인).

## 4. High-Risk Issues

### [ISSUE-001] 종료·중지·차단 끄기의 레이아웃 복원 실패가 사용자에게 성공처럼 보고됨

- **위치:** `crates/qt6-app/src/commands/watch/mod.rs` / `teardown`; `crates/qt6-app/src/commands/stop.rs` / `run_stop`; `crates/qt6-app/src/runtime/instance.rs` / `stop_running_watcher`; `crates/qt6-app/src/commands/watch/round/menu.rs` / `handle_menu_toggle_enabled`
- **우선순위:** Medium
- **신뢰도:** Confirmed (코드 흐름)
- **문제:**
  1. `teardown`은 `reflow.stop_with(...)`의 오류를 `.is_err()`로 bool로만 바꾸고 사유를 버린다. 로그도 남기지 않는다.
  2. 트레이 알림은 `format!("종료합니다: {okc}개 창 복원")`이고, `okc`는 레거시 저널의 `Restored` 수다. 기본 리플로우 경로는 저널을 쓰지 않으므로 정상 종료에도 "0개 창 복원"이 뜬다. 복원 실패 때도 같은 문구가 뜬다.
  3. 실패는 종료 코드 5로만 표현되는데, 트레이 상주는 콘솔이 없어 아무도 이 코드를 보지 않는다.
  4. `stop_running_watcher`의 `Stopped`는 "인스턴스 뮤텍스를 얻었다"는 뜻일 뿐이다. 그런데도 `run_stop`은 무조건 "상주 감시기가 복원 후 종료했습니다"를 출력하고 0으로 끝난다.
  5. [차단 끄기]는 `layout_error = stop_reflow().err()`를 저장한 뒤 알림 문구를 "차단 중지 · 관찰 유지"로 덮어쓴다.
- **발생 조건:** 헬퍼가 15초 안에 복원 응답을 못 함(GUI 정지·marshal timeout으로 kill), `RESTORE_FAILED`(Loader 사후 조건 불일치, `op-stuck`), 상태 파일 쓰기 실패. 헬퍼 코드에 실제로 존재하는 경로들이다.
- **영향:** 광고 Loader가 숨겨진 채 남거나 레이아웃이 어긋나도 사용자는 "복원됐다"고 안내받는다. 카카오톡 재시작이 필요하다는 안내가 없다. `--stop`을 쓰는 스크립트·배치도 실패를 감지하지 못한다. README의 "100% 원복" 문구와 겹쳐 신뢰 문제가 된다.
- **근거:** `teardown`(수정 전 104~112행: bool 변환, 133~142행: 알림, 151행: exit 코드), `run_stop` 19~21행, `StopOutcome::Stopped` 정의, `menu.rs` 171~173행.
- **반증 확인:**
  - 다음 시작의 `detect_unclean_shutdown`이 `RESTORE_FAILED`/`APPLIED_EXPERIMENT`를 감지해 로그와 알림을 남긴다. 하지만 다음 실행 때에만 동작하고, 그 사이 사용자는 잘못된 안내를 받은 상태다.
  - 헬퍼는 부모가 죽으면 hold 루프를 빠져나와 restore tail을 실행한다. 이는 복원을 시도할 뿐 결과를 보고하지는 않는다.
  - 상주 루프 중의 실패는 `layout_error`가 툴팁에 반영된다. 종료 경로는 루프 밖이라 해당하지 않는다.
  - 프레임워크·OS가 대신 보고하는 장치는 없다.
- **호출/영향 범위:** `teardown` ← `run_watch`(모든 상주·콘솔 watch 종료). `stop_running_watcher` ← `run_stop`, `acquire_instance_for_update`(트레이 [업데이트 설치] → `--update`). `handle_menu_toggle_enabled` ← `dispatch_menu`.
- **권장 수정 방향:** 종료 결과를 순수 함수로 판정한다(리플로우 활성 여부·헬퍼 오류·창 복원/실패 수·저널 저장). 결과를 로그·알림·결과 파일 세 곳에 같은 판정으로 남긴다. `--stop`은 요청 전에 이전 결과 파일을 지우고, 종료 후 결과 파일을 읽어 미확인이면 종료 코드 5와 재시작 안내를 낸다. [차단 끄기]는 오류가 있으면 알림에 표시한다.
- **필요한 회귀 테스트:** 판정 함수 단위 테스트(헬퍼 오류 → 미확인 + 재시작 안내, 창 실패/저널 실패 → 미확인, 리플로우 성공 → "0개" 문구 없음, 유휴 종료 → "종료합니다"), 결과 파일 왕복·손상·삭제 테스트. 실기에서는 헬퍼를 일시 정지시켜 15초 타임아웃을 유도하고 `--stop` 종료 코드 5를 확인한다.
- **조치:** 0절 참조 (`crates/qt6-app/src/exit_report.rs`, 테스트 5개).

## 5. Potential Functional Gaps

| 분류 | 항목 | 판단 |
| --- | --- | --- |
| Confirmed Gap | `--off`/`--restore-and-exit`는 레거시 저널만 복원한다. 기본 리플로우 경로의 잔재(헬퍼가 kill돼 Loader가 숨겨진 채 남은 경우)는 다루지 않고 "nothing to restore"로 0 종료한다 | 현재 README는 이 옵션을 안내하지 않고 `--stop`을 안내하므로 버그로 분류하지 않았다. `detect_unclean_shutdown` 상태를 함께 보고하거나 카카오톡 재시작을 안내하면 좋다 |
| Likely Gap | 상주가 실행 중이지 않을 때 콘솔에서 `--update`를 실행해도 교체 뒤 헬퍼가 인자 없는 기본 실행(트레이 상주 + 영속 차단 의도)으로 앱을 다시 띄운다 (`launch_helper`는 `--no-relaunch`를 넘기지 않는다) | `watcher_stopped`가 계산되지만 재실행 여부에 쓰이지 않는다. "업데이트만" 원한 사용자에게는 뜻밖의 상주 시작일 수 있다. 설계 의도일 가능성도 있다 |
| Likely Gap | 이전 세션이 `RESTORE_FAILED`로 끝난 뒤 헬퍼를 새로 띄우지 않는 세션(차단 꺼짐·관찰 전용)이 이어지면, 상태 파일이 갱신되지 않아 매 시작마다 "비정상 종료" 안내가 반복된다 | `begin`은 잔재를 감지해 nudge만 하고 상태 파일을 정리하지 않는다. 카카오톡 PID가 바뀌었으면 잔재로 볼 이유가 없다 |
| 추정 | 업데이트 아티팩트 다운로드 전체 제한 90초 | 현재 4.3MB 기준 약 48KB/s 이하 회선에서 실패한다. 재시도로 해결되지 않는 느린 회선은 드물다고 보고 이슈로 올리지 않았다 |
| Confirmed Gap | CI에 실제 카카오톡 E2E·복원 실패 유도·OS 종료 lane이 없다 | 기존 감사와 같다. 자동 테스트는 pure/fake/native selftest 중심 |

## 6. Documentation Mismatches

README(11/13 개편본, `7a81434`)와 구현을 대조했다.

1. **무조건 복원 표현 (회귀):** "3. 100% 원복 / 카톡 재시작 없이 복구", "원클릭 100% 깨끗한 원상 복구 … 즉시 … 무결하게 복원". 실제로는 15초 타임아웃 kill, `RESTORE_FAILED`, 다음 시작 잔재 감지와 "카카오톡 재시작" 안내 경로가 있다. 개편 전 README의 "종료 시 원상 복원 시도 … 확인하지 못하면 로그에 실패를 남깁니다. 이때는 카카오톡을 재시작" 문구가 사라졌다.
2. **프로세스 주입 미고지와 보안 소프트웨어 무충돌 단정:** "카카오톡 원본 파일을 수정하지 않아 백신 오탐이나 카카오톡 계정 제재 위험이 없습니다", "사내 보안 규정이나 보안 소프트웨어(DLP/백신)와 충돌하지 않는 안전한 방식". 기본 경로는 `CreateRemoteThread` + `LoadLibraryW`로 payload DLL을 카카오톡 프로세스에 불러온다(`injector.c::inject_payload`). 이는 보안 제품이 흔히 탐지하는 기법이다. 파일을 수정하지 않는다는 말은 맞지만, 위험이 없다는 결론은 근거가 없다. 계정 제재 여부도 검증할 수 없다.
3. **"사내 규정 위반 없이" 사용 가능:** 사내 규정은 프로그램이 판단할 수 없다.
4. **삭제 후 잔재 없음:** "폴더를 통째로 휴지통에 버리시면 … 시스템에 남는 찌꺼기 파일이 없습니다". 실제로는 `%APPDATA%\KakaoTalkQt6AdBlocker\`(설정·로그·저널·헬퍼 EXE·payload DLL)가 남는다.
5. **CPU 수치 자체 불일치:** 표는 "0.1% ~ 0.3%", 본문 제목은 "0.1% 미만"이다. "이벤트가 올 때만 반응" 설명과 달리 최소 1초 주기 점검과 헬퍼의 600ms 주기 유지 연산도 있다.
6. **업데이트 범위 누락:** 개편 전 README에 있던 "업데이트는 `kakaotalk-qt6-adblocker.exe`만 교체하며 `qt6-updater.exe`가 바뀐 릴리스는 ZIP으로 덮어써야 함" 안내가 사라졌다. 구현(`launch_helper`, `verify_helper_protocol`)은 그대로다.

트레이 메뉴 구성(`tray/mod.rs`)과 README의 메뉴 표는 일치한다. `Rust 1.88+`는 let-chain 사용(`reflow/runtime.rs`)과 맞다. 0절대로 1~6을 README에 반영했다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate

- ISSUE-001: 종료 결과 판정·기록·보고 일원화 (`teardown`, `--stop`, `--update`, [차단 끄기]) — **조치 완료**
- README 안전 문구 정정(6절 1~4) — **조치 완료**

### Phase 2 — Stability

- `--off`/`--restore-and-exit`가 리플로우 잔재 상태(`detect_unclean_shutdown`)를 함께 보고하게 한다
- 잔재 감지 뒤 대상 PID가 바뀌었으면 상태 파일을 정리해 안내 반복을 막는다
- 콘솔 `--update`에서 상주가 없었으면 `--no-relaunch`를 넘길지 결정하고 문서화한다

### Phase 3 — Structural

- `teardown`을 `WatchSession` 의존이 없는 순수 판정 + 부수효과 함수로 더 분리해 FakeWin32/가짜 `ReflowRuntime`으로 종료 경로 전체를 테스트한다
- `ReflowRuntime`에 헬퍼 기동·상태 파일 주입 지점을 두어 15초 타임아웃·`RESTORE_FAILED`를 프로세스 없이 재현한다

## 8. Test Recommendations

| 유형 | 입력 조건 | 기대 결과 |
| --- | --- | --- |
| Unit | `summarize_exit(true, Some("레이아웃 복원 응답 대기 시간 초과"), 0, 0, true)` | `restored_ok=false`, 문구에 사유·"재시작" 포함 (추가됨) |
| Unit | `summarize_exit(true, None, 0, 0, true)` | `restored_ok=true`, "0" 미포함 (추가됨) |
| Unit | 창 실패 1 / 저널 저장 실패 | `restored_ok=false` (추가됨) |
| Unit | 결과 파일 `restored`/`restore-unconfirmed`/쓰레기 값/없음 | `Some(true)`/`Some(false)`/`None`/`None` (추가됨) |
| Integration | 가짜 헬퍼가 `qt-reflow.stop`에 응답하지 않음 → `stop_with` | 15초 뒤 `Err`, `child=None`, 결과 파일 `restore-unconfirmed` |
| Integration | 상주 대신 결과 파일만 쓰고 끝나는 더미 프로세스가 인스턴스 뮤텍스를 쥠 → `run_stop` | 미확인이면 종료 코드 5, 확인이면 0 |
| End-to-End | 실제 카카오톡 + 적용 상태에서 트레이 [복원 후 종료] | 알림 "원래 화면으로 복원했습니다", 로그 `watch exit: restored_ok=true`, Loader 표시 |
| End-to-End | 헬퍼 프로세스를 일시 정지(debugger/`NtSuspendProcess`) 후 `--stop` | 약 15초 뒤 종료 코드 5, 재시작 안내 출력 |
| Concurrency | `--stop` 두 개 동시 실행 | 둘 다 종료 후 같은 결과 보고. 결과 파일 삭제 경합으로 거짓 성공 없음 |
| Regression | [차단 끄기] 중 `stop_reflow` 실패 | 알림에 "복원 미확인" 표시, 로그 `blocking off: restore unconfirmed` |
| Platform-specific | `%APPDATA%` 미설정·비ASCII 사용자 경로 | 결과 파일·로그 경로가 `runtime_paths` 규칙을 따르고 쓰기 성공 |

## 9. Final Assessment

| 항목 | 평가 | 근거 |
| --- | --- | --- |
| Functional Correctness | Good | 진입 분기·차단 의도·업데이트·시작프로그램 흐름이 테스트와 일치한다. 남은 결함은 보고 정확성이다 |
| Runtime Stability | Good | 타임아웃·재시도·백오프·단일 비행·부모 종료 감지가 갖춰져 있다 |
| Data Integrity | Good | 설정은 뮤텍스 + sync_all + rename, 손상본 백업. 업데이트는 서명 + 크기 + 해시 + 백업 롤백 |
| Error Resilience | Acceptable | 실패 처리는 충실하다. 종료 경로의 실패 보고가 빠져 있었다(ISSUE-001, 조치) |
| Cross-platform Robustness | Acceptable | Windows 전용 제품이다. 비-Windows는 스텁·종료 코드 2로 명확하다. CI는 windows-latest만 돈다 |
| Test Confidence | Acceptable | 225개 자동 테스트와 native selftest가 있다. 실제 카카오톡 E2E·복원 실패 유도는 자동화되지 않았다 |

**실제로 먼저 수정할 문제 3개**

1. ISSUE-001 — 종료·`--stop`·[차단 끄기]의 복원 실패 보고 (조치 완료)
2. README의 무조건 복원·보안 소프트웨어 무충돌 단정 문구 정정 (조치 완료)
3. `--off`/`--restore-and-exit`의 리플로우 잔재 미보고와 잔재 안내 반복 (Phase 2, 미조치)
