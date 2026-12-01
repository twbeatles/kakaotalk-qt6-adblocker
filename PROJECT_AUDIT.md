# Project Audit — kakaotalk-qt-adblocker

- 감사일: 2026-12-01 (UTC)
- 대상: 프로젝트 루트 전체 (Rust 워크스페이스 + 네이티브 리플로우 헬퍼 + 스크립트/패키징)
- 버전: `Cargo.toml` workspace `0.1.9`
- 원칙: 코드 수정 없이 읽기·호출관계 분석·테스트 실행만으로 감사. 실행하지 않은 검증은 실행했다고 쓰지 않는다.

## 1. Executive Summary

프로젝트 전체 상태는 **양호한 편이며 핵심 안전 설계가 실제로 코드로 강제**되고 있다.
광고 은닉에 이르는 모든 변경 경로는 `MutationSafetyGate`(`crates/qt6-engine/src/gate.rs`)와
빌드 검증(`crates/qt6-engine/src/verifier.rs` + `crates/qt6-app/src/runtime/target.rs`)을 통과해야 하며,
복원은 자신이 숨긴 창만 되돌린다(`crates/qt6-engine/src/journal.rs`, 소유권·PID·시작시각·윈도우 식별자 4중 확인).
저널·설정 파일은 원자적 저장(임시파일 + rename + fsync)과 손상 시 자가 치유(`.corrupt-<ts>.bak` 격리)를 갖추고 있다.
`cargo test --workspace` 236개 전원 통과, `cargo fmt --check` 통과,
`cargo clippy --workspace --all-targets -- -D warnings` 통과를 본 감사에서 직접 확인했다.

전체 위험도: **중간(Medium)**. 데이터 파괴·보안 침해에 해당하는 Critical 이슈는 발견하지 못했다.
다만 복원 보장(제품의 핵심 약속)이 깨지는 좁지만 현실적인 경로 1건과,
종료·동시실행·업데이트락에서 복구 가능하지만 사용자 개입이 필요한 문제 3건을 확인했다.

가장 중요한 문제 3개:

1. `ISSUE-001` — 단발 `--apply` 경로에서 이전 세대 저널을 정리하지 않아,
   PID·HWND가 모두 재사용되는 조건에서 현재 프로세스가 숨긴 창이 영구히 복원 대상에서 제외된다 (High / Likely).
2. `ISSUE-002` — OS 종료·로그오프·콘솔 닫기 시 복원 대기(최대 15초)가 OS 유예(~5초)를 초과해
   복원이 중간에 잘리고 종료 결과 파일이 남지 않는다 (Medium / Likely).
3. `ISSUE-003` — 단일 인스턴스 뮤텍스가 세션 범위(`Local\`)라서 동일 사용자가
   2개 세션에서 동시 실행하면 공유 저널 파일이 last-writer-wins로 덮어씌워진다 (Medium / Likely).

데이터 손상/유실 가능성: **정상 단일 세션 사용에서는 없음**에 가깝다.
저널·설정·업데이트 교체 모두 원자적 프로토콜이며 손상 시 자가 치유된다.
유실에 준하는 상태(숨긴 창이 복원되지 않음)는 `ISSUE-001`의 좁은 조건,
또는 카카오톡이 먼저 죽는 경우에 발생하며, 카카오톡 재시작으로 레이아웃이 초기화되어 자가 치유된다.

가장 먼저 수정할 영역: **복원 소유권 기록 경로**(`state.rs` `apply` + 단발 `apply.rs`),
즉 `ISSUE-001`의 1줄 수준 수정(적용 전 stale 세대 정리)이 가성비가 가장 높다.

## 2. Project Understanding

### 목적

카카오톡 PC 최신 정식 버전(Qt6, 실행 파일 `KakaoTalkUI.exe`)의 하단 광고 영역을 제거하고,
대화 목록을 하단까지 확장하는 Windows 전용 상주형 유틸리티. 원본 바이너리·시스템 설정 무변조,
관리자 권한 불필요, 종료 시 원복이 제품 약속이다.

### 주요 entrypoint

`crates/qt6-app/src/main.rs` `main()` — clap 파싱 → `normalize_default_mode` →
`should_enter_tray` 순으로 분기한다. 종료 코드는 0=정상, 2=미지원 OS, 3=미검증 빌드,
4=관심 오류, 5=복원 실패, 6=권한·잠금 실패로 고정되어 있다.

- `run_watch` — 상주 감시 (기본·더블클릭·로그인 시작 경로)
- `run_apply` — 단발 1회 은닉 (`--apply`)
- `run_shadow` — 관찰 전용 0-변경 진단 (`--shadow`, I01)
- `run_restore` — 저널 기반 복원 (`--off` / `--restore-and-exit`)
- `run_stop` — 상주 감시기에 복원 후 종료 요청 (`--stop`, `watch-stop.request` 파일 신호)
- `run_update` / `run_check_update` — 서명 검증 업데이트 (`--update` / `--check-update`)
- `run_startup` / `run_self_check` / `run_inspect` / `run_dump_tree`

### 핵심 모듈

- `crates/qt6-core` — 순수 데이터 모델·판정(`Decision`)·프로파일. I/O 없음.
- `crates/qt6-win32` — Win32 백엔드(`RealWin32`/`FakeWin32`), 프로세스 열거·시작시각·서명자 조회,
  단일 인스턴스 뮤텍스, 트레이, 시작프로그램 등록.
- `crates/qt6-engine` — 안전 게이트(`gate.rs`), 타깃 검증(`verifier.rs`),
  적용/복원 상태기계(`state.rs`), 복원 저널(`journal.rs`).
- `crates/qt6-app` — CLI·명령 핸들러·상주 세션(`commands/watch/`), 리플로우 헬퍼 생명주기(`reflow/`),
  업데이트 채널(`update/`), 설정(`settings.rs`), 경로(`config.rs`), 종료 보고(`exit_report.rs`).
- `crates/qt6-updater` — 교체 트랜잭션 헬퍼(rename-rename 프로토콜, `transaction.rs`).
- `native/reflow` — C 리플로우 헬퍼. `CreateRemoteThread` + `LoadLibraryW`로 대상에 주입 후
  QML 레이아웃을 기하·구조 펜스 통과 시에만 변경한다(`reflow_proto.h`, `injector.c`, `payload.c`).

### 데이터 저장 방식

DB 없음. `%APPDATA%/KakaoTalkQt6AdBlocker/` 아래 JSON 파일:

- `qt_settings.json` — 차단 의도·자동 시작 의도 (원자 저장 + 손상 자가 치유)
- `restore_journal.json` — 숨긴 창 소유권 기록 (원자 저장 + 손상 자가 치유, 미복원 항목만 유지)
- `watch-stop.request` / `watch-exit.result` — 중지 신호 / 종료 복원 판정 1줄 파일
- `reflow-runtime/` — 헬퍼 제어 상태(`qt-reflow-state.json` 등), 세션 id로 신선도 확인

### 외부 의존성

- crates.io: `clap`, `serde/serde_json`, `crossbeam-channel`, `ed25519-dalek`, `sha2`, `hex`,
  `base64`, `ureq`, `windows`, `thiserror`, `winresource`(빌드)
- 네트워크: GitHub Releases (`update.json` 매니페스트 + exe 아티팩트, ed25519 서명 필수, HTTPS 고정 URL)
- OS: Windows 10/11 64-bit 전제. 비 Windows에서는 각 명령이 종료 코드 2로 깨끗이 거부된다.

### 핵심 실행 흐름

```text
Entry Point (main.rs: 파싱·모드 정규화·tray 판정)
  → Handler (commands/watch|apply|restore|stop|update_cmd)
    → Core Logic (runtime 가드: guard_single_instance → ConfigMutex →
                   discover_target_pid → verify_current_build(해시+서명자+이름))
      → DB/File/API
          (a) 레거시 경로: engine.apply → SW_HIDE + journal.record_hide (파일: restore_journal.json)
          (b) 기본 경로: ReflowRuntime.ensure_running → 헬퍼 프로세스 기동 →
              injector가 대상에 DLL 주입 → 펜스 통과 시 QML Loader 정리 (파일: reflow-runtime/state)
          (c) 업데이트: manifest 다운로드·서명검증 → 스테이징 → qt6-updater 헬퍼가 rename-rename 교체
      → Result (tray 알림 + 로그 + watch-exit.result / 종료 코드 0~6)
```

종료 흐름(정상): `WATCH_STOP`/`quit_requested`/`watch-stop.request`
→ `teardown()` → `reflow.stop_with()`(최대 15초, 트레이 펌프 병행)
→ 레거시 저널 `prune_dead_entries` + `restore_all`
→ `persist_journal` → `summarize_exit` → 알림·로그·결과파일 → `exit(0 또는 5)`.

## 3. Audit Coverage & Limitations

### 실제 확인한 주요 모듈

- 진입·분 вет기: `main.rs`, `cli/args.rs`, `cli/modes.rs` (정규화·tray 라우팅 전수 추적)
- 상주 루프: `commands/watch/mod.rs`(teardown 포함), `session/begin.rs`,
  `session/lifecycle.rs`(drift·재탐색), `round/reflow_step.rs`, `round/intent.rs`,
  `round/update_round.rs`
- 상태·소유권: `engine/state.rs`(apply/shadow/restore), `engine/journal.rs`(전체),
  `engine/gate.rs`(전체), `engine/verifier.rs`(전체)
- 타깃·일시중단: `runtime/target.rs`, `runtime/suspend.rs`, `runtime/instance.rs`
- 단발·복원·중지: `commands/apply.rs`, `commands/restore.rs`, `commands/stop.rs`
- 업데이트: `update/manifest.rs`, `update/http.rs`, `update/model.rs`,
  `update/staging/launch.rs`, `update/staging/lock.rs`, `update/staging/helper.rs`,
  `updater/transaction.rs`, `updater/main.rs`(부분), `commands/update_cmd.rs`
- 설정·경로·종료보고: `settings.rs`, `config.rs`, `exit_report.rs`
- 네이티브: `native/reflow/reflow_proto.h`(전체), `injector.c`(주입부),
  `QT6_QUALITY_GATES.md`(전체)

### CodeGraph로 분석한 호출 관계

`codegraph explore` 5회 (entrypoint/CLI, watch·리플로우 루프, 단일인스턴스·업데이트락,
저널·경로·검증, teardown·종료·네이티브 주입). 확인된 호출 사슬 예:

- `run_watch → teardown → state.restore → journal.restore_all`
- `run_apply → engine.apply → journal.record_hide + bind_identity`
- `restore.rs prepare_restore_journal → retire_stale_generations + prune_dead_entries`
- `lifecycle.refresh_target_on_restart → retire_stale_generations + stop_reflow + retry.reset`
- `update_cmd.run_update → acquire_instance_for_update → check_for_update → apply_update → launch_helper`
- `helper_argv --no-relaunch` ← 상주 없음 조건 (테스트로 고정됨)

영향 범위 파악에 사용: `restore_all` 호출자 6곳, `record_hide` 호출자 10곳,
`guard_single_instance` 호출자 5곳, `runtime_paths` 호출자 18곳,
`UpdateLock/acquire_update_lock` 호출자 5곳 (CodeGraph blast-radius 기준).

### 실행한 테스트

- `cargo test --workspace` → **CARGO_EXIT=0, 총 236 passed / 0 failed**
  (내역: 53+45+7+3+2+17+27+7+5+2+29+29+5+5, doc-test 포함).
  독립 오라클 계약(`oracle_contract`), 안전 불변조건(`safety`), 서명 검증(`verifier`),
  의도 영속·락·재시도 단위 테스트가 포함된다.
- `cargo fmt --all -- --check` → 통과 (FMT_EXIT=0).
- `cargo clippy --workspace --all-targets -- -D warnings` → 통과 (CLIPPY_EXIT=0, CI와 동일 게이트).
- `cargo test -p qt6-app --example sign_update`, 네이티브 빌드(`build_native_reflow.ps1`) +
  헬퍼 `--protocol-version`/`--test-gates`는 실행하지 않았다 (아래 한계 참조).

### 확인하지 못한 환경/외부 서비스

- 실제 `KakaoTalkUI.exe` 대상 end-to-end (감사 환경에 카카오톡 없음): 광고 은닉·리플로우·복원의
  실기 동작, DPI/멀티모니터/가상데스크톱 조건은 미확인.
- 네트워크 업데이트 end-to-end (GitHub Releases 실다운로드·서명 교체): 코드·단위테스트 수준만 확인.
- OS 강제 종료 경로(실제 로그오프·Windows Update 재부팅): 타이밍 분석만 수행, 실측 없음.
- 동일 사용자 멀티 세션(RDP/빠른 사용자 전환) 동시 실행: 구조 분석만 수행, 실측 없음.
- 네이티브 헬퍼 MSVC 빌드 및 `--test-gates` 셀프테스트: 감사 환경에서 미실행 (CI 게이트로 존재함).

### CodeGraph·분석상의 한계

- `.codegraph` 인덱스(`codegraph.db`)를 `codegraph explore`로 사용했으나,
  한글 주석이 포함된 파일은 터미널 인코딩 문제로 일부 토큰이 깨져 보였고,
  해당 부분은 `read_file`로 원문을 재확인했다. 인용한 파일·함수·동작은 모두 원문 기준이다.
- `evidence/private/` 등 개인정보 가능 영역은 열람하지 않았다.
- 감사 전부터 작업 트리에 미커밋 변경(`git status` 기준 9개 파일)이 있었으나,
  본 감사는 현재 작업 트리 내용을 기준으로 수행했고 감사 과정에서 코드를 전혀 수정하지 않았다.

## 4. High-Risk Issues

### ISSUE-001 단발 `--apply`가 이전 세대 저널을 정리하지 않아 PID·HWND 재사용 시 복원이 영구히 건너뛰어진다

- **위치:** `crates/qt6-app/src/commands/apply.rs` `run_apply`,
  `crates/qt6-engine/src/state.rs` `Engine::apply`,
  `crates/qt6-engine/src/journal.rs` `record_hide` / `bind_identity` / `restore_all`
- **우선순위:** High
- **신뢰도:** Likely (코드 흐름상 확정적이나 PID·HWND 동시 재사용의 런타임 재현은 못함)
- **문제:**
  단발 적용 경로는 저널을 불러온 뒤 이전 세대(죽은 카카오톡 프로세스)의 미복원 항목을
  정리하지 않은 채 `apply`한다. `record_hide`의 중복 판정은 `(hwnd, pid)`만 보고
  `process_start`를 보지 않으며, 반환값(신규 기록 여부)도 호출자가 무시한다.
  이어지는 `bind_identity`는 `hwnd` + 미복원 조건만으로 항목을 찾아 현재 창의 식별자(stamp/owner)를
  **낡은 항목에 덮어쓴다**. 결과적으로 현재 프로세스가 숨긴 창의 저널 항목이
  이전 세대의 `process_start`를 그대로 떠안게 된다. 이후 `--off`/`--restore-and-exit`는
  `prepare_restore_journal → retire_stale_generations`(현재 세대와 다르면 복원 없이 NotOwned 종료) 또는
  `restore_all`의 pid/start 펜스에 걸려 해당 창을 복원하지 않고, `restore_all`의 NotOwned 분기는
  `restored=true`로 닫지 않으므로 항목이 저널에 계속 남아 매 복원 때마다 NotOwned로 재보고된다.
- **발생 조건:** (a) 단발 `--apply`로 숨긴 기록이 저널 파일에 남아 있고,
  (b) 카카오톡이 복원 없이 종료·재시작되었으며, (c) 새 프로세스가 이전과 같은 PID 값을 배정받고,
  (d) 광고 창의 HWND 값까지 재사용된 상태에서 다시 단발 `--apply` 실행.
  (c)(d)는 각각 Windows에서 일상적으로 일어나는 재사용이며, 장기간 사용 시 결합 확률이 0이 아니다.
- **영향:** 현재 실행 중인 카카오톡의 광고 창 1개가 `--off`로도 복원되지 않고 숨겨진 채 남는다.
  잘못된 창을 건드리는 일은 없다(펜스가 소유권 없는 변경을 막으므로 영향은 미복원으로 한정).
  카카오톡 재시작 시 레이아웃이 초기화되어 자가 치유된다. 데이터 손상은 아니다.
- **근거:**
  - `apply.rs`는 `load` → `detect_respawns` → `engine.apply` → `save` 순서이며,
    `restore.rs prepare_restore_journal`과 `lifecycle.rs refresh_target_on_restart`에 있는
    `retire_stale_generations` 호출이 없다.
  - `journal.rs record_hide`: `any(|e| e.hwnd == hwnd && e.pid == pid && !e.restored)` —
    `process_start` 미비교.
  - `journal.rs bind_identity`: `find(|e| e.hwnd == hwnd && !e.restored)` — pid조차 보지 않음.
  - `journal.rs restore_all`: pid/start 불일치·소유 pid 불일치 분기는 `continue`만 하고
    `entry.restored = true`를 설정하지 않음(AlreadyGone·was_visible·identity 분기와 대비).
- **반증 확인:**
  상주(`watch`) 경로는 재탐색 시 `retire_stale_generations`로 구세대를 먼저 닫고
  (`lifecycle.rs`), 복원 명령(`restore.rs`)도 `prepare_restore_journal`에서 동일하게 정리하므로
  두 경로는 이 결함에서 안전하다. 즉 결함은 **단발 적용 경로에만** 존재하며,
  상주 사용(기본·권장 사용법)에서는 발생하지 않는다. TOCTOU 완화(`apply` 직전 `is_window`·`window_pid`
  재확인, I09)는 동일 라운드 내 핸들 재사용만 막을 뿐 세대 경계를 넘지 못한다.
- **호출/영향 범위:** CodeGraph 기준 `record_hide` 호출자 10곳은 모두 `state.rs apply`로 수렴하고,
  `restore_all` 호출자 6곳도 `state.rs restore`로 수렴한다. 영향 모듈은 `qt6-engine` 저널 소유권 기록과
  단발 `apply` 명령뿐이며, 리플로우(기본) 경로의 QML Loader 복원은 별개(`reflow-runtime` 상태)라 영향 없다.
- **권장 수정 방향:** `run_apply`에서 `engine.apply` 호출 전에
  `prepare_restore_journal`과 동일한 정리(`prune_dead_entries` + `retire_stale_generations`)를 수행하거나,
  `record_hide`의 중복 키에 `process_start`를 포함하고 `bind_identity`도 동일 세대 항목에만 적용한다.
  후자가 근본 수정이며, 저널 파일 형식 변경 없이 가능하다.
- **필요한 회귀 테스트:**
  Unit(`journal`): 동일 `(hwnd, pid)`·다른 `process_start`의 미복원 구세대 항목이 있는 상태에서
  `record_hide`가 신규 항목을 만들고, `bind_identity`가 구세대 항목을 건드리지 않음을 단언.
  Integration(가짜 백엔드): 구세대 항목 적재 → `process_start`가 다른 가장 백엔드로 `apply` 1회 →
  `restore_all`이 `Restored` 1건을 보고하고 저널이 비게 됨을 단언.

### ISSUE-002 OS 종료·로그오프·콘솔 닫기 경로에서 복원 제한시간이 OS 유예를 초과한다

- **위치:** `crates/qt6-app/src/commands/watch/mod.rs` `teardown`,
  `crates/qt6-app/src/reflow/runtime.rs` `stop_with`,
  `crates/qt6-app/src/runtime/suspend.rs` `CLOSE_EVENT_GRACE` / `watch_ctrl_handler`
- **우선순위:** Medium
- **신뢰도:** Likely (시간 수치의 코드상 모순은 확정적, 실제 강제 종료 타이밍 실측은 못함)
- **문제:**
  `teardown`은 리플로우 헬퍼 복원에 최대 15초(`stop_with` deadline)를 쓴 뒤
  레거시 저널 복원·저널 저장·종료 결과 기록·트레이 알림을 순차 수행한다.
  반면 콘솔 종료 이벤트 핸들러가 버티는 시간은 4.5초(`CLOSE_EVENT_GRACE`)이며,
  Windows가 콘솔 닫기·로그오프·종료 시 프로세스에 주는 정리 유예도 같은 수준(약 5초)으로 알려져 있다.
  즉 강제 종료 경로에서는 `teardown`이 끝나기 전에 프로세스가 죽을 확률이 높고,
  이때 `watch-exit.result` 기록 자체가 생략되어 다음 `--stop`은 "복원 결과 기록 없음"으로 보고한다.
- **발생 조건:** 상주 감시 실행 중 Windows 종료·다시 시작(업데이트 재부팅 포함)·로그오프,
  또는 콘솔 창의 X 버튼 닫기. 노트북 덮개·절전은 해당 없다.
- **영향:** 리플로우 적용 상태가 복원 없이 남거나, 레거시 저널 복원이 절반만 수행될 수 있다.
  다만 다음 시작 시 `detect_unclean_shutdown`이 `APPLIED_EXPERIMENT` 잔재를 감지해
  `nudge_stale_helper_to_restore`(최대 5초 대기)로 잔재 헬퍼 정리를 시도하고 안내를 남기며,
  카카오톡 자체가 재시작되면 레이아웃이 초기화되므로 영구 고착은 아니다.
  사용자에게는 "복원 미확인 → 카카오톡 재시작 안내"로 수습된다.
- **근거:**
  - `runtime.rs stop_with`: `Instant::now() + Duration::from_secs(15)` 폴링 루프.
  - `suspend.rs`: `CLOSE_EVENT_GRACE = 4500ms`, 주석 "OS 제한 약 5초 안".
  - `watch/mod.rs teardown`: 15초 복원 → 저널 prune/restore → `persist_journal` →
    `write_exit_result` → 트레이 notify → `exit()` 순차 실행, 중간 kill 시 이후 단계 전체 생략.
- **반증 확인:**
  정상 `--stop`·트레이 메뉴 종료·Ctrl+C(핸들러가 기다리지 않는 이벤터이므로 메인 루프가
  `teardown`을 끝까지 수행) 경로는 제한시간과 무관하게 동작한다.
  `ShutdownBlockReason`류의 OS 종료 지연 API는 사용하지 않음을 확인했다(해당 심볼 없음).
  잔재 감지·다음 시작 시 nudge·카톡 재시작 자가 치유의 3중 안전망이 있어 영향이 제한된다.
- **호출/영향 범위:** `teardown`은 `run_watch`의 유일한 종료 합류점이며,
  `ReflowRuntime::stop/stop_with`는 세션 종료·빌드 드리프트 중단·타깃 재시작에서도 공유된다.
  15초 deadline 자체를 건드리면 다른 경로의 복원 대기에도 영향을 주므로 수정 시 범위 주의.
- **권장 수정 방향:** `teardown` 내 순서를 "레거시 저널 복원 + 저널 저장 + 결과파일 기록" 우선으로 앞당기고
  리플로우 복원 대기를 뒤로 미루거나, 강제 종료 감지 시 deadline을 4초로 단축하는 모드 분기.
  결과파일 기록을 복원 시도 전(판정 예약)과 후(확정)로 2단계 기록하면 중단 여부 추적이 정확해진다.
- **필요한 회귀 테스트:**
  Integration(가짜 백엔드 + 지연 헬퍼): 복원 응답이 6초 걸리는 조건에서 강제 종료 모드
  `teardown`이 4.5초 안에 결과파일(`restore-unconfirmed`)을 남기고 종료함을 단언.
  Unit(`exit_report`): `layout_error`·`failed>0`·`journal_saved=false` 각 입력이
  `restored_ok=false`와 재시작 안내 문구를 만드는지 단언(기존 테스트 보완).

### ISSUE-003 동일 사용자 멀티 세션 동시 실행 시 공유 저널이 last-writer-wins로 손실된다

- **위치:** `crates/qt6-win32/src/single_instance.rs` (`Local\` 뮤텍스),
  `crates/qt6-app/src/config.rs` `runtime_paths` (%APPDATA% 공유),
  `crates/qt6-engine/src/journal.rs` `save`, `crates/qt6-app/src/settings.rs` `AppSettings::update`
- **우선순위:** Medium
- **신뢰도:** Likely (구조상 확정적, RDP 멀티 세션 실측은 못함)
- **문제:**
  단일 인스턴스 보증이 `Local\KakaoTalkQt6AdBlockerSingleInstance`라는 **세션 범위** 뮤텍스이므로,
  같은 사용자가 RDP·빠른 사용자 전환으로 2개 세션에 동시 로그인하면 상주 감시기가 2개 뜬다.
  그런데 저널·설정·종료 신호 파일은 `%APPDATA%`(사용자 범위, 세션 공유)에 있어 두 인스턴스가 공유한다.
  `journal.save`는 전체 항목을 통째로 덮어쓰므로 저장 타이밍이 늦은 인스턴스가 먼저 저장한 항목을 지운다.
  지워진 항목의 창은 이후 어떤 복원에서도 시도되지 않는다(기록 자체가 없으므로 NotOwned 보고조차 없음).
- **발생 조건:** 동일 Windows 사용자가 2개 이상 세션에서 동시에 상주를 실행.
  README가 회사·공용 PC 사용을 언급하므로 발생 가능성이 0이 아니다.
  단일 세션·단일 사용자의 통상 사용에서는 발생하지 않는다.
- **영향:** 한쪽 인스턴스가 숨긴 창이 복원 기록에서 조용히 소실되어 `--off` 후에도 숨겨진 채 남을 수 있다.
  카카오톡 재시작 시 자가 치유된다. 설정(`blocking_enabled`, `watch_on_startup`)도
  last-writer-wins로 덮어씌워질 수 있으나 `ConfigMutex` 역시 `Local\` 범위라 세션 간 직렬화가 안 된다.
- **근거:**
  - `single_instance.rs`: `MUTEX_NAME = "Local\KakaoTalkQt6AdBlockerSingleInstance"`,
    `CONFIG_MUTEX_NAME = "Local\KakaoTalkQt6AdBlocker_Config"`.
  - `config.rs runtime_paths`: `APPDATA` 기반 단일 경로, 세션 분기 없음.
  - `journal.rs save`: `entries` 전체 직렬화 후 rename — 병합·충돌 감지 없음.
  - `settings.rs update`: 프로세스 내 `Mutex` + `Local\` 뮤텍스 — 세션 간 보호 없음.
- **반증 확인:**
  동일 세션 내 중복 실행은 뮤텍스로 확실히 차단되며(`reject_second_instance`, 종료 코드 6),
  관련 단위 테스트도 존재한다. 크로스 세션은 설계상 고려되지 않았을 뿐 의도적 허용의 근거는 없다.
  저널 손상 시 `.corrupt-bak` 자가 치유는 **파일 파싱 실패**만 다루고, 정상 JSON 덮어쓰기(내용 손실)는
  감지할 수 없으므로 보호 장치가 아니다.
- **호출/영향 범위:** CodeGraph 기준 `runtime_paths` 호출자 18곳(명령·세션·업데이트·로그 전부)이
  동일 디렉터리를 공유한다. 수정은 뮤텍스 범위 변경(`Global\` + 세션 분기 검토) 또는
  저널·신호 파일의 세션 분리와 함께 가야 하며, 시작프로그램·`--stop` 신호 규약에도 파급된다.
- **권장 수정 방향:** (안 A) 뮤텍스를 `Global\`로 올려 전 세션 단일 인스턴스로 강제하고,
  세션 0 격리(서비스 세션) 오판을 피하기 위해 세션 id를 로그에 남긴다.
  (안 B) 저널·신호 파일명에 세션 id를 포함해 인스턴스 간 간섭을 제거하고,
  `--stop`은 전부 순회한다. 안 A가 단순하고 본 제품 규모에 적합하다.
- **필요한 회귀 테스트:**
  Integration: 동일 저널 파일을 두 `Engine`이 번갈아 load→hide→save할 때 항목이 보존되는지(현재 실패 확인용),
  수정 후에는 두 번째 인스턴스 시작이 거부되거나(안 A) 파일이 분리됨을(안 B) 단언.
  Unit: 뮤텍스 이름 상수에 `Global\` 접두가 포함됨을 단언하는 계약 테스트.

### ISSUE-004 크래시로 남은 업데이트 락이 최대 2시간 동안 업데이트를 막는다

- **위치:** `crates/qt6-app/src/update/staging/lock.rs`
  `acquire_update_lock` / `lock_is_stale` / `update_lock_path`
- **우선순위:** Low
- **신뢰도:** Likely (코드상 확정적, 크래시 유도 재현은 안 함)
- **문제:**
  업데이트 락 파일(`%TEMP%/qt6adb-update.lock`)은 소유자 pid를 내용에 기록하지만(`pid=...`),
  stale 판정은 파일 mtime이 2시간을 넘었는지만 본다. 스테이징 중 프로세스가 죽으면(작업 관리자 종료·
  전원 차단) 락 파일이 남아 최대 2시간 동안 모든 `--update`/백그라운드 업데이트 확인이
  "다른 업데이트가 진행 중입니다"로 거부된다. `create_new`로 원자성은 확보했으나 생사 확인이 없어
  죽은 소유자를 살은 것으로 취급한다.
- **발생 조건:** `prepare_update` ~ 헬퍼 인계 사이(약 다운로드 시간 + α) 크래시 후 2시간 이내 재시도.
- **영향:** 업데이트만 지연되며 차단 기능·복원에는 영향 없다. 수동으로 `%TEMP%` 락 파일 삭제 시 즉시 해소.
  2시간 후 자동 해소된다.
- **근거:** `lock.rs` 30~68행. `lock_is_stale`은 `metadata().modified()` 나이만 계산하고
  파일 내용의 pid를 읽지 않는다. `Drop`/`leak` 규약상 크래시 시 파일이 남는 것은 설계상 기정사실이다.
- **반증 확인:** 프로세스 내 중복은 `UPDATE_IN_PROGRESS` 원자 불리언으로 막고,
  파일 수준은 `create_new`로 동시 생성을 막으므로 살아있는 소유자 오판(정상 락 해제)은 없다.
  즉 수정(소유자 생사 확인 추가)이 정상 경로를 해칠 위험은 낮다.
- **호출/영향 범위:** `acquire_update_lock` 호출자는 `update.rs`·`staging.rs`·`launch.rs` 5곳.
  락 경로 변경 시 헬퍼의 `--lock-file` 인계 규약(`updater` 측 삭제 책임)과 함께 봐야 한다.
- **권장 수정 방향:** `acquire_update_lock`에서 락 파일의 pid를 읽어
  `is_process_alive` false면 stale로 간주하고 회수한다. mtime 2시간 규칙은 최후 수단으로 유지한다.
- **필요한 회귀 테스트:**
  Unit: 존재하지 않는 pid가 적힌 락 파일이 있어도 `acquire_update_lock`이 성공하고,
  살아있는 pid(자기 자신) 락은 거부함을 단언. mtime 경계(2시간±) 기존 동작 유지 단언.

## 5. Potential Functional Gaps

- **Gap 1 — 복수 카카오톡 인스턴스 중 첫 번째만 관리 (Likely Gap).**
  `runtime/target.rs discover_target_pid`는 `find_pids_by_name(...).next()`로 첫 PID만 취하고,
  `session/begin.rs`는 2개 이상 감지 시 로그만 남기고 첫 번째를 계속 감시한다.
  두 번째 카카오톡 창의 광고는 처리되지 않으며, 이에 대한 안내·선택 수단도 없다.
  반대로 다른 인스턴스를 건드리지 않는 것은 안전상 올바르다. 일반적인 단일 실행 사용에는 영향 없다.
- **Gap 2 — 헬퍼 교체 실패 뒤 상주 자동 복구 없음 (Likely Gap).**
  `update_cmd.rs run_update`는 스테이징 실패 시 `relaunch_resident`로 이전 버전 상주를 되살리지만,
  헬퍼 프로세스 기동 이후(교체·검증 실패, 타임아웃)에는 다이얼로그 + 수동 재실행 안내로 끝난다.
  업데이트 시도 중 멈춘 상주 감시기가 꺼진 채 남을 수 있다. 발생 시 차단은 중단되나 복원 기록은 남아 있다.
- **Gap 3 — 스테이징 헬퍼의 진위 미검증 (추정).**
  `staging/helper.rs resolve_helper`는 앱 폴더의 `qt6-updater.exe`를 MZ 매직 2바이트로만 확인하고,
  `verify_helper_protocol`은 `--protocol-version` 프로브로 호환성만 본다. 서명·해시 대조가 없다.
  다만 악용에는 설치 폴더 쓰기 권한이 전제되며, 그 권한이면 앱 본체 교체가 가능해 실질 이득이 없다.
  현재 버그가 아니라 defense-in-depth 보완점으로만 기록한다.
- **Gap 4 — 해시 캐시의 stale 적중 여지 (추정).**
  `runtime/target.rs sha256_file_cached`는 (경로·크기·mtime) 키로 해시를 재사용한다.
  동일 크기·동일 mtime으로 바이너리가 교체되면 낡은 해시로 검증을 통과할 수 있다.
  NTFS mtime 정밀도와 카카오톡 업데이트의 크기 변화를 고려하면 현실성은 낮고,
  `verify_current_build`가 서명자 조회는 매번 새로 하므로 완전 우회도 아니다. 추정으로만 기록한다.
- **Gap 5 — 장시간 백오프 후 한도 도달 시 원인 파악 곤란 (추정).**
  `record_reflow_failure`는 연속 실패 2회째와 한도 도달 때만 풍선을 띄워 설계상 절제되어 있으나,
  장시간 백오프(`RETRY_DELAYS` 최대 15분) 후 한도 도달 시 사용자가 원인을 알기 어렵다.
  로그에는 매 실패가 남으므로 진단 가능성은 유지된다. 개선 제안 수준이다.

위 추정 항목은 현재 버그로 단정하지 않으며, 재현 조건이 확인되기 전까지 수정 대상으로 삼지 않는다.

## 6. Documentation Mismatches

- **CLAUDE.md / AGENTS.md 부재 → 해소 (2026-12-01).** 감사 당시 두 파일이 없어
  `QT6_QUALITY_GATES.md`와 `docs/`가 개발 규칙 역할을 하고 있었다. 조치로 루트에 두 파일을 신설했다:
  `CLAUDE.md`(프로젝트 컨텍스트·명령어·불변조건), `AGENTS.md`(게이트·금지·테스트·문서 규칙).
- **README 성능 수치 미검증.** "RAM 약 3MB", "유휴 CPU 0.1~0.3%"는 개발 환경 실측치로 명시되어 있으며,
  코드만으로 반박할 근거도, 본 감사 환경에서 실측할 조건도 없다. 불일치로 판정하지 않고 미검증으로 둔다.
- **"종료 시 원래대로 복원"의 조건부 한계 미기재.** README·트레이 문구는 복원을 무조건으로 서술하지만,
  응답 지연·강제 종료·OS 종료 시에는 복원 미확인 + 카카오톡 재시작 안내로 끝난다(ISSUE-002).
  코드의 경고 문구와 동작은 정직하나, README의 "원클릭 원상 복구" 절에 강제 종료 예외가 명시되어 있지 않다.
- **기존 `PROJECT_AUDIT.md`(2026-11-30)와의 관계.** 감사 시작 전 루트에 같은 이름의 감사 문서가 있었으나
  인코딩 문제로 본 감사에서 직접 판독하지 못했고, 이번 감사 결과로 파일을 교체했다.
  이전 문서의 결론·이슈 번호 체계와 본 문서(ISSUE-001~004)는 연속성이 없으므로,
  이전 문서를 참조하던 링크·인수인계가 있다면 갱신이 필요하다.
- 그 외 README의 지원 버전 안내(`KakaoTalkUI.exe`, 26.9.2.447 이상), 서명자(`Kakao Corp.`) 조건,
  무설치·자동 업데이트·단일 실행 안내와 실제 구현(프로파일 핀, `TargetVerifier`, 뮤텍스, 스테이징)은 일치한다.
  `update.json`의 만료 시각 형식(`...Z`, 20자)과 `manifest.rs`의 엄격 파서도 일치한다.

## 7. Recommended Fix Plan

### Phase 1 — Immediate (복원 보장·동시성)

1. ISSUE-001: `run_apply` 진입 시 `prune_dead_entries` + `retire_stale_generations` 선행,
   근본적으로는 `record_hide`/`bind_identity` 키에 `process_start` 포함.
2. ISSUE-003: 단일 인스턴스·설정 뮤텍스를 `Global\`로 승격(또는 저널·신호 파일의 세션 분리).
3. ISSUE-002 1차 완화: `teardown`에서 저널 복원·저장·결과파일 기록을 리플로우 대기 앞으로 이동.

### Phase 2 — Stability (예외·검증·복구)

4. ISSUE-002 2차: 강제 종료 감지 시 복원 deadline 단축 + 결과파일 2단계 기록(예약→확정).
5. ISSUE-004: 업데이트 락에 소유자 pid 생사 확인 추가.
6. Gap 1: 복수 카카오톡 인스턴스 감지 시 트레이 안내(어느 PID를 관리 중인지 표시) 또는 관리 대상 선택.
7. Gap 2: 헬퍼 교체 실패 뒤 상주 자동 재기동(실패 사유·횟수 제한 포함).

### Phase 3 — Structural (테스트 가능성·책임 분리)

8. 저널 키·세대 정리를 `Engine` 내부로 캡슐화해 `apply`/`restore`/`watch`가 같은 진입점을 쓰게 한다
   (현재 정리는 호출자마다 흩어져 있어 ISSUE-001 같은 누락이 재발하기 쉽다).
9. `teardown`의 단계별 시간 예산을 상수로 분리하고 강제 종료 모드 테스트가 가능하게 주입한다.
10. 네이티브 헬퍼 계약(`qt6-reflow/3`)의 Rust 측 프로브를 CI가 아닌 로컬에서도 실행 가능하게 문서화한다.

실제 코드는 수정하지 않았다. 위는 순서 제안일 뿐이다.

## 8. Test Recommendations

- **Unit — 저널 세대 격리** (`journal.rs`): 입력: 동일 `(hwnd, pid)`·다른 `process_start`의 미복원 항목 1건 +
  현재 세대 `record_hide` + `bind_identity`. 기대: 신규 항목 생성, 구세대 항목 불변, `pending()==2`.
- **Unit — 복원 펜스 매트릭스** (`journal.rs` + 가짜 백엔드): 입력: pid 불일치 / start 불일치 / stamp 불일치 /
  class 불일치 / 정상의 5종 항목. 기대: 앞 4종 `NotOwned`(복원 시도 0회, 창 상태 불변), 정상만 `Restored`.
- **Integration — 단발 apply→재시작→apply→off** (가짜 백엔드, ISSUE-001 회귀):
  입력: 세대 A 적용·저장 → 세대 B(다른 start, 같은 pid·hwnd 재사용 가정) 적용 → off.
  기대: `Restored` 1건, 저널 비움. 현재 코드는 `NotOwned`로 실패해야 한다(수정 전 확인용).
- **Integration — 강제 종료 teardown** (ISSUE-002 회귀): 입력: 복원 응답 6초 지연 헬퍼 + 강제 종료 모드.
  기대: 4.5초 내 `watch-exit.result`에 `restore-unconfirmed` 기록 후 종료.
- **Integration — 동일 파일 동시 저널** (ISSUE-003 회귀): 입력: 두 `Engine`이 같은 저널 경로에 번갈아 저장.
  기대(수정 전): 항목 소실 재현. 기대(수정 후): 두 번째 인스턴스 거부 또는 파일 분리.
- **Unit — 업데이트 락 생사 확인** (`lock.rs`): 입력: 죽은 pid 락 / 살아있는 pid 락 / 2시간 경과 락.
  기대: 취득 성공 / 거부 / 취득 성공.
- **Concurrency — watch 라운드 경합**: 입력: 메뉴 토글·타깃 재시작·드리프트 실패를 100라운드 무작위 주입(가짜 백엔드).
  기대: 패닉 없음, 저널 불변조건(소유 항목만 존재) 유지, `respawn_circuit` 한도 준수.
- **End-to-End (실기, Windows + 카카오톡 필요 — 본 감사 미수행):**
  적용→채팅 목록 확장 확인→`--off`→원복 확인→강제 종료 후 재시작→잔재 안내 확인의 전 과정을
  `QT6_QUALITY_GATES.md`의 SUPPORTED_SPOT 기준으로 기록한다. 광고 미노출 상태의 성공 기록은 금지한다.
- **Regression — 모드 라우팅** (`modes.rs` 기존 테스트 확장): 입력: `--watch --shadow`, `--tray --shadow`,
  무인자+무콘솔, `--apply --shadow`(파싱 오류). 기대: 각 조합이 관찰 전용·상주·단발·오류 중 하나로만 귀결.
- **Platform-specific:** 비 Windows 빌드에서 모든 변경 명령이 종료 코드 2로 거부됨을 단언(이미 부분 커버,
  `run_apply`·`run_restore`·`run_stop`·`run_watch` 전수 확인). 한글이 포함된 `%APPDATA%` 경로에서의
  저널·설정 저장/복구 단언(인코딩·서로게이트 경로).

## 9. Final Assessment

- **Functional Correctness: Acceptable** — 변경 게이트·소유권 복원·서명 검증이 코드로 강제되고
  236개 테스트가 전부 통과한다. 단발 경로의 세대 정리 누락(ISSUE-001)이 있으나 상주 기본 경로에서는 안전하다.
- **Runtime Stability: Acceptable** — 정상·일시 오류 경로의 재시도·백오프·드리프트 중단이 견고하다.
  강제 종료 시 복원 중단(ISSUE-002)은 자가 치유 안전망으로 수습된다.
- **Data Integrity: Acceptable** — 저널·설정·업데이트 교체가 원자적이고 손상 시 자가 치유된다.
  멀티 세션 공유(ISSUE-003)와 좁은 조건의 미복원(ISSUE-001)은 있으나 데이터 파괴는 아니다.
- **Error Resilience: Acceptable** — 네트워크 재시도·fail-closed 검증·손상 백업·종료 결과 보고가 갖춰져 있다.
  업데이트 실패 뒤 복구(Gap 2)와 락 장기 점유(ISSUE-004)가 감점 요인이다.
- **Cross-platform Robustness: Good** — Windows 10/11 64-bit 단일 대상을 명시하고,
  범위 밖 OS에서는 변경 없이 종료 코드 2로 거부한다. 과장된 호환성 주장이 없다.
- **Test Confidence: Acceptable** — 단위·계약·안전 테스트가 CI 게이트(`fmt`·`clippy`·네이티브 셀프테스트 포함)와
  묶여 있고 본 감사에서 전부 통과를 확인했다. 다만 실기 E2E는 `QT6_QUALITY_GATES.md` 스스로 NOT_RUN으로
  표기하며, 네이티브 경로의 로컬 재현은 본 감사에서 수행하지 못했다.

**실제로 먼저 수정할 문제 3개:**

1. ISSUE-001 — 단발 `--apply`의 stale 세대 정리 누락 (핵심 약속인 복원 보장의 유일한 High).
2. ISSUE-003 — 멀티 세션 저널 공유 (수정 비용은 작고, 공용 PC 시나리오와 직결).
3. ISSUE-002 — 강제 종료 시 복원 시간 예산 (Windows Update 재부팅처럼 흔한 경로의 복원율과 직결).

## 10. Remediation Status (2026-12-01)

본 감사에서 제안한 개선을 모두 구현했다. 코드는 수정했고, 감사 당시 작업 트리에 있던
미커밋 변경은 건드리지 않았다.

- ISSUE-001: `record_hide`/`bind_identity` 중복·식별 키에 `process_start` 포함
  (`journal.rs`), `Engine::prepare_generation` 신설(`state.rs`) 후
  `apply`·`restore`·상주 재탐색·`teardown`이 공유. 단발 `apply`는 적용 전 정리 +
  `retired_stale` 보고. 회귀테스트: `journal` 세대 격리 2건, `safety` 재시작 통합 1건.
- ISSUE-002: `teardown`을 저널 복원·저장·결과 기록 우선으로 재배치하고
  리플로우 대기를 `stop_with_deadline`으로 분리. 강제 종료 감지
  (`WATCH_TERMINATING`, Ctrl 핸들러 + `on_end_session`) 시 4초(`FORCED_CLOSE_WAIT`)로 단축.
  회귀테스트: `teardown_restore_deadline` 선택 1건.
- ISSUE-003: 인스턴스·설정 뮤텍스에 `Global\` 우선 + `Local\` 폴백(`MutexScope` 보고).
  `guard_single_instance`·`stop_running_watcher`·`begin`·`apply`·`settings`가 공유.
  폴백 시 로그 기록. 회귀테스트: 크로스 세션 확보·배타 2건(제품명과 겹치지 않는 테스트명 사용).
- ISSUE-004: 업데이트 락에 소유자 pid 생사 확인(`lock_owner_alive`), 죽은 소유자 즉시 회수,
  파손 시 mtime 규칙 폴백. 회귀테스트: 회수·폴백 2건 + 파일 테스트 직렬화.
- Gap 1: 복수 카카오톡 감지 시 트레이 알림(관리 대상 pid 표시) 추가(`begin.rs`).
- Gap 2: 헬퍼 `WaitTimeout` 시점에 대상이 이미 죽었으면 이전 버전 재시작
  (`updater process.rs is_process_alive` + `main.rs` 분기). 회귀테스트 3건.
- Gap 5: 리플로우 실패 로그에 `failures`·`halted` 포함.
- 문서: README 원상 복구 절에 강제 종료·복수 인스턴스 제한 2줄 명시.
- 검증: `cargo test --workspace` 247 passed / 0 failed,
  `cargo fmt --all -- --check` 통과, `cargo clippy --workspace --all-targets -- -D warnings` 통과.
- 문서: `CLAUDE.md`/`AGENTS.md` 신설 완료. `QT6_QUALITY_GATES.md`·`docs/`와 역할이 겹치지 않게
  컨텍스트·게이트·규칙으로 분리했고, 감사 §6 항목도 해소로 갱신했다.


